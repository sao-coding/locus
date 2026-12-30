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

use crate::connection::engine;
use crate::connection::schema_diff::{
    DiffItem, DiffStatus, ItemData, RiskKind, SchemaCompare, TableCompare, TableDef, is_pg_nextval,
};
use crate::connection::store::DbKind;
use crate::query::add_column::{self, NewColumn, Position};
use crate::query::alter_columns::{
    self, EditColumn, MysqlCaps, MysqlFlavor, is_mysql_generated_extra, mysql_on_update_clause,
    seed_default,
};
use crate::util::copyfmt::Dialect;
use db_core::structure::{StructCheck, StructColumn, StructForeignKey, StructIndex, bare_check};
use rust_i18n::t;
use std::collections::{BTreeMap, BTreeSet, HashSet};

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

fn is_sqlite_autoindex(name: &str) -> bool {
    name.to_ascii_lowercase().starts_with("sqlite_autoindex_")
}

fn is_generated_col(d: Dialect, c: &StructColumn) -> bool {
    match d {
        Dialect::Mysql => is_mysql_generated_extra(c.extra.as_deref()),
        Dialect::SqlServer => c
            .extra
            .as_deref()
            .is_some_and(|e| e.trim_start().to_ascii_uppercase().starts_with("AS ")),
        _ => false,
    }
}

fn is_sqlite_non_constant_default(raw: &str) -> bool {
    let u = raw.trim().to_ascii_uppercase();
    if u.is_empty() {
        return false;
    }
    matches!(
        u.as_str(),
        "CURRENT_TIME" | "CURRENT_DATE" | "CURRENT_TIMESTAMP"
    ) || (u.contains('(') && !u.starts_with('\''))
}

fn format_sqlite_default(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }
    let u = s.to_ascii_uppercase();
    let is_literal_num = s
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'+' | b'-'));
    let is_quoted = s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2;
    let is_keyword = matches!(
        u.as_str(),
        "NULL" | "TRUE" | "FALSE" | "CURRENT_TIME" | "CURRENT_DATE" | "CURRENT_TIMESTAMP"
    );
    let is_paren = s.starts_with('(') && s.ends_with(')');
    if is_literal_num || is_quoted || is_keyword || is_paren {
        s.to_string()
    } else {
        format!("({s})")
    }
}

fn is_unique_constraint_index(idx: &StructIndex) -> bool {
    idx.kind.to_ascii_lowercase().contains("(constraint)")
}

