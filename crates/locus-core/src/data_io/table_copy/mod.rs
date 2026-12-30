//! Copy one or more tables between database connections (same or cross-engine).
//!
//! Architecture:
//! 1. **Pure planning** ([`plan_table_copy`], [`plan_tables`]) turns source
//!    [`TableStructure`] metadata into a [`TableCopyPlan`]: the `CREATE TABLE`
//!    SQL (when creating a new table), the `SELECT` SQL, column mappings
//!    through [`NeutralType`], warnings for lossy / unsupported / Oracle
//!    empty-string types, and an explicit list of schema features not copied in
//!    this version (defaults, non-PK indexes, foreign keys, identity/serial).
//!    Planning performs no I/O and writes nothing.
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

pub mod run;
pub mod sqlgen;
pub mod types;

#[cfg(test)]
mod tests;

pub use crate::data_io::export_stream::Cancel;
pub use crate::data_io::import::{OnError, RowError, TxScope};
pub use run::{copy_table, copy_tables, new_cancel};
pub use types::{MappedType, NeutralType, WarningKind, emit_type, map_type, parse_type};

use crate::connection::store::DbKind;
use db_core::structure::TableStructure;
use db_core::{DbError, Driver};
use std::time::Duration;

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
    pub target_name: String,
    pub neutral_type: NeutralType,
    pub target_type: String,
    pub nullable: bool,
    pub primary_key: bool,
}

/// A warning emitted during pure planning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyWarning {
    pub kind: WarningKind,
    /// Affected column name, if column-specific.
    pub column: Option<String>,
    pub message: String,
}

/// Output of the pure planning step.
///
/// **Caller responsibility:** show this plan (SQL, column mapping, warnings,
/// and `not_copied` notes) to the user and pass `target` through the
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
    /// Features intentionally not copied in this version (defaults, non-PK
    /// indexes, foreign keys, identity/auto-increment).
    pub not_copied: Vec<String>,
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

