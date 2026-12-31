//! Copy one or more tables between database connections (same or cross-engine).
//!
//! Architecture:
//! 1. **Pure planning** ([`plan_table_copy`], [`plan_tables`]) turns source
//!    (and for [`CopyMode::Append`], target) [`TableStructure`] metadata into a
//!    [`TableCopyPlan`]: the `CREATE TABLE` SQL (when creating a new table),
//!    the `SELECT` SQL, column mappings through [`NeutralType`], structured
//!    warnings ([`WarningDetail`]), and structured [`NotCopiedItem`] entries
//!    for schema features not copied in this version (defaults, non-PK indexes,
//!    foreign keys, identity/auto-increment). Planning performs no I/O and
//!    writes nothing.
//! 2. **Production gate**: [`copy_table`] and [`copy_tables`] require a
//!    [`GatedTarget`], which the caller creates via
//!    [`GatedTarget::after_production_gate`] **only after** checking the target
//!    connection through the Production gate.
//! 3. **Execution** ([`copy_table`], [`copy_tables`]) streams rows from the
//!    source driver with bounded-channel backpressure (reusing
//!    [`export_stream::Cancel`]) and inserts them in parameterized batches on
//!    one pinned target session (reusing [`import::OnError`],
//!    [`import::TxScope`], [`import::RowError`], [`query::txn`], and
//!    [`query::apply::exec`]).
//!
//! The target table is **never** dropped or truncated by this module.

pub mod estimate;
pub mod run;
pub mod sqlgen;
pub mod types;

#[cfg(test)]
mod tests;

pub use crate::data_io::export_stream::Cancel;
pub use crate::data_io::import::{OnError, RowError, TxScope};
pub use estimate::estimated_rows;
pub use run::{copy_table, copy_tables, new_cancel};
pub use types::{
    MappedType, NarrowingReason, NeutralType, WarningDetail, WarningKind, emit_type, map_type,
    parse_type,
};

use crate::connection::store::DbKind;
use db_core::structure::TableStructure;
use db_core::{DbError, Driver};
use std::collections::HashSet;
use std::fmt;
use std::time::Duration;

/// Row cap requested from [`db_core::Catalog::structure`] by [`inspect_and_plan`].
pub const STRUCTURE_CAP: u32 = 10_000;

/// Identifies a table on a connection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableRef {
    pub schema: Option<String>,
    pub table: String,
}

impl TableRef {
    pub fn new(schema: Option<String>, table: impl Into<String>) -> Self {
        Self {
            schema,
            table: table.into(),
        }
    }
}

/// Whether to create a new table on the target or append to an existing one.
/// This engine never drops or truncates the target table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyMode {
    CreateNew,
    Append,
}

/// Specification for planning one table copy.
#[derive(Clone, Debug)]
pub struct TableCopySpec {
    pub source_engine: DbKind,
    pub source: TableRef,
    pub target_engine: DbKind,
    pub target: TableRef,
    pub mode: CopyMode,
    /// Optional subset of source column names (in desired copy order).
    /// `None` copies every column in source table order.
    pub columns: Option<Vec<String>>,
    /// Optional SQL `WHERE` condition applied to the source `SELECT`.
    pub where_clause: Option<String>,
}

/// Execution options shared across one or more copied tables.
#[derive(Clone, Debug)]
pub struct CopyOptions {
    pub batch_size: usize,
    pub on_error: OnError,
    /// Defaults to [`TxScope::PerBatch`] so large copies keep target undo logs
    /// bounded and report exact committed batch counts on cancel or failure.
    pub scope: TxScope,
}

impl Default for CopyOptions {
    fn default() -> Self {
        Self {
            batch_size: 1000,
            on_error: OnError::Stop,
            scope: TxScope::PerBatch,
        }
    }
}

/// A single column's mapping in a [`TableCopyPlan`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnPlan {
    pub source_name: String,
    pub source_type: String,
    pub source_neutral: NeutralType,
    pub target_name: String,
    pub target_neutral: NeutralType,
    pub target_type: String,
    pub nullable: bool,
    pub primary_key: bool,
}

/// A structured warning emitted during pure planning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyWarning {
    pub kind: WarningKind,
    /// Affected column name (source column for mapping warnings, target column
    /// for unmapped target warnings), if column-specific.
    pub column: Option<String>,
    pub detail: WarningDetail,
}

