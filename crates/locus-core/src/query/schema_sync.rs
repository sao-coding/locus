//! Pure sync SQL generation for "Compare structure".
//!
//! Changes `target` to match `source` for the ticked tables/items. Reuses
//! [`crate::query::add_column`] and [`crate::query::alter_columns`] where they
//! apply and quotes identifiers with the caller's `quote` closure (the target
//! driver's `quote_identifier`).
//!
//! MySQL and MariaDB share `DbKind::Mysql` and `Dialect::Mysql` in
//! `connection::engine`, so comparing MySQL against MariaDB is allowed.
//! Source defaults are normalized with the source server's flavour (MySQL 8
//! returns string defaults unquoted; MariaDB quotes them); the target's
//! `MysqlCaps` controls statement capabilities (`DROP CONSTRAINT` vs
//! `DROP CHECK`, `RENAME COLUMN`). Comparing any other two engines shows
//! differences with no SQL.
//!
//! Statement ordering:
//! 0. Drop foreign keys (first, including FKs on dropped tables), then drop checks and indexes
//! 1. Create missing tables (SQLite puts FKs and CHECK constraints inline; PG/Oracle/MSSQL add column comments after CREATE)
//! 2. Add / modify columns
//! 3. Add / recreate indexes (and primary key additions)
//! 4. Add / recreate foreign keys and check constraints
//! 5. Drop columns
//! 6. Drop tables (referencing tables before referenced tables)

mod columns;
mod ddl;
mod support;
#[cfg(test)]
mod tests;

pub use support::{item_selectable, missing_table_notes, table_selectable, unsupported_reason};

use crate::connection::engine;
use crate::connection::schema_diff::{DiffStatus, ItemData, RiskKind, SchemaCompare, TableCompare};
use crate::connection::store::DbKind;
use crate::query::alter_columns::{MysqlCaps, MysqlFlavor};
use crate::util::copyfmt::Dialect;
use ddl::*;
use rust_i18n::t;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use support::{index_unsupported_reason, is_sqlite_autoindex};

/// One generated statement with an optional risk warning comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncStatement {
    pub sql: String,
    pub warning: Option<String>,
    /// Execution phase (0 = drops first, 6 = drop tables last).
    pub bucket: u8,
}

/// Result of generating sync SQL for a comparison.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncPlan {
    pub can_sync: bool,
    /// Set when `can_sync` is false (cross-engine, non-SQL, or unknown MySQL/MariaDB version).
    pub blocked_reason: Option<String>,
    /// True for SQL Server scripts so `to_script` separates `DECLARE @` batches with `GO`.
    pub mssql_batches: bool,
    pub statements: Vec<SyncStatement>,
}

fn one_line_comment(s: &str) -> String {
    s.replace("\r\n", " ").replace(['\r', '\n'], " ")
}

fn renumber_mssql_vars(sql: &str, idx: usize) -> String {
    if !sql.contains("@df0") && !sql.contains("@sql0") {
        return sql.to_string();
    }
    sql.replace("@df0", &format!("@df{idx}"))
        .replace("@sql0", &format!("@sql{idx}"))
}

impl SyncPlan {
    pub fn warning_count(&self) -> usize {
        self.statements
            .iter()
            .filter(|s| s.warning.is_some())
            .count()
    }

    /// Full script text for "Open in new query" (header comments + warnings + SQL).
    pub fn to_script(&self, source_label: &str, target_label: &str) -> String {
        if !self.can_sync {
            return String::new();
        }
        let src_lbl = one_line_comment(source_label);
        let tgt_lbl = one_line_comment(target_label);
        let mut out = String::new();
        out.push_str(&format!(
            "-- {}\n",
            t!(
                "schema_compare.sql_header",
                target = tgt_lbl,
                source = src_lbl
            )
        ));
        out.push_str(&format!("-- {}\n\n", t!("schema_compare.sql_not_run")));
        let mut mssql_var_idx = 0usize;
        let mut prev_had_code = false;
        for st in &self.statements {
            let is_declare_batch = self.mssql_batches && st.sql.contains("DECLARE @");
            if is_declare_batch && prev_had_code {
                out.push_str("GO\n");
            }
            if let Some(w) = &st.warning {
                out.push_str(&format!(
                    "-- {}\n",
                    t!("schema_compare.sql_warn", msg = one_line_comment(w))
                ));
            }
            let body = if is_declare_batch {
                let s = renumber_mssql_vars(&st.sql, mssql_var_idx);
                mssql_var_idx += 1;
                s
            } else {
                st.sql.clone()
            };
            out.push_str(&body);
            if !is_declare_batch && !body.trim_end().ends_with(';') {
                out.push(';');
            }
            out.push('\n');
            if is_declare_batch {
                out.push_str("GO\n");
                prev_had_code = false;
            } else {
                prev_had_code = true;
            }
        }
        out
    }
}