/// Pure planning function for a single table copy. Performs no I/O and writes
/// nothing to either connection.
///
/// Maps every selected column through [`NeutralType`], preserves `NOT NULL` and
/// `PRIMARY KEY` (in index key order when available), collects warnings for
/// lossy/unknown/Oracle-empty-string types, and explicitly lists schema
/// features that are not copied in this version.
pub fn plan_table_copy(
    spec: &TableCopySpec,
    structure: &TableStructure,
) -> Result<TableCopyPlan, String> {
    if spec.source.table.trim().is_empty() {
        return Err("source table name is empty".into());
    }
    if spec.target.table.trim().is_empty() {
        return Err("target table name is empty".into());
    }
    if structure.columns.is_empty() {
        return Err(format!(
            "source table '{}' has no columns",
            spec.source.table
        ));
    }

    // Select source columns in requested order (or full table order).
    let selected_cols: Vec<_> = match &spec.columns {
        None => structure.columns.iter().collect(),
        Some(wanted) => {
            if wanted.is_empty() {
                return Err("selected column list is empty".into());
            }
            let mut out = Vec::with_capacity(wanted.len());
            for name in wanted {
                let Some(col) = structure
                    .columns
                    .iter()
                    .find(|c| c.name == *name)
                    .or_else(|| {
                        structure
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

    for col in &selected_cols {
        let mapped = map_type(spec.source_engine, spec.target_engine, &col.type_name);
        for (kind, message) in mapped.warnings {
            warnings.push(CopyWarning {
                kind,
                column: Some(col.name.clone()),
                message,
            });
        }
        columns.push(ColumnPlan {
            source_name: col.name.clone(),
            source_type: col.type_name.clone(),
            target_name: col.name.clone(),
            neutral_type: mapped.neutral,
            target_type: mapped.target_sql.clone(),
            nullable: col.nullable,
            primary_key: col.primary_key,
        });
        create_cols.push(sqlgen::CreateColumn {
            name: col.name.clone(),
            sql_type: mapped.target_sql,
            nullable: col.nullable,
        });
    }

    // Determine primary key order from the primary index if present, otherwise column order.
    let source_pk: Vec<String> = structure
        .indexes
        .iter()
        .find(|i| i.primary && !i.columns.is_empty())
        .map(|i| i.columns.clone())
        .unwrap_or_else(|| {
            structure
                .columns
                .iter()
                .filter(|c| c.primary_key)
                .map(|c| c.name.clone())
                .collect()
        });

    let mut primary_key = Vec::new();
    if spec.mode == CopyMode::CreateNew && !source_pk.is_empty() {
        let all_present = source_pk
            .iter()
            .all(|pk| columns.iter().any(|c| c.source_name == *pk));
        if !all_present {
            warnings.push(CopyWarning {
                kind: WarningKind::PrimaryKeyIssue,
                column: None,
                message: "primary key omitted because the selected column subset does not include all key columns".to_string(),
            });
        } else {
            let mut has_lob_pk = false;
            for pk_name in &source_pk {
                if let Some(col) = columns.iter().find(|c| c.source_name == *pk_name)
                    && types::is_unbounded_lob_for_pk(spec.target_engine, &col.target_type)
                {
                    has_lob_pk = true;
                    warnings.push(CopyWarning {
                        kind: WarningKind::PrimaryKeyIssue,
                        column: Some(pk_name.clone()),
                        message: format!(
                            "column '{pk_name}' maps to '{}', which cannot be used directly in a primary key on {:?}",
                            col.target_type, spec.target_engine
                        ),
                    });
                }
            }
            if !has_lob_pk {
                primary_key = source_pk;
            }
        }
    }

    // Always report features not copied in this version.
    let mut not_copied = Vec::new();
    let default_count = selected_cols.iter().filter(|c| c.default.is_some()).count();
    let auto_count = selected_cols.iter().filter(|c| c.auto_increment).count();
    let non_pk_indexes = structure.indexes.iter().filter(|i| !i.primary).count();
    let fk_count = structure.foreign_keys.len();

    if default_count > 0 {
        not_copied.push(format!(
            "column defaults ({default_count}) are not copied in this version"
        ));
    } else {
        not_copied.push("column defaults are not copied in this version".into());
    }
    if non_pk_indexes > 0 {
        not_copied.push(format!(
            "non-primary indexes ({non_pk_indexes}) are not copied in this version"
        ));
    } else {
        not_copied.push("non-primary indexes are not copied in this version".into());
    }
    if fk_count > 0 {
        not_copied.push(format!(
            "foreign keys ({fk_count}) are not copied in this version"
        ));
    } else {
        not_copied.push("foreign keys are not copied in this version".into());
    }
    if auto_count > 0 {
        not_copied.push(format!(
            "identity / auto-increment ({auto_count}) is not copied in this version"
        ));
    } else {
        not_copied.push("identity / auto-increment is not copied in this version".into());
    }

    let select_cols: Vec<String> = columns.iter().map(|c| c.source_name.clone()).collect();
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
            spec.target.schema.as_deref(),
            &spec.target.table,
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
        target: spec.target.clone(),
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
    specs: &[(TableCopySpec, TableStructure)],
) -> Result<Vec<TableCopyPlan>, String> {
    specs
        .iter()
        .map(|(spec, structure)| plan_table_copy(spec, structure))
        .collect()
}

/// Convenience read-only helper: inspects `spec.source`'s structure through
/// `source_driver.catalog()` and calls the pure [`plan_table_copy`]. Never
/// writes to either connection.
pub async fn inspect_and_plan(
    source_driver: &dyn Driver,
    spec: &TableCopySpec,
) -> Result<TableCopyPlan, DbError> {
    let cat = source_driver.catalog().ok_or_else(|| {
        DbError::new(
            db_core::ErrorKind::Internal,
            "source driver does not expose catalog metadata",
        )
    })?;
    let schema = spec.source.schema.as_deref().unwrap_or("");
    let structure = cat.structure(schema, &spec.source.table, 1000).await?;
    plan_table_copy(spec, &structure).map_err(|m| DbError::new(db_core::ErrorKind::Query, m))
}