impl fmt::Display for CopyWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.column {
            Some(col) => write!(f, "{col}: {}", self.detail),
            None => write!(f, "{}", self.detail),
        }
    }
}

/// Schema feature intentionally not copied in this version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotCopiedKind {
    Defaults,
    NonPrimaryIndexes,
    ForeignKeys,
    Identity,
}

/// Structured entry for a schema feature not copied by the plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotCopiedItem {
    pub kind: NotCopiedKind,
    /// Count present on the source table (0 when none exist, still included so
    /// the UI always explains what the copy does not reproduce).
    pub count: usize,
}

impl fmt::Display for NotCopiedItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self.kind {
            NotCopiedKind::Defaults => "column defaults",
            NotCopiedKind::NonPrimaryIndexes => "non-primary indexes",
            NotCopiedKind::ForeignKeys => "foreign keys",
            NotCopiedKind::Identity => "identity / auto-increment",
        };
        if self.count > 0 {
            write!(f, "{label} ({}) are not copied in this version", self.count)
        } else {
            write!(f, "{label} are not copied in this version")
        }
    }
}

/// Output of the pure planning step.
///
/// **Caller responsibility:** show this plan (SQL, column mapping, warnings,
/// and `not_copied` items) to the user and pass `target` through the
/// Production gate before calling [`copy_table`] or [`copy_tables`].
#[must_use = "review the copy plan and gate writes on target before executing"]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableCopyPlan {
    pub source_engine: DbKind,
    pub source: TableRef,
    pub target_engine: DbKind,
    pub target: TableRef,
    pub mode: CopyMode,
    pub select_sql: String,
    /// Present when `mode == CopyMode::CreateNew`.
    pub create_table_sql: Option<String>,
    pub columns: Vec<ColumnPlan>,
    pub primary_key: Vec<String>,
    pub warnings: Vec<CopyWarning>,
    pub not_copied: Vec<NotCopiedItem>,
}

/// Proof token required by [`copy_table`] / [`copy_tables`].
///
/// Construct it **only after** running the target connection through the
/// Production gate (read-only lock / confirmation / audit). This makes it
/// impossible for callers to accidentally execute a copy without gating writes
/// on `target`.
#[derive(Clone, Debug)]
pub struct GatedTarget {
    engine: DbKind,
    table: TableRef,
}

impl GatedTarget {
    /// Marks `plan.target` as approved for writes after the caller has checked
    /// the target connection through the Production gate.
    pub fn after_production_gate(plan: &TableCopyPlan) -> Self {
        Self {
            engine: plan.target_engine,
            table: plan.target.clone(),
        }
    }

    pub(crate) fn matches(&self, plan: &TableCopyPlan) -> bool {
        self.engine == plan.target_engine && self.table == plan.target
    }
}

/// Progress snapshot delivered to the caller's callback.
#[derive(Clone, Debug, Default)]
pub struct CopyProgress {
    pub rows_read: u64,
    /// Rows inserted in the current run (may still be uncommitted in
    /// [`TxScope::Single`] until final `COMMIT`).
    pub rows_written: u64,
    /// Rows durably committed to the target table.
    pub rows_committed: u64,
    pub rows_skipped: u64,
    pub elapsed: Duration,
    pub rows_per_sec: f64,
}

/// Final report for one copied table.
#[derive(Clone, Debug, Default)]
pub struct TableCopyReport {
    pub source: TableRef,
    pub target: TableRef,
    pub rows_read: u64,
    pub rows_written: u64,
    /// Exact number of rows durably committed on the target when the copy ended
    /// (0 if [`TxScope::Single`] rolled back).
    pub rows_committed: u64,
    pub rows_skipped: u64,
    /// First failed rows (up to 500).
    pub errors: Vec<RowError>,
    pub cancelled: bool,
    /// True when [`TxScope::Single`] rolled back the transaction.
    pub rolled_back: bool,
    /// True when `CREATE TABLE` succeeded. Never dropped on cancel/failure.
    pub table_created: bool,
    pub fatal: Option<String>,
    pub elapsed: Duration,
}

impl TableCopyReport {
    pub fn ok(&self) -> bool {
        self.fatal.is_none() && !self.cancelled
    }
}