fn index_kind_norm(kind: &str) -> String {
    kind.trim()
        .to_ascii_lowercase()
        .replace("(constraint)", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Checks whether a non-primary index can be safely emitted in `d`.
fn index_unsupported_reason(d: Dialect, idx: &StructIndex) -> Option<String> {
    if idx.columns.iter().any(|c| c.trim() == "<expr>") {
        return Some(t!("schema_compare.unsup_expr_index").into_owned());
    }
    let k = index_kind_norm(&idx.kind);
    if k.contains("(expr)") {
        return Some(t!("schema_compare.unsup_expr_index").into_owned());
    }
    if k.contains("partial") || k.contains("filtered") {
        return Some(t!("schema_compare.unsup_partial_index").into_owned());
    }
    let ok = match d {
        Dialect::Mysql => matches!(
            k.as_str(),
            "" | "btree" | "normal" | "hash" | "fulltext" | "spatial"
        ),
        Dialect::Postgres => matches!(
            k.as_str(),
            "" | "btree" | "hash" | "gin" | "gist" | "brin" | "spgist"
        ),
        Dialect::Oracle => matches!(k.as_str(), "" | "normal" | "btree"),
        Dialect::SqlServer => matches!(k.as_str(), "" | "clustered" | "nonclustered"),
        Dialect::Sqlite => matches!(k.as_str(), "" | "btree"),
    };
    if !ok {
        return Some(
            t!(
                "schema_compare.unsup_idx_kind",
                kind = idx.kind.trim().to_string()
            )
            .into_owned(),
        );
    }
    None
}

/// Notes about parts of a missing table that `CREATE TABLE` cannot copy faithfully.
pub fn missing_table_notes(d: Dialect, tb: &TableCompare) -> Vec<String> {
    let mut notes = Vec::new();
    let Some(src) = &tb.source else {
        return notes;
    };
    for c in &src.columns {
        if is_generated_col(d, c) && d == Dialect::Mysql {
            notes.push(
                t!(
                    "schema_compare.note_omitted_generated",
                    name = c.name.clone()
                )
                .into_owned(),
            );
        }
    }
    for idx in &src.indexes {
        if idx.primary {
            continue;
        }
        if let Some(reason) = index_unsupported_reason(d, idx) {
            notes.push(
                t!(
                    "schema_compare.note_omitted_index",
                    name = idx.name.clone(),
                    reason = reason
                )
                .into_owned(),
            );
        }
    }
    notes
}

/// Human-readable reason when the target dialect cannot sync `item` directly.
/// Items returning `Some` get no checkbox and never emit SQL.
pub fn unsupported_reason(
    target_dialect: Dialect,
    table: &TableCompare,
    item: &DiffItem,
) -> Option<String> {
    if !item.is_diff() {
        return None;
    }
    if item.uncertain || table.uncertain {
        return Some(t!("schema_compare.unsup_incomplete_detail").into_owned());
    }
    if table.status != DiffStatus::Changed {
        return None;
    }
    match &item.data {
        ItemData::Column {
            source,
            target,
            type_diff,
            null_diff,
            pk_diff,
            default_diff,
            auto_diff,
            comment_diff,
            on_update_diff,
            generated_diff,
        } => {
            if item.status == DiffStatus::Changed
                && *comment_diff
                && source
                    .as_ref()
                    .and_then(|s| {
                        s.comment
                            .as_deref()
                            .map(str::trim)
                            .filter(|x| !x.is_empty())
                    })
                    .is_none()
                && !*type_diff
                && !*null_diff
                && !*default_diff
                && !*auto_diff
                && !*on_update_diff
                && !*generated_diff
                && !*pk_diff
            {
                return Some(t!("schema_compare.unsup_comment_kept").into_owned());
            }
            // PK-only change is owned by the table's PRIMARY index item.
            if item.status == DiffStatus::Changed
                && *pk_diff
                && !*type_diff
                && !*null_diff
                && !*default_diff
                && !*auto_diff
                && !*comment_diff
                && !*on_update_diff
                && !*generated_diff
            {
                return Some(t!("schema_compare.unsup_pk_in_indexes").into_owned());
            }
            if let Some(s) = source
                && matches!(item.status, DiffStatus::OnlySource | DiffStatus::Changed)
                && is_generated_col(target_dialect, s)
            {
                return Some(t!("schema_compare.unsup_generated_col").into_owned());
            }
            if let Some(tg) = target
                && item.status == DiffStatus::Changed
                && is_generated_col(target_dialect, tg)
            {
                return Some(t!("schema_compare.unsup_generated_col").into_owned());
            }
            if target_dialect == Dialect::Sqlite {
                match item.status {
                    DiffStatus::Changed
                        if *type_diff
                            || *null_diff
                            || *pk_diff
                            || *default_diff
                            || *auto_diff
                            || *on_update_diff
                            || *generated_diff =>
                    {
                        return Some(t!("schema_compare.unsup_sqlite_alter").into_owned());
                    }
                    DiffStatus::Changed if *comment_diff => {
                        return Some(t!("schema_compare.unsup_sqlite_alter").into_owned());
                    }
                    DiffStatus::OnlySource => {
                        let s = source.as_ref()?;
                        if s.primary_key || s.auto_increment {
                            return Some(t!("schema_compare.unsup_sqlite_add_pk").into_owned());
                        }
                        let def = s
                            .default
                            .as_deref()
                            .map(str::trim)
                            .filter(|x| !x.is_empty());
                        if !s.nullable && def.is_none() {
                            return Some(
                                t!("schema_compare.unsup_sqlite_add_required").into_owned(),
                            );
                        }
                        if def.is_some_and(is_sqlite_non_constant_default) {
                            return Some(
                                t!("schema_compare.unsup_sqlite_add_expr_default").into_owned(),
                            );
                        }
                    }
                    DiffStatus::OnlyTarget => {
                        let tg = target.as_ref()?;
                        if tg.primary_key {
                            return Some(t!("schema_compare.unsup_sqlite_drop_pk").into_owned());
                        }
                        let indexed = table.target.as_ref().is_some_and(|tt| {
                            tt.indexes.iter().any(|idx| {
                                idx.columns.iter().any(|c| c.eq_ignore_ascii_case(&tg.name))
                            })
                        });
                        if indexed {
                            return Some(
                                t!("schema_compare.unsup_sqlite_drop_indexed").into_owned(),
                            );
                        }
                    }
                    _ => {}
                }
            }
            None
        }
        ItemData::Index { source, target, .. } => {
            if target_dialect == Dialect::Sqlite {
                let s_auto = source
                    .as_ref()
                    .is_some_and(|i| i.primary || is_sqlite_autoindex(&i.name));
                let t_auto = target
                    .as_ref()
                    .is_some_and(|i| i.primary || is_sqlite_autoindex(&i.name));
                if s_auto || t_auto {
                    return Some(t!("schema_compare.unsup_sqlite_autoindex").into_owned());
                }
            }
            // Only allow dropping UNIQUE indexes on PG/SQL Server when the catalog
            // tells us whether they back a UNIQUE constraint (`(constraint)` marker).
            if matches!(target_dialect, Dialect::Postgres | Dialect::SqlServer)
                && let Some(tg) = target
                && tg.unique
                && !tg.primary
                && !is_unique_constraint_index(tg)
                && matches!(item.status, DiffStatus::OnlyTarget | DiffStatus::Changed)
            {
                return Some(t!("schema_compare.unsup_unique_constraint_idx").into_owned());
            }
            if let Some(s) = source
                && !s.primary
                && let Some(reason) = index_unsupported_reason(target_dialect, s)
            {
                return Some(reason);
            }
            None
        }
        ItemData::ForeignKey { .. } if target_dialect == Dialect::Sqlite => {
            Some(t!("schema_compare.unsup_sqlite_fk").into_owned())
        }
        ItemData::Check { .. } if target_dialect == Dialect::Sqlite => {
            Some(t!("schema_compare.unsup_sqlite_check").into_owned())
        }
        _ => None,
    }
}

/// Whether `item` can be ticked in the UI (supported, different, and verified).
pub fn item_selectable(
    target_dialect: Option<Dialect>,
    table: &TableCompare,
    item: &DiffItem,
) -> bool {
    if !item.is_diff() || item.uncertain || table.uncertain || table.status != DiffStatus::Changed {
        return false;
    }
    let Some(d) = target_dialect else {
        return false;
    };
    unsupported_reason(d, table, item).is_none()
}

/// Whether `table` as a whole can be ticked (missing/extra tables directly, or
/// changed tables when at least one diff item is selectable).
pub fn table_selectable(target_dialect: Option<Dialect>, table: &TableCompare) -> bool {
    if target_dialect.is_none() || table.uncertain {
        return false;
    }
    match table.status {
        DiffStatus::OnlySource => table.source.as_ref().is_some_and(|s| s.detail_loaded),
        DiffStatus::OnlyTarget => table.target.as_ref().is_some_and(|t| t.detail_loaded),
        DiffStatus::Changed => table
            .items
            .iter()
            .any(|i| item_selectable(target_dialect, table, i)),
        DiffStatus::Same => false,
    }
}

fn qualify(schema: &str, table: &str, quote: &dyn Fn(&str) -> String) -> String {
    add_column::qualify(schema, table, quote)
}

fn col_list(cols: &[String], quote: &dyn Fn(&str) -> String) -> String {
    cols.iter().map(|c| quote(c)).collect::<Vec<_>>().join(", ")
}

fn norm_fk_rule(rule: &str) -> Option<String> {
    let r = rule.trim().to_ascii_uppercase();
    if r.is_empty() || r == "NO ACTION" {
        None
    } else {
        Some(r)
    }
}

fn fk_clause(
    d: Dialect,
    f: &StructForeignKey,
    target_schema: &str,
    quote: &dyn Fn(&str) -> String,
    include_constraint_name: bool,
) -> String {
    let ref_qual = if d == Dialect::Sqlite {
        // SQLite foreign keys cannot be schema-qualified.
        quote(&f.ref_table)
    } else if !f.ref_schema.is_empty() && !f.ref_schema.eq_ignore_ascii_case(&f.schema) {
        // Cross-schema reference points at a specific external schema.
        qualify(&f.ref_schema, &f.ref_table, quote)
    } else {
        // Same-schema reference resolves in the target schema.
        qualify(target_schema, &f.ref_table, quote)
    };
    let mut s = if include_constraint_name && !f.name.is_empty() {
        format!("CONSTRAINT {} ", quote(&f.name))
    } else {
        String::new()
    };
    s.push_str(&format!(
        "FOREIGN KEY ({}) REFERENCES {} ({})",
        col_list(&f.columns, quote),
        ref_qual,
        col_list(&f.ref_columns, quote)
    ));
    if let Some(del) = norm_fk_rule(&f.on_delete) {
        s.push_str(&format!(" ON DELETE {del}"));
    }
    if let Some(upd) = norm_fk_rule(&f.on_update) {
        s.push_str(&format!(" ON UPDATE {upd}"));
    }
    s
}

fn normalized_source_default(
    d: Dialect,
    src_flavor: MysqlFlavor,
    c: &StructColumn,
) -> Option<String> {
    if d == Dialect::Postgres && c.auto_increment && is_pg_nextval(c.default.as_deref()) {
        return None;
    }
    let seeded = seed_default(
        d,
        src_flavor,
        &c.type_name,
        c.default.as_deref(),
        c.extra.as_deref(),
    )?;
    if d == Dialect::Sqlite {
        let f = format_sqlite_default(&seeded);
        (!f.is_empty()).then_some(f)
    } else {
        Some(seeded)
    }
}

fn create_table_col_def(
    d: Dialect,
    src_flavor: MysqlFlavor,
    c: &StructColumn,
    single_pk: bool,
    quote: &dyn Fn(&str) -> String,
) -> String {
    let qname = quote(&c.name);
    let ty = c.type_name.trim();
    if d == Dialect::Sqlite && single_pk && c.primary_key && ty.eq_ignore_ascii_case("integer") {
        let mut s = format!("{qname} {ty} PRIMARY KEY");
        if let Some(def) = normalized_source_default(d, src_flavor, c) {
            s.push_str(&format!(" DEFAULT {def}"));
        }
        return s;
    }
    let mut parts = vec![format!("{qname} {ty}")];
    if let Some(def) = normalized_source_default(d, src_flavor, c) {
        parts.push(format!("DEFAULT {def}"));
    }
    match d {
        Dialect::Mysql => {
            parts.push(if c.nullable { "NULL" } else { "NOT NULL" }.to_string());
            if let Some(on_upd) = mysql_on_update_clause(c.extra.as_deref()) {
                parts.push(on_upd);
            }
            if c.auto_increment {
                parts.push("AUTO_INCREMENT".to_string());
            }
            if let Some(cmt) = c
                .comment
                .as_deref()
                .map(str::trim)
                .filter(|x| !x.is_empty())
            {
                parts.push(format!("COMMENT {}", add_column::literal(cmt)));
            }
        }
        Dialect::Postgres => {
            if !c.nullable {
                parts.push("NOT NULL".to_string());
            }
            if c.auto_increment {
                parts.push("GENERATED BY DEFAULT AS IDENTITY".to_string());
            }
        }
        Dialect::Oracle => {
            if c.auto_increment {
                parts.push("GENERATED BY DEFAULT AS IDENTITY".to_string());
            }
            if !c.nullable {
                parts.push("NOT NULL".to_string());
            }
        }
        Dialect::SqlServer => {
            if c.auto_increment {
                parts.push("IDENTITY(1,1)".to_string());
            }
            parts.push(if c.nullable { "NULL" } else { "NOT NULL" }.to_string());
        }
        Dialect::Sqlite => {
            if !c.nullable {
                parts.push("NOT NULL".to_string());
            }
        }
    }
    parts.join(" ")
}

fn create_table_comment_stmts(
    d: Dialect,
    target_schema: &str,
    tbl: &TableDef,
    quote: &dyn Fn(&str) -> String,
) -> Vec<String> {
    let mut out = Vec::new();
    let qual = qualify(target_schema, &tbl.name, quote);
    for c in &tbl.columns {
        let Some(cmt) = c
            .comment
            .as_deref()
            .map(str::trim)
            .filter(|x| !x.is_empty())
        else {
            continue;
        };
        match d {
            Dialect::Postgres | Dialect::Oracle => {
                out.push(format!(
                    "COMMENT ON COLUMN {qual}.{} IS {}",
                    quote(&c.name),
                    add_column::literal(cmt)
                ));
            }
            Dialect::SqlServer => {
                out.push(add_column::mssql_comment(
                    "sp_addextendedproperty",
                    target_schema,
                    &tbl.name,
                    &c.name,
                    Some(cmt),
                ));
            }
            Dialect::Mysql | Dialect::Sqlite => {}
        }
    }
    out
}

fn create_table_sql(
    d: Dialect,
    src_flavor: MysqlFlavor,
    target_schema: &str,
    tbl: &TableDef,
    quote: &dyn Fn(&str) -> String,
) -> String {
    let qual = qualify(target_schema, &tbl.name, quote);
    let pk_cols: Vec<String> = tbl
        .indexes
        .iter()
        .find(|i| i.primary)
        .map(|i| i.columns.clone())
        .unwrap_or_else(|| {
            tbl.columns
                .iter()
                .filter(|c| c.primary_key)
                .map(|c| c.name.clone())
                .collect()
        });
    let single_int_pk = d == Dialect::Sqlite
        && pk_cols.len() == 1
        && tbl
            .columns
            .iter()
            .any(|c| c.primary_key && c.type_name.trim().eq_ignore_ascii_case("integer"));

    let mut lines: Vec<String> = tbl
        .columns
        .iter()
        .filter(|c| !(d == Dialect::Mysql && is_mysql_generated_extra(c.extra.as_deref())))
        .map(|c| {
            format!(
                "  {}",
                create_table_col_def(d, src_flavor, c, single_int_pk, quote)
            )
        })
        .collect();

    if !pk_cols.is_empty() && !single_int_pk {
        lines.push(format!("  PRIMARY KEY ({})", col_list(&pk_cols, quote)));
    }

    if d == Dialect::Sqlite {
        // SQLite cannot add UNIQUE autoindexes, FKs or CHECK constraints via ALTER TABLE later.
        for idx in &tbl.indexes {
            if !idx.primary && idx.unique && is_sqlite_autoindex(&idx.name) {
                lines.push(format!("  UNIQUE ({})", col_list(&idx.columns, quote)));
            }
        }
        for fk in &tbl.foreign_keys {
            lines.push(format!(
                "  {}",
                fk_clause(d, fk, target_schema, quote, false)
            ));
        }
        for ch in &tbl.checks {
            let expr = bare_check(&ch.expression);
            if !expr.is_empty() {
                if !ch.name.is_empty() && !ch.name.to_ascii_lowercase().starts_with("check_") {
                    lines.push(format!("  CONSTRAINT {} CHECK ({expr})", quote(&ch.name)));
                } else {
                    lines.push(format!("  CHECK ({expr})"));
                }
            }
        }
    }

    format!("CREATE TABLE {qual} (\n{}\n)", lines.join(",\n"))
}

fn drop_index_sql(
    d: Dialect,
    target_schema: &str,
    table: &str,
    idx: &StructIndex,
    quote: &dyn Fn(&str) -> String,
) -> String {
    let qual = qualify(target_schema, table, quote);
    if idx.primary {
        return match d {
            Dialect::Mysql => format!("ALTER TABLE {qual} DROP PRIMARY KEY"),
            Dialect::Postgres | Dialect::Oracle | Dialect::SqlServer => {
                format!("ALTER TABLE {qual} DROP CONSTRAINT {}", quote(&idx.name))
            }
            Dialect::Sqlite => unreachable!("SQLite PK drop is unsupported"),
        };
    }
    match d {
        Dialect::Mysql => format!("ALTER TABLE {qual} DROP INDEX {}", quote(&idx.name)),
        Dialect::Postgres | Dialect::Oracle | Dialect::SqlServer
            if is_unique_constraint_index(idx) =>
        {
            format!("ALTER TABLE {qual} DROP CONSTRAINT {}", quote(&idx.name))
        }
        Dialect::Postgres | Dialect::Oracle | Dialect::Sqlite => {
            format!("DROP INDEX {}", qualify(target_schema, &idx.name, quote))
        }
        Dialect::SqlServer => format!("DROP INDEX {} ON {qual}", quote(&idx.name)),
    }
}

fn add_index_sql(
    d: Dialect,
    target_schema: &str,
    table: &str,
    idx: &StructIndex,
    quote: &dyn Fn(&str) -> String,
) -> String {
    let qual = qualify(target_schema, table, quote);
    let cols = col_list(&idx.columns, quote);
    let k = index_kind_norm(&idx.kind);
    if idx.primary {
        return match d {
            Dialect::Mysql => format!("ALTER TABLE {qual} ADD PRIMARY KEY ({cols})"),
            Dialect::Postgres | Dialect::Oracle | Dialect::SqlServer => {
                if idx.name.is_empty() {
                    format!("ALTER TABLE {qual} ADD PRIMARY KEY ({cols})")
                } else {
                    format!(
                        "ALTER TABLE {qual} ADD CONSTRAINT {} PRIMARY KEY ({cols})",
                        quote(&idx.name)
                    )
                }
            }
            Dialect::Sqlite => unreachable!("SQLite PK add is unsupported"),
        };
    }
    if idx.unique
        && is_unique_constraint_index(idx)
        && matches!(d, Dialect::Postgres | Dialect::Oracle | Dialect::SqlServer)
    {
        return if idx.name.is_empty() {
            format!("ALTER TABLE {qual} ADD UNIQUE ({cols})")
        } else {
            format!(
                "ALTER TABLE {qual} ADD CONSTRAINT {} UNIQUE ({cols})",
                quote(&idx.name)
            )
        };
    }
    let uniq = if idx.unique { "UNIQUE " } else { "" };
    match d {
        Dialect::Mysql => match k.as_str() {
            "fulltext" => format!(
                "ALTER TABLE {qual} ADD FULLTEXT INDEX {} ({cols})",
                quote(&idx.name)
            ),
            "spatial" => format!(
                "ALTER TABLE {qual} ADD SPATIAL INDEX {} ({cols})",
                quote(&idx.name)
            ),
            "hash" => format!(
                "ALTER TABLE {qual} ADD {uniq}INDEX {} ({cols}) USING HASH",
                quote(&idx.name)
            ),
            _ => format!(
                "ALTER TABLE {qual} ADD {uniq}INDEX {} ({cols})",
                quote(&idx.name)
            ),
        },
        Dialect::Postgres => match k.as_str() {
            "" | "btree" => format!("CREATE {uniq}INDEX {} ON {qual} ({cols})", quote(&idx.name)),
            other => format!(
                "CREATE {uniq}INDEX {} ON {qual} USING {} ({cols})",
                quote(&idx.name),
                other.to_ascii_uppercase()
            ),
        },
        Dialect::Oracle => format!(
            "CREATE {uniq}INDEX {} ON {qual} ({cols})",
            qualify(target_schema, &idx.name, quote)
        ),
        Dialect::Sqlite => {
            // SQLite qualifies the index name only; `ON schema.table` is a syntax error.
            format!(
                "CREATE {uniq}INDEX {} ON {} ({cols})",
                qualify(target_schema, &idx.name, quote),
                quote(table)
            )
        }
        Dialect::SqlServer => {
            let kind_kw = if k == "clustered" { "CLUSTERED " } else { "" };
            format!(
                "CREATE {uniq}{kind_kw}INDEX {} ON {qual} ({cols})",
                quote(&idx.name)
            )
        }
    }
}

fn drop_fk_sql(
    d: Dialect,
    target_schema: &str,
    table: &str,
    fk: &StructForeignKey,
    quote: &dyn Fn(&str) -> String,
) -> String {
    let qual = qualify(target_schema, table, quote);
    match d {
        Dialect::Mysql => format!("ALTER TABLE {qual} DROP FOREIGN KEY {}", quote(&fk.name)),
        Dialect::Postgres | Dialect::Oracle | Dialect::SqlServer => {
            format!("ALTER TABLE {qual} DROP CONSTRAINT {}", quote(&fk.name))
        }
        Dialect::Sqlite => unreachable!("SQLite FK drop is unsupported"),
    }
}

fn add_fk_sql(
    d: Dialect,
    target_schema: &str,
    table: &str,
    fk: &StructForeignKey,
    quote: &dyn Fn(&str) -> String,
) -> String {
    let qual = qualify(target_schema, table, quote);
    format!(
        "ALTER TABLE {qual} ADD {}",
        fk_clause(d, fk, target_schema, quote, true)
    )
}

fn drop_check_sql(
    d: Dialect,
    mysql_caps: MysqlCaps,
    target_schema: &str,
    table: &str,
    ch: &StructCheck,
    quote: &dyn Fn(&str) -> String,
) -> String {
    let qual = qualify(target_schema, table, quote);
    match d {
        Dialect::Mysql if mysql_caps.flavor == MysqlFlavor::MariaDb => {
            // MariaDB uses DROP CONSTRAINT for CHECK constraints.
            format!("ALTER TABLE {qual} DROP CONSTRAINT {}", quote(&ch.name))
        }
        Dialect::Mysql => format!("ALTER TABLE {qual} DROP CHECK {}", quote(&ch.name)),
        Dialect::Postgres | Dialect::Oracle | Dialect::SqlServer => {
            format!("ALTER TABLE {qual} DROP CONSTRAINT {}", quote(&ch.name))
        }
        Dialect::Sqlite => unreachable!("SQLite CHECK drop is unsupported"),
    }
}

fn add_check_sql(
    target_schema: &str,
    table: &str,
    ch: &StructCheck,
    quote: &dyn Fn(&str) -> String,
) -> String {
    let qual = qualify(target_schema, table, quote);
    let expr = bare_check(&ch.expression);
    if ch.name.is_empty() {
        format!("ALTER TABLE {qual} ADD CHECK ({expr})")
    } else {
        format!(
            "ALTER TABLE {qual} ADD CONSTRAINT {} CHECK ({expr})",
            quote(&ch.name)
        )
    }
}

fn mysql_modify_col(
    qual: &str,
    src_flavor: MysqlFlavor,
    s: &StructColumn,
    comment: Option<&str>,
    quote: &dyn Fn(&str) -> String,
) -> String {
    let mut def = format!("{} {}", quote(&s.name), s.type_name.trim());
    if let Some(d) = normalized_source_default(Dialect::Mysql, src_flavor, s) {
        def.push_str(&format!(" DEFAULT {d}"));
    }
    def.push_str(if s.nullable { " NULL" } else { " NOT NULL" });
    if let Some(on_upd) = mysql_on_update_clause(s.extra.as_deref()) {
        def.push(' ');
        def.push_str(&on_upd);
    }
    if s.auto_increment {
        def.push_str(" AUTO_INCREMENT");
    }
    if let Some(c) = comment.map(str::trim).filter(|x| !x.is_empty()) {
        def.push_str(&format!(" COMMENT {}", add_column::literal(c)));
    }
    format!("ALTER TABLE {qual} MODIFY COLUMN {def}")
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
        for cmt_sql in create_table_comment_stmts(dialect, target_schema, src, quote) {
            push(1, cmt_sql, None);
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

        let qual = qualify(target_schema, &tb.name, quote);
        for it in &tb.items {
            if !selected.contains(&it.key) || !item_selectable(Some(dialect), tb, it) {
                continue;
            }
            let warn = it.risk.map(RiskKind::warning_text);
            match &it.data {
                ItemData::Column {
                    source,
                    target,
                    auto_diff,
                    comment_diff,
                    on_update_diff,
                    ..
                } => match it.status {
                    DiffStatus::OnlySource => {
                        let Some(s) = source else { continue };
                        let def =
                            normalized_source_default(dialect, src_flavor, s).unwrap_or_default();
                        if dialect == Dialect::Postgres && s.auto_increment {
                            let mut sql = format!(
                                "ALTER TABLE {qual} ADD COLUMN {} {}",
                                quote(&s.name),
                                s.type_name.trim()
                            );
                            if !s.nullable {
                                sql.push_str(" NOT NULL");
                            }
                            sql.push_str(" GENERATED BY DEFAULT AS IDENTITY");
                            push(2, sql, warn);
                            if let Some(cmt) = s
                                .comment
                                .as_deref()
                                .map(str::trim)
                                .filter(|x| !x.is_empty())
                            {
                                push(
                                    2,
                                    format!(
                                        "COMMENT ON COLUMN {qual}.{} IS {}",
                                        quote(&s.name),
                                        add_column::literal(cmt)
                                    ),
                                    None,
                                );
                            }
                            continue;
                        }
                        if dialect == Dialect::Mysql
                            && mysql_on_update_clause(s.extra.as_deref()).is_some()
                        {
                            let mut sql = format!(
                                "ALTER TABLE {qual} ADD COLUMN {} {}",
                                quote(&s.name),
                                s.type_name.trim()
                            );
                            if !def.is_empty() {
                                sql.push_str(&format!(" DEFAULT {def}"));
                            }
                            sql.push_str(if s.nullable { " NULL" } else { " NOT NULL" });
                            if let Some(ou) = mysql_on_update_clause(s.extra.as_deref()) {
                                sql.push(' ');
                                sql.push_str(&ou);
                            }
                            if let Some(cmt) = s
                                .comment
                                .as_deref()
                                .map(str::trim)
                                .filter(|x| !x.is_empty())
                            {
                                sql.push_str(&format!(" COMMENT {}", add_column::literal(cmt)));
                            }
                            push(2, sql, warn);
                            continue;
                        }
                        let nc = NewColumn {
                            name: s.name.clone(),
                            type_sql: s.type_name.clone(),
                            nullable: s.nullable,
                            default_sql: def,
                            comment: if dialect == Dialect::Sqlite {
                                String::new()
                            } else {
                                s.comment.clone().unwrap_or_default()
                            },
                            position: Position::End,
                        };
                        if let Ok(stmts) =
                            add_column::statements(dialect, target_schema, &tb.name, &nc, quote)
                        {
                            for (ix, sql) in stmts.into_iter().enumerate() {
                                push(2, sql, (ix == 0).then(|| warn.clone()).flatten());
                            }
                        }
                    }
                    DiffStatus::OnlyTarget => {
                        let Some(tg) = target else { continue };
                        let orig = vec![tg.clone()];
                        let edited = vec![EditColumn {
                            origin: Some(tg.name.clone()),
                            name: tg.name.clone(),
                            type_sql: tg.type_name.clone(),
                            nullable: tg.nullable,
                            default_sql: tg.default.clone(),
                            comment: tg.comment.clone(),
                            deleted: true,
                        }];
                        if let Ok(plan) = alter_columns::plan(
                            dialect,
                            mysql_caps,
                            target_schema,
                            &tb.name,
                            &orig,
                            &edited,
                            quote,
                        ) {
                            for (ix, sql) in plan.statements.into_iter().enumerate() {
                                push(5, sql, (ix == 0).then(|| warn.clone()).flatten());
                            }
                        }
                    }
                    DiffStatus::Changed => {
                        let (Some(s), Some(tg)) = (source, target) else {
                            continue;
                        };
                        let desired_comment = if *comment_diff
                            && s.comment
                                .as_deref()
                                .map(str::trim)
                                .is_some_and(|x| !x.is_empty())
                        {
                            s.comment.as_deref()
                        } else {
                            // Keep the target's own comment when syncing another attribute.
                            tg.comment.as_deref()
                        };
                        if dialect == Dialect::Mysql && (*auto_diff || *on_update_diff) {
                            push(
                                2,
                                mysql_modify_col(&qual, src_flavor, s, desired_comment, quote),
                                warn,
                            );
                            continue;
                        }
                        let orig = vec![tg.clone()];
                        let mut edited =
                            alter_columns::from_original(dialect, mysql_caps.flavor, &orig);
                        if let Some(ec) = edited.first_mut() {
                            ec.type_sql = s.type_name.clone();
                            ec.nullable = s.nullable;
                            ec.default_sql = normalized_source_default(dialect, src_flavor, s);
                            ec.comment = desired_comment.map(str::to_string);
                        }
                        if let Ok(plan) = alter_columns::plan(
                            dialect,
                            mysql_caps,
                            target_schema,
                            &tb.name,
                            &orig,
                            &edited,
                            quote,
                        ) {
                            for (ix, sql) in plan.statements.into_iter().enumerate() {
                                push(2, sql, (ix == 0).then(|| warn.clone()).flatten());
                            }
                        }
                    }
                    DiffStatus::Same => {}
                },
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::schema_diff::{SchemaSnapshot, compare_schemas};

    fn q_mysql(s: &str) -> String {
        engine::spec(DbKind::Mysql).quote_identifier(s)
    }
    fn q_pg(s: &str) -> String {
        engine::spec(DbKind::Postgres).quote_identifier(s)
    }
    fn q_mssql(s: &str) -> String {
        engine::spec(DbKind::SqlServer).quote_identifier(s)
    }
    fn q_sqlite(s: &str) -> String {
        engine::spec(DbKind::Sqlite).quote_identifier(s)
    }
    fn q_oracle(s: &str) -> String {
        engine::spec(DbKind::Oracle).quote_identifier(s)
    }

    fn col(name: &str, ty: &str, nullable: bool, default: Option<&str>, pk: bool) -> StructColumn {
        StructColumn {
            name: name.into(),
            type_name: ty.into(),
            nullable,
            default: default.map(str::to_string),
            primary_key: pk,
            auto_increment: false,
            comment: None,
            extra: None,
        }
    }

    fn tbl(name: &str, columns: Vec<StructColumn>) -> TableDef {
        TableDef {
            name: name.into(),
            columns,
            indexes: Vec::new(),
            foreign_keys: Vec::new(),
            checks: Vec::new(),
            detail_loaded: true,
            fks_loaded: true,
            detail_error: None,
            detail_truncated: false,
        }
    }

    #[test]
    fn statement_order_is_drops_fk_idx_create_alter_add_idx_add_fk_drop_col_drop_table() {
        let mut s_orders = tbl(
            "orders",
            vec![
                col("id", "bigint", false, None, true),
                col("coupon_id", "bigint", true, None, false),
                col("amount", "decimal(12,2)", false, None, false),
            ],
        );
        s_orders.indexes = vec![StructIndex {
            name: "idx_coupon".into(),
            columns: vec!["coupon_id".into()],
            unique: false,
            primary: false,
            kind: "BTREE".into(),
        }];
        s_orders.foreign_keys = vec![StructForeignKey {
            name: "fk_orders_coupon".into(),
            schema: "shop".into(),
            table: "orders".into(),
            columns: vec!["coupon_id".into()],
            ref_schema: "shop".into(),
            ref_table: "coupons".into(),
            ref_columns: vec!["id".into()],
            on_delete: "NO ACTION".into(),
            on_update: "NO ACTION".into(),
        }];
        let s_coupons = tbl("coupons", vec![col("id", "bigint", false, None, true)]);
        let src = SchemaSnapshot {
            schema: "shop".into(),
            tables: vec![s_orders, s_coupons],
            ..Default::default()
        };

        let mut t_orders = tbl(
            "orders",
            vec![
                col("id", "bigint", false, None, true),
                col("amount", "decimal(10,2)", false, None, false),
                col("legacy", "varchar(20)", true, None, false),
            ],
        );
        t_orders.indexes = vec![StructIndex {
            name: "idx_legacy".into(),
            columns: vec!["legacy".into()],
            unique: false,
            primary: false,
            kind: "BTREE".into(),
        }];
        t_orders.foreign_keys = vec![StructForeignKey {
            name: "fk_old".into(),
            schema: "shop".into(),
            table: "orders".into(),
            columns: vec!["legacy".into()],
            ref_schema: "shop".into(),
            ref_table: "old_ref".into(),
            ref_columns: vec!["code".into()],
            on_delete: "NO ACTION".into(),
            on_update: "NO ACTION".into(),
        }];
        let t_old = tbl("old_bak", vec![col("id", "bigint", false, None, true)]);
        let tgt = SchemaSnapshot {
            schema: "shop".into(),
            tables: vec![t_orders, t_old],
            ..Default::default()
        };

        let cmp = compare_schemas(&src, &tgt);
        let mut sel: HashSet<String> = cmp
            .tables
            .iter()
            .flat_map(|t| {
                if t.status == DiffStatus::Changed {
                    t.items
                        .iter()
                        .filter(|i| i.is_diff())
                        .map(|i| i.key.clone())
                        .collect::<Vec<_>>()
                } else if t.status != DiffStatus::Same {
                    vec![t.name.clone()]
                } else {
                    vec![]
                }
            })
            .collect();
        let def = default_selection(Some(Dialect::Mysql), &cmp);
        assert!(!def.contains("old_bak"));
        assert!(!def.contains("orders/col/legacy"));
        assert!(!def.contains("orders/idx/idx_legacy"));
        assert!(!def.contains("orders/fk/fk_old"));
        assert!(def.contains("coupons"));
        assert!(def.contains("orders/col/coupon_id"));
        assert!(def.contains("orders/col/amount"));

        let plan = generate(
            DbKind::Mysql,
            DbKind::Mysql,
            MysqlCaps::from_version(Some("8.0.35")),
            &cmp,
            &sel,
            &q_mysql,
        );
        assert!(plan.can_sync);
        let buckets: Vec<u8> = plan.statements.iter().map(|s| s.bucket).collect();
        assert!(
            buckets.windows(2).all(|w| w[0] <= w[1]),
            "buckets not ordered: {buckets:?}"
        );
        assert!(plan.statements[0].sql.contains("DROP FOREIGN KEY `fk_old`"));
        assert!(plan.statements[1].sql.contains("DROP INDEX `idx_legacy`"));
        assert!(
            plan.statements[2]
                .sql
                .starts_with("CREATE TABLE `shop`.`coupons`")
        );
        assert!(
            plan.statements
                .last()
                .unwrap()
                .sql
                .contains("DROP TABLE `shop`.`old_bak`")
        );
        assert!(plan.statements.last().unwrap().warning.is_some());
        sel.clear();
        assert!(
            generate(
                DbKind::Mysql,
                DbKind::Mysql,
                MysqlCaps::default(),
                &cmp,
                &sel,
                &q_mysql
            )
            .statements
            .is_empty()
        );
    }

    #[test]
    fn cross_engine_and_redis_are_blocked() {
        assert!(sync_dialect(DbKind::Mysql, DbKind::Postgres).is_err());
        assert!(sync_dialect(DbKind::Sqlite, DbKind::Mysql).is_err());
        assert!(sync_dialect(DbKind::Redis, DbKind::Redis).is_err());
        assert_eq!(
            sync_dialect(DbKind::Mysql, DbKind::Mysql),
            Ok(Dialect::Mysql)
        );
    }

    #[test]
    fn postgres_oracle_mssql_generate_valid_dialect_sql() {
        let mut s = tbl(
            "orders",
            vec![
                col("id", "integer", false, None, true),
                col("note", "varchar(200)", true, None, false),
            ],
        );
        s.indexes = vec![StructIndex {
            name: "idx_note".into(),
            columns: vec!["note".into()],
            unique: false,
            primary: false,
            kind: "btree".into(),
        }];
        let t = tbl("orders", vec![col("id", "integer", false, None, true)]);
        let cmp = compare_schemas(
            &SchemaSnapshot {
                schema: "public".into(),
                tables: vec![s],
                ..Default::default()
            },
            &SchemaSnapshot {
                schema: "public".into(),
                tables: vec![t],
                ..Default::default()
            },
        );
        let sel = default_selection(Some(Dialect::Postgres), &cmp);

        let pg = generate(
            DbKind::Postgres,
            DbKind::Postgres,
            MysqlCaps::default(),
            &cmp,
            &sel,
            &q_pg,
        );
        assert!(pg.statements.iter().any(|s| {
            s.sql
                .contains(r#"ALTER TABLE "public"."orders" ADD COLUMN "note" varchar(200)"#)
        }));
        assert!(pg.statements.iter().any(|s| {
            s.sql
                .contains(r#"CREATE INDEX "idx_note" ON "public"."orders" ("note")"#)
        }));

        let ora = generate(
            DbKind::Oracle,
            DbKind::Oracle,
            MysqlCaps::default(),
            &cmp,
            &sel,
            &q_oracle,
        );
        assert!(ora.statements.iter().any(|s| {
            s.sql
                .contains(r#"ALTER TABLE "public"."orders" ADD ("note" varchar(200))"#)
        }));
        assert!(ora.statements.iter().any(|s| {
            s.sql
                .contains(r#"CREATE INDEX "public"."idx_note" ON "public"."orders" ("note")"#)
        }));

        let mut ms_s = tbl(
            "orders",
            vec![
                col("id", "integer", false, None, true),
                col("note", "varchar(200)", true, None, false),
            ],
        );
        ms_s.indexes = vec![StructIndex {
            name: "idx_note".into(),
            columns: vec!["note".into()],
            unique: false,
            primary: false,
            kind: "NONCLUSTERED".into(),
        }];
        let ms_cmp = compare_schemas(
            &SchemaSnapshot {
                schema: "public".into(),
                tables: vec![ms_s],
                ..Default::default()
            },
            &SchemaSnapshot {
                schema: "public".into(),
                tables: vec![tbl("orders", vec![col("id", "integer", false, None, true)])],
                ..Default::default()
            },
        );
        let ms = generate(
            DbKind::SqlServer,
            DbKind::SqlServer,
            MysqlCaps::default(),
            &ms_cmp,
            &sel,
            &q_mssql,
        );
        assert!(ms.statements.iter().any(|s| {
            s.sql
                .contains("ALTER TABLE [public].[orders] ADD [note] varchar(200)")
        }));
        assert!(ms.statements.iter().any(|s| {
            s.sql
                .contains("CREATE INDEX [idx_note] ON [public].[orders] ([note])")
        }));
    }

    #[test]
    fn sqlite_marks_unsupported_and_emits_no_sql_for_them() {
        let mut s = tbl(
            "orders",
            vec![
                col("id", "INTEGER", false, None, true),
                col("amount", "REAL", false, Some("0"), false),
            ],
        );
        s.foreign_keys = vec![StructForeignKey {
            name: "orders_fk0".into(),
            schema: "main".into(),
            table: "orders".into(),
            columns: vec!["id".into()],
            ref_schema: "main".into(),
            ref_table: "users".into(),
            ref_columns: vec!["id".into()],
            on_delete: "NO ACTION".into(),
            on_update: "NO ACTION".into(),
        }];
        s.checks = vec![StructCheck {
            name: "check_1".into(),
            expression: "amount >= 0".into(),
        }];
        let t = tbl(
            "orders",
            vec![
                col("id", "INTEGER", false, None, true),
                col("amount", "TEXT", true, None, false),
            ],
        );
        let cmp = compare_schemas(
            &SchemaSnapshot {
                schema: "main".into(),
                tables: vec![s],
                ..Default::default()
            },
            &SchemaSnapshot {
                schema: "main".into(),
                tables: vec![t],
                ..Default::default()
            },
        );
        let tb = cmp.table("orders").unwrap();
        for it in tb.items.iter().filter(|i| i.is_diff()) {
            assert!(
                unsupported_reason(Dialect::Sqlite, tb, it).is_some(),
                "expected unsupported for {:?}",
                it.key
            );
            assert!(!item_selectable(Some(Dialect::Sqlite), tb, it));
        }
        let all_keys: HashSet<String> = tb.items.iter().map(|i| i.key.clone()).collect();
        let plan = generate(
            DbKind::Sqlite,
            DbKind::Sqlite,
            MysqlCaps::default(),
            &cmp,
            &all_keys,
            &q_sqlite,
        );
        assert!(plan.statements.is_empty());
    }

    #[test]
    fn sqlite_roundtrip_on_real_temp_databases() {
        use db_core::Driver as _;
        use db_core::structure::TableStructure;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("locus-sc-test-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src_path = dir.join("src.db");
        let tgt_path = dir.join("tgt.db");
        db_sqlite::create_database(&src_path).unwrap();
        db_sqlite::create_database(&tgt_path).unwrap();

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        let setup_sql = |path: &std::path::Path, sql: &str| {
            let path = path.to_path_buf();
            rt.block_on(async {
                let drv = db_sqlite::SqliteDriver::connect(path, false).await.unwrap();
                for stmt in sql.split(';').map(str::trim).filter(|s| !s.is_empty()) {
                    let mut h = drv.query(stmt.to_string(), db_core::QueryOptions::default());
                    while let Some(ev) = h.next().await {
                        if let db_core::QueryEvent::Finished(db_core::Outcome::Failed(error)) = ev {
                            panic!("SQL failed: {stmt}\n{}", error.message);
                        }
                    }
                }
            });
        };

        setup_sql(
            &src_path,
            "CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT NOT NULL);
             CREATE TABLE coupons (id INTEGER PRIMARY KEY, code TEXT NOT NULL, UNIQUE (code));
             CREATE TABLE orders (
                 id INTEGER PRIMARY KEY,
                 user_id INTEGER NOT NULL,
                 note TEXT DEFAULT '',
                 FOREIGN KEY (user_id) REFERENCES users (id)
             );
             CREATE INDEX idx_orders_user ON orders (user_id);
             CREATE INDEX idx_users_email ON users (email);",
        );
        setup_sql(
            &tgt_path,
            "CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT NOT NULL);
             CREATE TABLE orders (
                 id INTEGER PRIMARY KEY,
                 user_id INTEGER NOT NULL
             );
             CREATE TABLE old_tmp (id INTEGER PRIMARY KEY);",
        );

        let read_snap = |path: &std::path::Path| -> SchemaSnapshot {
            let path = path.to_path_buf();
            rt.block_on(async {
                let drv = db_sqlite::SqliteDriver::connect(path, false).await.unwrap();
                let cat = drv.catalog().unwrap();
                let sc = db_core::read_schema_columns(cat, "main").await.unwrap();
                let mut tables = Vec::new();
                for (name, _) in sc.tables {
                    let st: TableStructure = cat.structure("main", &name, 1000).await.unwrap();
                    tables.push(TableDef {
                        name,
                        columns: st.columns,
                        indexes: st.indexes,
                        foreign_keys: st.foreign_keys,
                        checks: st.checks,
                        detail_loaded: true,
                        fks_loaded: true,
                        detail_error: None,
                        detail_truncated: false,
                    });
                }
                SchemaSnapshot {
                    schema: "main".into(),
                    dialect: Some(Dialect::Sqlite),
                    tables,
                    ..Default::default()
                }
            })
        };

        let s_snap = read_snap(&src_path);
        let t_snap = read_snap(&tgt_path);
        let cmp = compare_schemas(&s_snap, &t_snap);
        let sel = default_selection(Some(Dialect::Sqlite), &cmp);
        assert!(sel.contains("coupons"));
        assert!(sel.contains("orders/col/note"));
        assert!(sel.contains("orders/idx/idx_orders_user"));
        assert!(sel.contains("users/idx/idx_users_email"));
        assert!(!sel.contains("old_tmp"));

        let plan = generate(
            DbKind::Sqlite,
            DbKind::Sqlite,
            MysqlCaps::default(),
            &cmp,
            &sel,
            &q_sqlite,
        );
        assert!(plan.can_sync && !plan.statements.is_empty());
        let script = plan
            .statements
            .iter()
            .map(|s| format!("{};", s.sql))
            .collect::<Vec<_>>()
            .join("\n");
        setup_sql(&tgt_path, &script);

        let t_after = read_snap(&tgt_path);
        let cmp_after = compare_schemas(&s_snap, &t_after);
        let sel_after = default_selection(Some(Dialect::Sqlite), &cmp_after);
        assert!(
            sel_after.is_empty(),
            "expected all ticked diffs resolved, left: {sel_after:?}\nscript:\n{script}"
        );
        assert!(cmp_after.table("old_tmp").is_some());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bug_3_mysql_string_defaults_are_quoted_and_on_update_preserved() {
        let s = tbl(
            "orders",
            vec![
                StructColumn {
                    extra: None,
                    ..col("status", "varchar(20)", false, Some("pending"), false)
                },
                StructColumn {
                    extra: Some("on update CURRENT_TIMESTAMP".into()),
                    ..col(
                        "updated_at",
                        "datetime",
                        false,
                        Some("CURRENT_TIMESTAMP"),
                        false,
                    )
                },
            ],
        );
        let src = SchemaSnapshot {
            schema: "shop".into(),
            dialect: Some(Dialect::Mysql),
            tables: vec![s],
            ..Default::default()
        };
        let tgt = SchemaSnapshot {
            schema: "shop".into(),
            dialect: Some(Dialect::Mysql),
            tables: vec![],
            ..Default::default()
        };
        let cmp = compare_schemas(&src, &tgt);
        let sel = default_selection(Some(Dialect::Mysql), &cmp);
        let plan = generate(
            DbKind::Mysql,
            DbKind::Mysql,
            MysqlCaps::from_version(Some("8.0.35")),
            &cmp,
            &sel,
            &q_mysql,
        );
        let sql = &plan.statements[0].sql;
        assert!(
            sql.contains("DEFAULT 'pending'"),
            "unquoted string default: {sql}"
        );
        assert!(
            sql.contains("ON UPDATE CURRENT_TIMESTAMP"),
            "lost ON UPDATE: {sql}"
        );
    }

    #[test]
    fn bug_4_references_are_schema_qualified_outside_sqlite() {
        let mut s = tbl(
            "orders",
            vec![
                col("id", "integer", false, None, true),
                col("coupon_id", "integer", true, None, false),
            ],
        );
        s.foreign_keys = vec![StructForeignKey {
            name: "fk_orders_coupon".into(),
            schema: "src".into(),
            table: "orders".into(),
            columns: vec!["coupon_id".into()],
            ref_schema: "src".into(),
            ref_table: "coupons".into(),
            ref_columns: vec!["id".into()],
            on_delete: "NO ACTION".into(),
            on_update: "NO ACTION".into(),
        }];
        let t = tbl("orders", vec![col("id", "integer", false, None, true)]);
        let cmp = compare_schemas(
            &SchemaSnapshot {
                schema: "src".into(),
                tables: vec![s],
                ..Default::default()
            },
            &SchemaSnapshot {
                schema: "public".into(),
                tables: vec![t],
                ..Default::default()
            },
        );
        let mut sel = HashSet::new();
        sel.insert("orders/fk/fk_orders_coupon".into());
        let pg = generate(
            DbKind::Postgres,
            DbKind::Postgres,
            MysqlCaps::default(),
            &cmp,
            &sel,
            &q_pg,
        );
        assert!(
            pg.statements
                .iter()
                .any(|st| st.sql.contains(r#"REFERENCES "public"."coupons""#)),
            "{:?}",
            pg.statements
        );
        let ms = generate(
            DbKind::SqlServer,
            DbKind::SqlServer,
            MysqlCaps::default(),
            &cmp,
            &sel,
            &q_mssql,
        );
        assert!(
            ms.statements
                .iter()
                .any(|st| st.sql.contains("REFERENCES [public].[coupons]")),
            "{:?}",
            ms.statements
        );
        let ora = generate(
            DbKind::Oracle,
            DbKind::Oracle,
            MysqlCaps::default(),
            &cmp,
            &sel,
            &q_oracle,
        );
        assert!(
            ora.statements
                .iter()
                .any(|st| st.sql.contains(r#"REFERENCES "public"."coupons""#)),
            "{:?}",
            ora.statements
        );
    }

    #[test]
    fn bug_5_pg_serial_create_uses_identity_not_source_nextval() {
        let mut id = col(
            "id",
            "integer",
            false,
            Some("nextval('src_t_id_seq'::regclass)"),
            true,
        );
        id.auto_increment = true;
        let cmp = compare_schemas(
            &SchemaSnapshot {
                schema: "src".into(),
                tables: vec![tbl("t", vec![id])],
                ..Default::default()
            },
            &SchemaSnapshot {
                schema: "tgt".into(),
                tables: vec![],
                ..Default::default()
            },
        );
        let sel = default_selection(Some(Dialect::Postgres), &cmp);
        let pg = generate(
            DbKind::Postgres,
            DbKind::Postgres,
            MysqlCaps::default(),
            &cmp,
            &sel,
            &q_pg,
        );
        let sql = &pg.statements[0].sql;
        assert!(!sql.contains("nextval("), "leaked source sequence: {sql}");
        assert!(sql.contains("GENERATED BY DEFAULT AS IDENTITY"), "{sql}");
    }

    #[test]
    fn bug_6_pg_and_mssql_unique_index_drop_is_marked_unsupported() {
        let mut t = tbl(
            "u",
            vec![
                col("id", "integer", false, None, true),
                col("email", "text", false, None, false),
            ],
        );
        t.indexes = vec![StructIndex {
            name: "u_email_key".into(),
            columns: vec!["email".into()],
            unique: true,
            primary: false,
            kind: "btree".into(),
        }];
        let s = tbl(
            "u",
            vec![
                col("id", "integer", false, None, true),
                col("email", "text", false, None, false),
            ],
        );
        let cmp = compare_schemas(
            &SchemaSnapshot {
                schema: "public".into(),
                tables: vec![s],
                ..Default::default()
            },
            &SchemaSnapshot {
                schema: "public".into(),
                tables: vec![t],
                ..Default::default()
            },
        );
        let tb = cmp.table("u").unwrap();
        let it = tb
            .items
            .iter()
            .find(|i| i.section == crate::connection::schema_diff::ItemSection::Index)
            .unwrap();
        assert!(unsupported_reason(Dialect::Postgres, tb, it).is_some());
        assert!(unsupported_reason(Dialect::SqlServer, tb, it).is_some());
    }

    #[test]
    fn bug_7_expr_and_partial_indexes_are_unsupported() {
        let mut s = tbl(
            "t",
            vec![
                col("id", "integer", false, None, true),
                col("a", "text", true, None, false),
            ],
        );
        s.indexes = vec![
            StructIndex {
                name: "ix_expr".into(),
                columns: vec!["<expr>".into()],
                unique: false,
                primary: false,
                kind: "BTREE".into(),
            },
            StructIndex {
                name: "ix_partial".into(),
                columns: vec!["a".into()],
                unique: false,
                primary: false,
                kind: "BTREE (partial)".into(),
            },
        ];
        let t = tbl(
            "t",
            vec![
                col("id", "integer", false, None, true),
                col("a", "text", true, None, false),
            ],
        );
        let cmp = compare_schemas(
            &SchemaSnapshot {
                schema: "main".into(),
                tables: vec![s],
                ..Default::default()
            },
            &SchemaSnapshot {
                schema: "main".into(),
                tables: vec![t],
                ..Default::default()
            },
        );
        let tb = cmp.table("t").unwrap();
        for it in tb
            .items
            .iter()
            .filter(|i| i.section == crate::connection::schema_diff::ItemSection::Index)
        {
            assert!(
                unsupported_reason(Dialect::Sqlite, tb, it).is_some(),
                "expected unsupported for {}",
                it.name
            );
        }
    }

    #[test]
    fn bug_8_mariadb_uses_drop_constraint_for_check() {
        let mut t = tbl("t", vec![col("qty", "int", false, None, false)]);
        t.checks = vec![StructCheck {
            name: "ck_qty".into(),
            expression: "qty > 0".into(),
        }];
        let s = tbl("t", vec![col("qty", "int", false, None, false)]);
        let cmp = compare_schemas(
            &SchemaSnapshot {
                schema: "shop".into(),
                tables: vec![s],
                ..Default::default()
            },
            &SchemaSnapshot {
                schema: "shop".into(),
                tables: vec![t],
                ..Default::default()
            },
        );
        let mut sel = HashSet::new();
        sel.insert("t/chk/ck_qty".into());
        let maria = generate(
            DbKind::Mysql,
            DbKind::Mysql,
            MysqlCaps::from_version(Some("11.8.5-MariaDB")),
            &cmp,
            &sel,
            &q_mysql,
        );
        assert!(
            maria.statements[0].sql.contains("DROP CONSTRAINT `ck_qty`"),
            "{}",
            maria.statements[0].sql
        );
    }

    #[test]
    fn bug_9_sqlite_add_and_drop_restrictions() {
        let s = tbl(
            "t",
            vec![
                col("id", "INTEGER", false, None, true),
                col("req", "TEXT", false, None, false),
                col("ts", "TEXT", true, Some("CURRENT_TIMESTAMP"), false),
            ],
        );
        let mut t = tbl(
            "t",
            vec![
                col("id", "INTEGER", false, None, true),
                col("indexed_col", "TEXT", true, None, false),
            ],
        );
        t.indexes = vec![StructIndex {
            name: "ix_indexed".into(),
            columns: vec!["indexed_col".into()],
            unique: false,
            primary: false,
            kind: "BTREE".into(),
        }];
        let cmp = compare_schemas(
            &SchemaSnapshot {
                schema: "main".into(),
                tables: vec![s],
                ..Default::default()
            },
            &SchemaSnapshot {
                schema: "main".into(),
                tables: vec![t],
                ..Default::default()
            },
        );
        let tb = cmp.table("t").unwrap();
        for col_name in ["req", "ts", "indexed_col"] {
            let it = tb.items.iter().find(|i| i.name == col_name).unwrap();
            assert!(
                unsupported_reason(Dialect::Sqlite, tb, it).is_some(),
                "expected SQLite unsupported for {col_name}"
            );
        }
    }

    #[test]
    fn bug_10_every_selectable_item_produces_sql_on_all_dialects() {
        let mut s_id = col("id", "int", false, None, true);
        s_id.comment = Some("id cmt".into());
        let mut s_chg = col("chg", "varchar(120)", true, Some("'hi'"), false);
        s_chg.comment = Some("chg cmt".into());
        let mut s = tbl(
            "t",
            vec![
                s_id,
                s_chg,
                col("a", "int", false, None, false),
                col("added", "varchar(40)", true, None, false),
            ],
        );
        s.indexes = vec![StructIndex {
            name: "ix_new".into(),
            columns: vec!["added".into()],
            unique: false,
            primary: false,
            kind: String::new(),
        }];
        s.foreign_keys = vec![StructForeignKey {
            name: "fk_new".into(),
            schema: "s".into(),
            table: "t".into(),
            columns: vec!["a".into()],
            ref_schema: "s".into(),
            ref_table: "p".into(),
            ref_columns: vec!["id".into()],
            on_delete: "NO ACTION".into(),
            on_update: "NO ACTION".into(),
        }];
        s.checks = vec![StructCheck {
            name: "ck_new".into(),
            expression: "a > 0".into(),
        }];
        let mut t = tbl(
            "t",
            vec![
                col("id", "int", false, None, false),
                col("chg", "varchar(40)", true, None, false),
                col("a", "int", false, None, true),
                col("removed", "varchar(20)", true, None, false),
            ],
        );
        t.indexes = vec![StructIndex {
            name: "ix_old".into(),
            columns: vec!["removed".into()],
            unique: false,
            primary: false,
            kind: String::new(),
        }];
        t.checks = vec![StructCheck {
            name: "ck_old".into(),
            expression: "a >= 0".into(),
        }];
        let cmp = compare_schemas(
            &SchemaSnapshot {
                schema: "s".into(),
                tables: vec![s],
                ..Default::default()
            },
            &SchemaSnapshot {
                schema: "s".into(),
                tables: vec![t],
                ..Default::default()
            },
        );
        let tb = cmp.table("t").unwrap();
        for (kind, d, caps, q) in [
            (
                DbKind::Mysql,
                Dialect::Mysql,
                MysqlCaps::from_version(Some("8.4.0")),
                &q_mysql as &dyn Fn(&str) -> String,
            ),
            (
                DbKind::Mysql,
                Dialect::Mysql,
                MysqlCaps::from_version(Some("11.8.0-MariaDB")),
                &q_mysql as &dyn Fn(&str) -> String,
            ),
            (
                DbKind::Postgres,
                Dialect::Postgres,
                MysqlCaps::default(),
                &q_pg as &dyn Fn(&str) -> String,
            ),
            (
                DbKind::Oracle,
                Dialect::Oracle,
                MysqlCaps::default(),
                &q_oracle as &dyn Fn(&str) -> String,
            ),
            (
                DbKind::SqlServer,
                Dialect::SqlServer,
                MysqlCaps::default(),
                &q_mssql as &dyn Fn(&str) -> String,
            ),
            (
                DbKind::Sqlite,
                Dialect::Sqlite,
                MysqlCaps::default(),
                &q_sqlite as &dyn Fn(&str) -> String,
            ),
        ] {
            for it in tb.items.iter().filter(|i| item_selectable(Some(d), tb, i)) {
                let mut sel = HashSet::new();
                sel.insert(it.key.clone());
                let plan = generate(kind, kind, caps, &cmp, &sel, q);
                assert!(
                    !plan.statements.is_empty(),
                    "{d:?} ({:?}): selectable item {} emitted zero SQL",
                    caps.flavor,
                    it.key
                );
            }
        }
    }

    #[test]
    fn bug_11_incomplete_detail_table_is_not_selectable() {
        let mut s = tbl("missing_t", vec![col("id", "int", false, None, true)]);
        s.detail_loaded = false;
        let cmp = compare_schemas(
            &SchemaSnapshot {
                schema: "s".into(),
                tables: vec![s],
                ..Default::default()
            },
            &SchemaSnapshot {
                schema: "s".into(),
                tables: vec![],
                ..Default::default()
            },
        );
        let tb = cmp.table("missing_t").unwrap();
        assert!(!table_selectable(Some(Dialect::Mysql), tb));
    }

    #[test]
    fn bug_13_dropping_mutually_referencing_tables_drops_fks_first() {
        let fk = |table: &str, col_name: &str, ref_table: &str| StructForeignKey {
            name: format!("fk_{table}"),
            schema: "shop".into(),
            table: table.into(),
            columns: vec![col_name.into()],
            ref_schema: "shop".into(),
            ref_table: ref_table.into(),
            ref_columns: vec!["id".into()],
            on_delete: "NO ACTION".into(),
            on_update: "NO ACTION".into(),
        };
        let mut ta = tbl(
            "a",
            vec![
                col("id", "int", false, None, true),
                col("b_id", "int", true, None, false),
            ],
        );
        ta.foreign_keys = vec![fk("a", "b_id", "b")];
        let mut tb = tbl(
            "b",
            vec![
                col("id", "int", false, None, true),
                col("a_id", "int", true, None, false),
            ],
        );
        tb.foreign_keys = vec![fk("b", "a_id", "a")];
        let cmp = compare_schemas(
            &SchemaSnapshot {
                schema: "shop".into(),
                tables: vec![],
                ..Default::default()
            },
            &SchemaSnapshot {
                schema: "shop".into(),
                tables: vec![ta, tb],
                ..Default::default()
            },
        );
        let mut sel = HashSet::new();
        sel.insert("a".into());
        sel.insert("b".into());
        let plan = generate(
            DbKind::Mysql,
            DbKind::Mysql,
            MysqlCaps::default(),
            &cmp,
            &sel,
            &q_mysql,
        );
        let fk_pos = plan
            .statements
            .iter()
            .position(|s| s.sql.contains("DROP FOREIGN KEY"))
            .expect("expected DROP FOREIGN KEY before DROP TABLE");
        let drop_pos = plan
            .statements
            .iter()
            .position(|s| s.sql.contains("DROP TABLE"))
            .unwrap();
        assert!(fk_pos < drop_pos);
    }

    #[test]
    fn bug_14_create_carries_comment_and_modify_preserves_target_comment() {
        let mut s_new = col("c", "varchar(50)", true, None, false);
        s_new.comment = Some("src comment".into());
        let s_tbl = tbl(
            "t",
            vec![col("note", "varchar(200)", true, None, false), s_new],
        );
        let mut t_note = col("note", "varchar(100)", true, None, false);
        t_note.comment = Some("keep target comment".into());
        let t_tbl = tbl("t", vec![t_note]);
        let cmp = compare_schemas(
            &SchemaSnapshot {
                schema: "shop".into(),
                tables: vec![s_tbl],
                ..Default::default()
            },
            &SchemaSnapshot {
                schema: "shop".into(),
                tables: vec![t_tbl],
                ..Default::default()
            },
        );
        let mut sel = HashSet::new();
        sel.insert("t/col/c".into());
        sel.insert("t/col/note".into());
        let plan = generate(
            DbKind::Mysql,
            DbKind::Mysql,
            MysqlCaps::default(),
            &cmp,
            &sel,
            &q_mysql,
        );
        let joined = plan
            .statements
            .iter()
            .map(|s| s.sql.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains("COMMENT 'src comment'"), "{joined}");
        assert!(joined.contains("COMMENT 'keep target comment'"), "{joined}");
    }

    #[test]
    fn r2_item3_to_script_sanitizes_newlines_and_splits_mssql_defaults() {
        let s = tbl(
            "items",
            vec![
                col("id", "int", false, None, true),
                col("a", "int", false, Some("1"), false),
                col("b", "int", false, Some("2"), false),
            ],
        );
        let t = tbl(
            "items",
            vec![
                col("id", "int", false, None, true),
                col("a", "int", false, Some("0"), false),
                col("b", "int", false, Some("0"), false),
            ],
        );
        let cmp = compare_schemas(
            &SchemaSnapshot {
                schema: "dbo".into(),
                tables: vec![s],
                ..Default::default()
            },
            &SchemaSnapshot {
                schema: "dbo".into(),
                tables: vec![t],
                ..Default::default()
            },
        );
        let mut sel = HashSet::new();
        sel.insert("items/col/a".into());
        sel.insert("items/col/b".into());
        let plan = generate(
            DbKind::SqlServer,
            DbKind::SqlServer,
            MysqlCaps::default(),
            &cmp,
            &sel,
            &q_mssql,
        );
        let script = plan.to_script("dev\nDROP TABLE bad; --", "prod\r\nSELECT 1;");
        let stmts: Vec<&str> = db_core::sql::split_statements(&script)
            .into_iter()
            .map(|r| &script[r])
            .collect();
        assert!(
            !stmts.iter().any(|st| st
                .lines()
                .any(|l| !l.trim_start().starts_with("--") && l.contains("DROP TABLE bad"))),
            "newline in label broke out of header comment:\n{script}"
        );
        assert!(
            stmts.len() >= 2,
            "two SQL Server default changes must split into separate batches, got {}:\n{script}",
            stmts.len()
        );
    }

    #[test]
    fn r2_item1_unknown_mysql_version_blocks_sync_sql() {
        let s = tbl("t", vec![col("id", "int", false, None, true)]);
        let cmp = compare_schemas(
            &SchemaSnapshot {
                schema: "s".into(),
                tables: vec![s],
                dialect: Some(Dialect::Mysql),
                version_known: false,
                ..Default::default()
            },
            &SchemaSnapshot {
                schema: "t".into(),
                tables: vec![],
                dialect: Some(Dialect::Mysql),
                version_known: true,
                ..Default::default()
            },
        );
        let sel = default_selection(Some(Dialect::Mysql), &cmp);
        let plan = generate(
            DbKind::Mysql,
            DbKind::Mysql,
            MysqlCaps::default(),
            &cmp,
            &sel,
            &q_mysql,
        );
        assert!(!plan.can_sync);
        assert!(plan.blocked_reason.is_some());
        assert!(plan.statements.is_empty());
    }

    #[test]
    fn r2_item2_special_index_markers_compare_diff_and_block_create() {
        let cases = [
            (Dialect::Postgres, "btree (partial: (deleted_at IS NULL))"),
            (Dialect::Postgres, "btree (include: note)"),
            (Dialect::Postgres, "btree (desc: 1)"),
            (Dialect::Postgres, "btree (expr)"),
            (Dialect::Mysql, "BTREE (prefix:1=10)"),
            (Dialect::Mysql, "BTREE (desc:1)"),
            (Dialect::SqlServer, "NONCLUSTERED (partial: ([active]=(1)))"),
            (Dialect::SqlServer, "NONCLUSTERED (include: note)"),
            (Dialect::SqlServer, "NONCLUSTERED (desc: 1)"),
            (Dialect::Oracle, "NORMAL (desc)"),
            (Dialect::Oracle, "FUNCTION-BASED NORMAL"),
        ];
        for (d, kind) in cases {
            let mut s = tbl(
                "t",
                vec![
                    col("id", "int", false, None, true),
                    col("a", "varchar(50)", true, None, false),
                ],
            );
            s.indexes = vec![StructIndex {
                name: "ix_a".into(),
                columns: vec!["a".into()],
                unique: true,
                primary: false,
                kind: kind.into(),
            }];
            let mut t = tbl(
                "t",
                vec![
                    col("id", "int", false, None, true),
                    col("a", "varchar(50)", true, None, false),
                ],
            );
            t.indexes = vec![StructIndex {
                name: "ix_a".into(),
                columns: vec!["a".into()],
                unique: true,
                primary: false,
                kind: if d == Dialect::SqlServer {
                    "NONCLUSTERED".into()
                } else {
                    "btree".into()
                },
            }];
            let cmp = compare_schemas(
                &SchemaSnapshot {
                    schema: "s".into(),
                    tables: vec![s],
                    ..Default::default()
                },
                &SchemaSnapshot {
                    schema: "s".into(),
                    tables: vec![t],
                    ..Default::default()
                },
            );
            let tb = cmp.table("t").expect("diff detected");
            assert_eq!(tb.status, DiffStatus::Changed, "{d:?} / {kind}");
            let it = tb
                .items
                .iter()
                .find(|i| i.section == crate::connection::schema_diff::ItemSection::Index)
                .expect("index item");
            assert!(
                unsupported_reason(d, tb, it).is_some(),
                "expected unsupported for {d:?} / {kind}"
            );
        }

        // PG/MSSQL unique constraint drops use DROP CONSTRAINT instead of being blocked.
        let mut t = tbl(
            "u",
            vec![
                col("id", "int", false, None, true),
                col("email", "text", false, None, false),
            ],
        );
        t.indexes = vec![StructIndex {
            name: "u_email_key".into(),
            columns: vec!["email".into()],
            unique: true,
            primary: false,
            kind: "btree (constraint)".into(),
        }];
        let s = tbl(
            "u",
            vec![
                col("id", "int", false, None, true),
                col("email", "text", false, None, false),
            ],
        );
        let cmp = compare_schemas(
            &SchemaSnapshot {
                schema: "public".into(),
                tables: vec![s],
                ..Default::default()
            },
            &SchemaSnapshot {
                schema: "public".into(),
                tables: vec![t],
                ..Default::default()
            },
        );
        let mut sel = HashSet::new();
        sel.insert("u/idx/u_email_key".into());
        let pg = generate(
            DbKind::Postgres,
            DbKind::Postgres,
            MysqlCaps::default(),
            &cmp,
            &sel,
            &q_pg,
        );
        assert!(
            pg.statements
                .iter()
                .any(|st| st.sql.contains(r#"DROP CONSTRAINT "u_email_key""#)),
            "expected DROP CONSTRAINT on PG, got: {:?}",
            pg.statements
        );
    }
}