/// Whether sync SQL can be generated between `source` and `target`.
///
/// MySQL and MariaDB share `DbKind::Mysql` / `Dialect::Mysql`, so they are
/// treated as the same dialect (using source flavour for defaults and target
/// `MysqlCaps` for generated statements).
pub fn sync_dialect(source: DbKind, target: DbKind) -> Result<Dialect, String> {
    let ss = engine::spec(source);
    let ts = engine::spec(target);
    if !ss.is_sql || !ts.is_sql {
        return Err(t!("schema_compare.cross_engine_non_sql").into_owned());
    }
    if ss.copy_dialect != ts.copy_dialect {
        return Err(t!(
            "schema_compare.cross_engine",
            source = ss.label,
            target = ts.label
        )
        .into_owned());
    }
    Ok(ts.copy_dialect)
}

/// Orders tables to create so referenced tables precede referencing tables.
fn order_creates<'a>(tables: Vec<&'a TableCompare>) -> Vec<&'a TableCompare> {
    let names: BTreeSet<String> = tables.iter().map(|t| t.name.to_lowercase()).collect();
    let by_name: BTreeMap<String, &'a TableCompare> =
        tables.iter().map(|t| (t.name.to_lowercase(), *t)).collect();
    let mut visited = BTreeSet::new();
    let mut out = Vec::with_capacity(tables.len());

    fn visit<'a>(
        key: &str,
        names: &BTreeSet<String>,
        by_name: &BTreeMap<String, &'a TableCompare>,
        visited: &mut BTreeSet<String>,
        out: &mut Vec<&'a TableCompare>,
    ) {
        if !visited.insert(key.to_string()) {
            return;
        }
        if let Some(tb) = by_name.get(key) {
            if let Some(src) = &tb.source {
                for fk in &src.foreign_keys {
                    let rk = fk.ref_table.to_lowercase();
                    if rk != key && names.contains(&rk) {
                        visit(&rk, names, by_name, visited, out);
                    }
                }
            }
            out.push(tb);
        }
    }

    for tb in &tables {
        visit(
            &tb.name.to_lowercase(),
            &names,
            &by_name,
            &mut visited,
            &mut out,
        );
    }
    out
}