/// Aggregated report for [`copy_tables`].
#[derive(Clone, Debug, Default)]
pub struct MultiTableReport {
    pub tables: Vec<TableCopyReport>,
    pub total_read: u64,
    pub total_written: u64,
    pub total_committed: u64,
    pub total_skipped: u64,
    pub cancelled: bool,
    pub elapsed: Duration,
}

impl MultiTableReport {
    pub fn ok(&self) -> bool {
        !self.cancelled && self.tables.iter().all(TableCopyReport::ok)
    }
}

/// Checks whether `name` is an ordinary unquoted identifier in `source_engine`
/// (as opposed to one that requires quoting, such as mixed-case or containing
/// spaces/punctuation).
fn is_ordinary_source_ident(engine: DbKind, name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    match engine {
        DbKind::Oracle => {
            first.is_ascii_uppercase()
                && chars.all(|c| {
                    c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, '_' | '$' | '#')
                })
        }
        DbKind::Postgres => {
            (first.is_ascii_lowercase() || first == '_')
                && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        }
        DbKind::Mysql | DbKind::Sqlite | DbKind::SqlServer | DbKind::Redis => {
            (first.is_ascii_alphabetic() || first == '_')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        }
    }
}

/// Folds an ordinary unquoted identifier to the target engine's natural case
/// in `CreateNew` mode (Oracle → upper-case, PostgreSQL from Oracle →
/// lower-case). Names that need quoting are kept as-is.
pub fn fold_ident_for_target(source_engine: DbKind, target_engine: DbKind, name: &str) -> String {
    if !is_ordinary_source_ident(source_engine, name) {
        return name.to_string();
    }
    if target_engine == DbKind::Oracle && source_engine != DbKind::Oracle {
        name.to_ascii_uppercase()
    } else if target_engine == DbKind::Postgres && source_engine == DbKind::Oracle {
        name.to_ascii_lowercase()
    } else {
        name.to_string()
    }
}

fn is_generated_extra(extra: Option<&str>) -> bool {
    let Some(e) = extra else { return false };
    let l = e.to_ascii_lowercase();
    l.contains("generated") || l.contains("virtual") || l.contains("stored")
}

/// Pure planning function for a single table copy. Performs no I/O and writes
/// nothing to either connection.
///
/// * In [`CopyMode::CreateNew`], `target_structure` is ignored; ordinary
///   identifiers are folded to the target's natural case (erroring on
///   collisions), `NOT NULL` and `PRIMARY KEY` are preserved, and `not_copied`
///   lists schema features not copied in this version.
/// * In [`CopyMode::Append`], `target_structure` is **required**; source
///   columns are matched against the target (exact first, then
///   case-insensitively, erroring on ambiguity or missing target column),
///   conversions and placeholders use the target's real column types, and
///   warnings cover narrowing, unmapped `NOT NULL` target columns without
///   defaults, and mapped identity/generated target columns.
pub fn plan_table_copy(
    spec: &TableCopySpec,
    source_structure: &TableStructure,
    target_structure: Option<&TableStructure>,
) -> Result<TableCopyPlan, String> {
    if spec.source.table.trim().is_empty() {
        return Err("source table name is empty".into());
    }
    if spec.target.table.trim().is_empty() {
        return Err("target table name is empty".into());
    }
    if source_structure.columns.is_empty() {
        return Err(format!(
            "source table '{}' has no columns",
            spec.source.table
        ));
    }

    // Select source columns in requested order (or full table order).
    let selected_cols: Vec<_> = match &spec.columns {
        None => source_structure.columns.iter().collect(),
        Some(wanted) => {
            if wanted.is_empty() {
                return Err("selected column list is empty".into());
            }
            let mut out = Vec::with_capacity(wanted.len());
            for name in wanted {
                let Some(col) = source_structure
                    .columns
                    .iter()
                    .find(|c| c.name == *name)
                    .or_else(|| {
                        source_structure
                            .columns
                            .iter()
                            .find(|c| c.name.eq_ignore_ascii_case(name))
                    })
                else {
                    return Err(format!(
                        "source column '{name}' not found in table '{}'",
                        spec.source.table
                    ));
                };
                out.push(col);
            }
            out
        }
    };

    let mut columns = Vec::with_capacity(selected_cols.len());
    let mut create_cols = Vec::with_capacity(selected_cols.len());
    let mut warnings = Vec::new();
    let mut target_ref = spec.target.clone();
    let mut primary_key = Vec::new();

    match spec.mode {
        CopyMode::CreateNew => {
            target_ref.table =
                fold_ident_for_target(spec.source_engine, spec.target_engine, &spec.target.table);
            let mut seen_names = HashSet::new();
            for col in &selected_cols {
                let target_name =
                    fold_ident_for_target(spec.source_engine, spec.target_engine, &col.name);
                if !seen_names.insert(target_name.clone()) {
                    return Err(format!(
                        "column name collision after case folding: '{target_name}'"
                    ));
                }
                let mapped = map_type(spec.source_engine, spec.target_engine, &col.type_name);
                for (kind, detail) in mapped.warnings {
                    warnings.push(CopyWarning {
                        kind,
                        column: Some(col.name.clone()),
                        detail,
                    });
                }
                columns.push(ColumnPlan {
                    source_name: col.name.clone(),
                    source_type: col.type_name.clone(),
                    source_neutral: mapped.neutral.clone(),
                    target_name: target_name.clone(),
                    target_neutral: mapped.neutral,
                    target_type: mapped.target_sql.clone(),
                    nullable: col.nullable,
                    primary_key: col.primary_key,
                });
                create_cols.push(sqlgen::CreateColumn {
                    name: target_name,
                    sql_type: mapped.target_sql,
                    nullable: col.nullable,
                });
            }

            let source_pk: Vec<String> = source_structure
                .indexes
                .iter()
                .find(|i| i.primary && !i.columns.is_empty())
                .map(|i| i.columns.clone())
                .unwrap_or_else(|| {
                    source_structure
                        .columns
                        .iter()
                        .filter(|c| c.primary_key)
                        .map(|c| c.name.clone())
                        .collect()
                });

            if !source_pk.is_empty() {
                let mapped_pk: Option<Vec<&ColumnPlan>> = source_pk
                    .iter()
                    .map(|pk| columns.iter().find(|c| c.source_name == *pk))
                    .collect();
                match mapped_pk {
                    None => {
                        warnings.push(CopyWarning {
                            kind: WarningKind::PrimaryKeyIssue,
                            column: None,
                            detail: WarningDetail::PrimaryKeyOmittedSubset,
                        });
                    }
                    Some(pk_cols) => {
                        let mut has_lob_pk = false;
                        for col in &pk_cols {
                            if types::is_unbounded_lob_for_pk(spec.target_engine, &col.target_type)
                            {
                                has_lob_pk = true;
                                warnings.push(CopyWarning {
                                    kind: WarningKind::PrimaryKeyIssue,
                                    column: Some(col.target_name.clone()),
                                    detail: WarningDetail::PrimaryKeyLobUnsupported {
                                        engine: spec.target_engine,
                                        target_type: col.target_type.clone(),
                                    },
                                });
                            }
                        }
                        if !has_lob_pk {
                            primary_key =
                                pk_cols.into_iter().map(|c| c.target_name.clone()).collect();
                        }
                    }
                }
            }
        }
        CopyMode::Append => {
            let tgt = target_structure.ok_or_else(|| {
                "append mode requires target table structure metadata".to_string()
            })?;
            if tgt.columns.is_empty() {
                return Err(format!(
                    "target table '{}' has no columns",
                    spec.target.table
                ));
            }
            let mut matched_target_indices = HashSet::new();
            for col in &selected_cols {
                // Exact match first, then case-insensitive; ambiguity is an error.
                let exact: Vec<(usize, _)> = tgt
                    .columns
                    .iter()
                    .enumerate()
                    .filter(|(_, tc)| tc.name == col.name)
                    .collect();
                let (tgt_idx, tgt_col) = if exact.len() == 1 {
                    exact[0]
                } else {
                    let ci: Vec<(usize, _)> = tgt
                        .columns
                        .iter()
                        .enumerate()
                        .filter(|(_, tc)| tc.name.eq_ignore_ascii_case(&col.name))
                        .collect();
                    match ci.len() {
                        0 => {
                            return Err(format!(
                                "source column '{}' has no matching column in target table '{}'",
                                col.name, spec.target.table
                            ));
                        }
                        1 => ci[0],
                        _ => {
                            return Err(format!(
                                "source column '{}' matches multiple columns in target table '{}' case-insensitively",
                                col.name, spec.target.table
                            ));
                        }
                    }
                };
                if !matched_target_indices.insert(tgt_idx) {
                    return Err(format!(
                        "multiple source columns map to target column '{}'",
                        tgt_col.name
                    ));
                }

                let (src_neutral, src_warnings) = parse_type(spec.source_engine, &col.type_name);
                let (tgt_neutral, _tgt_warnings) =
                    parse_type(spec.target_engine, &tgt_col.type_name);
                for (kind, detail) in src_warnings {
                    warnings.push(CopyWarning {
                        kind,
                        column: Some(col.name.clone()),
                        detail,
                    });
                }
                for (kind, detail) in types::narrowing_warnings(
                    &col.type_name,
                    &tgt_col.type_name,
                    spec.target_engine,
                    &src_neutral,
                    &tgt_neutral,
                ) {
                    warnings.push(CopyWarning {
                        kind,
                        column: Some(col.name.clone()),
                        detail,
                    });
                }
                if spec.target_engine == DbKind::Oracle
                    && types::is_oracle_empty_string_affected(&tgt_neutral)
                {
                    warnings.push(CopyWarning {
                        kind: WarningKind::OracleEmptyStringAsNull,
                        column: Some(tgt_col.name.clone()),
                        detail: WarningDetail::OracleEmptyStringAsNull,
                    });
                }
                let is_generated = is_generated_extra(tgt_col.extra.as_deref());
                if tgt_col.auto_increment || is_generated {
                    warnings.push(CopyWarning {
                        kind: WarningKind::AppendIssue,
                        column: Some(tgt_col.name.clone()),
                        detail: WarningDetail::AppendTargetGenerated {
                            is_identity: tgt_col.auto_increment,
                            is_generated,
                        },
                    });
                }
                columns.push(ColumnPlan {
                    source_name: col.name.clone(),
                    source_type: col.type_name.clone(),
                    source_neutral: src_neutral,
                    target_name: tgt_col.name.clone(),
                    target_neutral: tgt_neutral,
                    target_type: tgt_col.type_name.clone(),
                    nullable: tgt_col.nullable,
                    primary_key: tgt_col.primary_key,
                });
            }
            for (idx, tc) in tgt.columns.iter().enumerate() {
                if !matched_target_indices.contains(&idx)
                    && !tc.nullable
                    && !tc.auto_increment
                    && tc.default.is_none()
                    && !is_generated_extra(tc.extra.as_deref())
                {
                    warnings.push(CopyWarning {
                        kind: WarningKind::AppendIssue,
                        column: Some(tc.name.clone()),
                        detail: WarningDetail::AppendTargetNotNullUnmapped,
                    });
                }
            }
        }
    }

    let default_count = selected_cols.iter().filter(|c| c.default.is_some()).count();
    let auto_count = selected_cols.iter().filter(|c| c.auto_increment).count();
    let non_pk_indexes = source_structure
        .indexes
        .iter()
        .filter(|i| !i.primary)
        .count();
    let fk_count = source_structure.foreign_keys.len();

    let not_copied = vec![
        NotCopiedItem {
            kind: NotCopiedKind::Defaults,
            count: default_count,
        },
        NotCopiedItem {
            kind: NotCopiedKind::NonPrimaryIndexes,
            count: non_pk_indexes,
        },
        NotCopiedItem {
            kind: NotCopiedKind::ForeignKeys,
            count: fk_count,
        },
        NotCopiedItem {
            kind: NotCopiedKind::Identity,
            count: auto_count,
        },
    ];

    let select_cols: Vec<(String, NeutralType)> = columns
        .iter()
        .map(|c| (c.source_name.clone(), c.source_neutral.clone()))
        .collect();
    let select_sql = sqlgen::select_sql(
        spec.source_engine,
        spec.source.schema.as_deref(),
        &spec.source.table,
        &select_cols,
        spec.where_clause.as_deref(),
    );

    let create_table_sql = if spec.mode == CopyMode::CreateNew {
        Some(sqlgen::create_table_sql(
            spec.target_engine,
            target_ref.schema.as_deref(),
            &target_ref.table,
            &create_cols,
            &primary_key,
        ))
    } else {
        None
    };

    Ok(TableCopyPlan {
        source_engine: spec.source_engine,
        source: spec.source.clone(),
        target_engine: spec.target_engine,
        target: target_ref,
        mode: spec.mode,
        select_sql,
        create_table_sql,
        columns,
        primary_key,
        warnings,
        not_copied,
    })
}