/// Generates sync SQL for the selected items of `cmp` (`target` changed to match `source`).
pub fn generate(
    source_kind: DbKind,
    target_kind: DbKind,
    mysql_caps: MysqlCaps,
    cmp: &SchemaCompare,
    selected: &HashSet<String>,
    quote: &dyn Fn(&str) -> String,
) -> SyncPlan {
    let dialect = match sync_dialect(source_kind, target_kind) {
        Ok(d) => d,
        Err(reason) => {
            return SyncPlan {
                can_sync: false,
                blocked_reason: Some(reason),
                mssql_batches: false,
                statements: Vec::new(),
            };
        }
    };
    if dialect == Dialect::Mysql && (!cmp.source_version_known || !cmp.target_version_known) {
        return SyncPlan {
            can_sync: false,
            blocked_reason: Some(t!("schema_compare.version_unknown").into_owned()),
            mssql_batches: false,
            statements: Vec::new(),
        };
    }
    let src_flavor = if cmp.source_is_mariadb {
        MysqlFlavor::MariaDb
    } else {
        MysqlFlavor::Mysql
    };

    let target_schema = &cmp.target_schema;
    let cx = columns::ColumnCx {
        dialect,
        src_flavor,
        mysql_caps,
        target_schema,
        quote,
    };
    let mut buckets: [Vec<SyncStatement>; 7] = Default::default();
    let mut drop_fks: Vec<SyncStatement> = Vec::new();
    let mut push = |b: usize, sql: String, warning: Option<String>| {
        buckets[b].push(SyncStatement {
            sql,
            warning,
            bucket: b as u8,
        });
    };

    // 1. Collect missing tables so we can topologically sort them (important for SQLite inline FKs).
    let to_create: Vec<&TableCompare> = cmp
        .tables
        .iter()
        .filter(|t| {
            t.status == DiffStatus::OnlySource
                && table_selectable(Some(dialect), t)
                && selected.contains(&t.name)
        })
        .collect();
    for tb in order_creates(to_create) {
        let Some(src) = &tb.source else { continue };
        let notes = missing_table_notes(dialect, tb);
        let warn = (!notes.is_empty()).then(|| notes.join("; "));
        push(
            1,
            create_table_sql(dialect, src_flavor, target_schema, src, quote),
            warn,
        );
        for c in &src.columns {
            if let Some(sql) = column_comment_sql(dialect, target_schema, &src.name, c, quote) {
                push(1, sql, None);
            }
        }
        // Non-SQLite engines emit FKs and CHECK constraints in bucket 4; non-auto supported indexes go in bucket 3.
        for idx in &src.indexes {
            if idx.primary {
                continue;
            }
            if dialect == Dialect::Sqlite && is_sqlite_autoindex(&idx.name) {
                continue;
            }
            if index_unsupported_reason(dialect, idx).is_some() {
                continue;
            }
            push(
                3,
                add_index_sql(dialect, target_schema, &tb.name, idx, quote),
                None,
            );
        }
        if dialect != Dialect::Sqlite {
            for fk in &src.foreign_keys {
                push(
                    4,
                    add_fk_sql(dialect, target_schema, &tb.name, fk, quote),
                    None,
                );
            }
            for ch in &src.checks {
                push(4, add_check_sql(target_schema, &tb.name, ch, quote), None);
            }
        }
    }

    // 2. Collect extra tables to drop (ordered referencing-first, dropping their FKs in bucket 0).
    let to_drop: Vec<&TableCompare> = cmp
        .tables
        .iter()
        .filter(|t| {
            t.status == DiffStatus::OnlyTarget
                && table_selectable(Some(dialect), t)
                && selected.contains(&t.name)
        })
        .collect();
    let mut ordered_drops = order_creates(to_drop);
    ordered_drops.reverse();
    for tb in ordered_drops {
        if dialect != Dialect::Sqlite
            && let Some(tg) = &tb.target
        {
            for fk in &tg.foreign_keys {
                drop_fks.push(SyncStatement {
                    sql: drop_fk_sql(dialect, target_schema, &tb.name, fk, quote),
                    warning: None,
                    bucket: 0,
                });
            }
        }
        push(
            6,
            format!("DROP TABLE {}", qualify(target_schema, &tb.name, quote)),
            tb.risk.map(RiskKind::warning_text),
        );
    }

    // 3. Changed tables.
    for tb in &cmp.tables {
        if tb.status != DiffStatus::Changed || tb.uncertain {
            continue;
        }

        for it in &tb.items {
            if !selected.contains(&it.key) || !item_selectable(Some(dialect), tb, it) {
                continue;
            }
            let warn = it.risk.map(RiskKind::warning_text);
            match &it.data {
                ItemData::Column { .. } => {
                    let (bucket, sql) = columns::column_sql(&cx, tb, it);
                    for (ix, sql) in sql.into_iter().enumerate() {
                        push(bucket as usize, sql, warn.clone().filter(|_| ix == 0));
                    }
                }
                ItemData::Index { source, target, .. } => {
                    if let Some(tg) = target {
                        let w = (it.status == DiffStatus::OnlyTarget)
                            .then(|| warn.clone())
                            .flatten();
                        push(
                            0,
                            drop_index_sql(dialect, target_schema, &tb.name, tg, quote),
                            w,
                        );
                    }
                    if let Some(s) = source {
                        let w = (it.status != DiffStatus::OnlyTarget)
                            .then(|| warn.clone())
                            .flatten();
                        push(
                            3,
                            add_index_sql(dialect, target_schema, &tb.name, s, quote),
                            w,
                        );
                    }
                }
                ItemData::ForeignKey { source, target, .. } => {
                    if let Some(tg) = target {
                        let w = (it.status == DiffStatus::OnlyTarget)
                            .then(|| warn.clone())
                            .flatten();
                        drop_fks.push(SyncStatement {
                            sql: drop_fk_sql(dialect, target_schema, &tb.name, tg, quote),
                            warning: w,
                            bucket: 0,
                        });
                    }
                    if let Some(s) = source {
                        push(
                            4,
                            add_fk_sql(dialect, target_schema, &tb.name, s, quote),
                            None,
                        );
                    }
                }
                ItemData::Check { source, target } => {
                    if let Some(tg) = target {
                        let w = (it.status == DiffStatus::OnlyTarget)
                            .then(|| warn.clone())
                            .flatten();
                        push(
                            0,
                            drop_check_sql(dialect, mysql_caps, target_schema, &tb.name, tg, quote),
                            w,
                        );
                    }
                    if let Some(s) = source {
                        push(4, add_check_sql(target_schema, &tb.name, s, quote), None);
                    }
                }
            }
        }
    }

    drop_fks.extend(buckets.into_iter().flatten());
    SyncPlan {
        can_sync: true,
        blocked_reason: None,
        mssql_batches: dialect == Dialect::SqlServer,
        statements: drop_fks,
    }
}

/// Default selection for a comparison: every safe, verified, supported difference.
pub fn default_selection(target_dialect: Option<Dialect>, cmp: &SchemaCompare) -> HashSet<String> {
    let mut sel = HashSet::new();
    for tb in &cmp.tables {
        match tb.status {
            DiffStatus::OnlySource
                if tb.default_selected() && table_selectable(target_dialect, tb) =>
            {
                sel.insert(tb.name.clone());
            }
            DiffStatus::Changed => {
                for it in &tb.items {
                    if it.default_selected() && item_selectable(target_dialect, tb, it) {
                        sel.insert(it.key.clone());
                    }
                }
            }
            _ => {}
        }
    }
    sel
}