/// Pure planning function for multiple tables. Performs no I/O and writes
/// nothing to either connection.
pub fn plan_tables(
    specs: &[(TableCopySpec, TableStructure, Option<TableStructure>)],
) -> Result<Vec<TableCopyPlan>, String> {
    specs
        .iter()
        .map(|(spec, src, tgt)| plan_table_copy(spec, src, tgt.as_ref()))
        .collect()
}

/// Verifies that none of the lists returned by `Catalog::structure` were cut
/// at `cap`. Returns an explicit error if any list reached the limit.
pub fn check_structure_not_truncated(
    table: &str,
    s: &TableStructure,
    cap: u32,
) -> Result<(), String> {
    let limit = cap as usize;
    let index_cols: usize = s.indexes.iter().map(|i| i.columns.len()).sum();
    let fk_cols: usize = s.foreign_keys.iter().map(|f| f.columns.len()).sum();
    let ref_cols: usize = s.referenced_by.iter().map(|f| f.columns.len()).sum();
    for (label, len) in [
        ("columns", s.columns.len()),
        ("indexes", s.indexes.len()),
        ("index key columns", index_cols),
        ("foreign keys", s.foreign_keys.len()),
        ("foreign key columns", fk_cols),
        ("referenced_by", s.referenced_by.len()),
        ("referenced_by columns", ref_cols),
        ("checks", s.checks.len()),
        ("triggers", s.triggers.len()),
    ] {
        if len >= limit {
            return Err(format!(
                "table '{table}' metadata ({label}) reached the catalog read cap of {cap} and may be incomplete"
            ));
        }
    }
    Ok(())
}

/// Convenience read-only helper: inspects `spec.source` (and `spec.target` in
/// [`CopyMode::Append`]) through `catalog().structure(..., STRUCTURE_CAP)`,
/// rejects truncated metadata, and calls the pure [`plan_table_copy`]. Never
/// writes to either connection.
pub async fn inspect_and_plan(
    source_driver: &dyn Driver,
    target_driver: Option<&dyn Driver>,
    spec: &TableCopySpec,
) -> Result<TableCopyPlan, DbError> {
    let src_cat = source_driver.catalog().ok_or_else(|| {
        DbError::new(
            db_core::ErrorKind::Internal,
            "source driver does not expose catalog metadata",
        )
    })?;
    let src_schema = spec.source.schema.as_deref().unwrap_or("");
    let src_struct = src_cat
        .structure(src_schema, &spec.source.table, STRUCTURE_CAP)
        .await?;
    check_structure_not_truncated(&spec.source.table, &src_struct, STRUCTURE_CAP)
        .map_err(|m| DbError::new(db_core::ErrorKind::Internal, m))?;

    let tgt_struct = if spec.mode == CopyMode::Append {
        let tgt_drv = target_driver.ok_or_else(|| {
            DbError::new(
                db_core::ErrorKind::Internal,
                "append mode requires target_driver to inspect target table structure",
            )
        })?;
        let tgt_cat = tgt_drv.catalog().ok_or_else(|| {
            DbError::new(
                db_core::ErrorKind::Internal,
                "target driver does not expose catalog metadata",
            )
        })?;
        let tgt_schema = spec.target.schema.as_deref().unwrap_or("");
        let s = tgt_cat
            .structure(tgt_schema, &spec.target.table, STRUCTURE_CAP)
            .await?;
        check_structure_not_truncated(&spec.target.table, &s, STRUCTURE_CAP)
            .map_err(|m| DbError::new(db_core::ErrorKind::Internal, m))?;
        Some(s)
    } else {
        None
    };

    plan_table_copy(spec, &src_struct, tgt_struct.as_ref())
        .map_err(|m| DbError::new(db_core::ErrorKind::Query, m))
}
