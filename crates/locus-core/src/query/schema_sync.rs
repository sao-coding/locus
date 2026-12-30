//! Pure sync SQL generation for "Compare structure".
//!
//! Changes `target` to match `source` for the ticked tables/items. Reuses
//! [`crate::query::add_column`] and [`crate::query::alter_columns`] where they
//! apply and quotes identifiers with the caller's `quote` closure (the target
//! driver's `quote_identifier`).
//!
//! MySQL and MariaDB share `DbKind::Mysql` and `Dialect::Mysql` in
//! `connection::engine`, so comparing MySQL against MariaDB is allowed and uses
//! the target's `MysqlCaps` (flavour and `RENAME COLUMN` capability). Comparing
//! any other two engines shows differences with no SQL.
//!
//! Statement ordering:
//! 0. Drop foreign keys (first), then drop checks and indexes
//! 1. Create missing tables (SQLite puts FKs and CHECK constraints inline)
//! 2. Add / modify columns
//! 3. Add / recreate indexes (and primary key additions)
//! 4. Add / recreate foreign keys and check constraints
//! 5. Drop columns
//! 6. Drop tables

use crate::connection::engine;
use crate::connection::schema_diff::{
    DiffItem, DiffStatus, ItemData, RiskKind, SchemaCompare, TableCompare, TableDef,
};
use crate::connection::store::DbKind;
use crate::query::add_column::{self, NewColumn, Position};
use crate::query::alter_columns::{self, EditColumn, MysqlCaps, MysqlFlavor};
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
    /// Set when `can_sync` is false (cross-engine or non-SQL engine).
    pub blocked_reason: Option<String>,
    pub statements: Vec<SyncStatement>,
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
        let mut out = String::new();
        out.push_str(&format!(
            "-- {}\n",
            t!(
                "schema_compare.sql_header",
                target = target_label,
                source = source_label
            )
        ));
        out.push_str(&format!("-- {}\n\n", t!("schema_compare.sql_not_run")));
        for st in &self.statements {
            if let Some(w) = &st.warning {
                out.push_str(&format!("-- {}\n", t!("schema_compare.sql_warn", msg = w)));
            }
            out.push_str(&st.sql);
            if !st.sql.trim_end().ends_with(';') {
                out.push(';');
            }
            out.push('\n');
        }
        out
    }
}

/// Whether sync SQL can be generated between `source` and `target`.
///
/// MySQL and MariaDB share `DbKind::Mysql` / `Dialect::Mysql`, so they are
/// treated as the same dialect (using the target server's `MysqlCaps`).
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

/// Human-readable reason when the target dialect cannot sync `item` directly.
/// Items returning `Some` get no checkbox and never emit SQL.
pub fn unsupported_reason(
    target_dialect: Dialect,
    table: &TableCompare,
    item: &DiffItem,
) -> Option<String> {
    if item.uncertain || !item.is_diff() {
        return None;
    }
    if table.status != DiffStatus::Changed {
        return None;
    }
    match target_dialect {
        Dialect::Sqlite => match &item.data {
            ItemData::Column {
                type_diff,
                null_diff,
                pk_diff,
                default_diff,
                auto_diff,
                source,
                ..
            } => match item.status {
                DiffStatus::Changed
                    if *type_diff || *null_diff || *pk_diff || *default_diff || *auto_diff =>
                {
                    Some(t!("schema_compare.unsup_sqlite_alter").into_owned())
                }
                DiffStatus::OnlySource => {
                    let s = source.as_ref()?;
                    if s.primary_key || s.auto_increment {
                        Some(t!("schema_compare.unsup_sqlite_add_pk").into_owned())
                    } else {
                        None
                    }
                }
                _ => None,
            },
            ItemData::Index { source, target, .. } => {
                let s_auto = source
                    .as_ref()
                    .is_some_and(|i| i.primary || is_sqlite_autoindex(&i.name));
                let t_auto = target
                    .as_ref()
                    .is_some_and(|i| i.primary || is_sqlite_autoindex(&i.name));
                (s_auto || t_auto).then(|| t!("schema_compare.unsup_sqlite_autoindex").into_owned())
            }
            ItemData::ForeignKey { .. } => Some(t!("schema_compare.unsup_sqlite_fk").into_owned()),
            ItemData::Check { .. } => Some(t!("schema_compare.unsup_sqlite_check").into_owned()),
        },
        _ => None,
    }
}

/// Whether `item` can be ticked in the UI (supported, different, and verified).
pub fn item_selectable(
    target_dialect: Option<Dialect>,
    table: &TableCompare,
    item: &DiffItem,
) -> bool {
    if !item.is_diff() || item.uncertain || table.status != DiffStatus::Changed {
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
        DiffStatus::OnlySource | DiffStatus::OnlyTarget => true,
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
    f: &StructForeignKey,
    target_schema: &str,
    quote: &dyn Fn(&str) -> String,
    include_constraint_name: bool,
) -> String {
    let ref_qual = if !target_schema.is_empty()
        && !f.ref_schema.is_empty()
        && ((f.schema.eq_ignore_ascii_case(target_schema)
            && !f.ref_schema.eq_ignore_ascii_case(target_schema))
            || !f.ref_schema.eq_ignore_ascii_case(&f.schema))
    {
        qualify(&f.ref_schema, &f.ref_table, quote)
    } else {
        // Same-schema reference: keep unqualified so target schema applies.
        quote(&f.ref_table)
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

fn create_table_col_def(
    d: Dialect,
    c: &StructColumn,
    single_pk: bool,
    quote: &dyn Fn(&str) -> String,
) -> String {
    let qname = quote(&c.name);
    let ty = c.type_name.trim();
    if d == Dialect::Sqlite && single_pk && c.primary_key && ty.eq_ignore_ascii_case("integer") {
        let mut s = format!("{qname} {ty} PRIMARY KEY");
        if let Some(def) = c
            .default
            .as_deref()
            .map(str::trim)
            .filter(|x| !x.is_empty())
        {
            s.push_str(&format!(" DEFAULT {def}"));
        }
        return s;
    }
    let mut parts = vec![format!("{qname} {ty}")];
    if let Some(def) = c
        .default
        .as_deref()
        .map(str::trim)
        .filter(|x| !x.is_empty())
    {
        parts.push(format!("DEFAULT {def}"));
    }
    match d {
        Dialect::Mysql => {
            parts.push(if c.nullable { "NULL" } else { "NOT NULL" }.to_string());
            if c.auto_increment {
                parts.push("AUTO_INCREMENT".to_string());
            }
        }
        Dialect::Postgres => {
            if !c.nullable {
                parts.push("NOT NULL".to_string());
            }
            if c.auto_increment && !def_is_nextval(c.default.as_deref()) {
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

fn def_is_nextval(def: Option<&str>) -> bool {
    def.is_some_and(|d| d.to_ascii_lowercase().contains("nextval("))
}

fn create_table_sql(
    d: Dialect,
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
        .map(|c| format!("  {}", create_table_col_def(d, c, single_int_pk, quote)))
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
            lines.push(format!("  {}", fk_clause(fk, target_schema, quote, false)));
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
    let uniq = if idx.unique { "UNIQUE " } else { "" };
    match d {
        Dialect::Mysql => {
            format!(
                "ALTER TABLE {qual} ADD {uniq}INDEX {} ({cols})",
                quote(&idx.name)
            )
        }
        Dialect::Postgres => {
            format!("CREATE {uniq}INDEX {} ON {qual} ({cols})", quote(&idx.name))
        }
        Dialect::Oracle => {
            format!(
                "CREATE {uniq}INDEX {} ON {qual} ({cols})",
                qualify(target_schema, &idx.name, quote)
            )
        }
        Dialect::Sqlite => {
            // SQLite qualifies the index name only; `ON schema.table` is a syntax error.
            format!(
                "CREATE {uniq}INDEX {} ON {} ({cols})",
                qualify(target_schema, &idx.name, quote),
                quote(table)
            )
        }
        Dialect::SqlServer => {
            format!("CREATE {uniq}INDEX {} ON {qual} ({cols})", quote(&idx.name))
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
    target_schema: &str,
    table: &str,
    fk: &StructForeignKey,
    quote: &dyn Fn(&str) -> String,
) -> String {
    let qual = qualify(target_schema, table, quote);
    format!(
        "ALTER TABLE {qual} ADD {}",
        fk_clause(fk, target_schema, quote, true)
    )
}

fn drop_check_sql(
    d: Dialect,
    target_schema: &str,
    table: &str,
    ch: &StructCheck,
    quote: &dyn Fn(&str) -> String,
) -> String {
    let qual = qualify(target_schema, table, quote);
    match d {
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

fn mysql_modify_auto(qual: &str, s: &StructColumn, quote: &dyn Fn(&str) -> String) -> String {
    let mut def = format!("{} {}", quote(&s.name), s.type_name.trim());
    if let Some(d) = s
        .default
        .as_deref()
        .map(str::trim)
        .filter(|x| !x.is_empty())
    {
        def.push_str(&format!(" DEFAULT {d}"));
    }
    def.push_str(if s.nullable { " NULL" } else { " NOT NULL" });
    if s.auto_increment {
        def.push_str(" AUTO_INCREMENT");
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
                statements: Vec::new(),
            };
        }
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
            t.status == DiffStatus::OnlySource && !t.uncertain && selected.contains(&t.name)
        })
        .collect();
    for tb in order_creates(to_create) {
        let Some(src) = &tb.source else { continue };
        push(
            1,
            create_table_sql(dialect, target_schema, src, quote),
            None,
        );
        // Non-SQLite engines emit FKs in bucket 4; non-auto indexes go in bucket 3.
        for idx in &src.indexes {
            if idx.primary {
                continue;
            }
            if dialect == Dialect::Sqlite && is_sqlite_autoindex(&idx.name) {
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
                push(4, add_fk_sql(target_schema, &tb.name, fk, quote), None);
            }
            for ch in &src.checks {
                push(4, add_check_sql(target_schema, &tb.name, ch, quote), None);
            }
        }
    }

    // 2. Changed tables & extra tables.
    for tb in &cmp.tables {
        if tb.uncertain && tb.status != DiffStatus::Changed {
            continue;
        }
        if tb.status == DiffStatus::OnlyTarget && selected.contains(&tb.name) {
            push(
                6,
                format!("DROP TABLE {}", qualify(target_schema, &tb.name, quote)),
                tb.risk.map(RiskKind::warning_text),
            );
            continue;
        }
        if tb.status != DiffStatus::Changed {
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
                    ..
                } => match it.status {
                    DiffStatus::OnlySource => {
                        let Some(s) = source else { continue };
                        let nc = NewColumn {
                            name: s.name.clone(),
                            type_sql: s.type_name.clone(),
                            nullable: s.nullable,
                            default_sql: s.default.clone().unwrap_or_default(),
                            comment: String::new(),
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
                            comment: None,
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
                        if dialect == Dialect::Mysql && *auto_diff {
                            push(2, mysql_modify_auto(&qual, s, quote), warn);
                            continue;
                        }
                        let flavor = if dialect == Dialect::Mysql {
                            mysql_caps.flavor
                        } else {
                            MysqlFlavor::Mysql
                        };
                        let orig = vec![tg.clone()];
                        let mut edited = alter_columns::from_original(dialect, flavor, &orig);
                        if let Some(ec) = edited.first_mut() {
                            ec.type_sql = s.type_name.clone();
                            ec.nullable = s.nullable;
                            ec.default_sql = s.default.clone();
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
                    // Drop foreign keys first (prepended ahead of drop index/check).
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
                        push(4, add_fk_sql(target_schema, &tb.name, s, quote), None);
                    }
                }
                ItemData::Check { source, target } => {
                    if let Some(tg) = target {
                        let w = (it.status == DiffStatus::OnlyTarget)
                            .then(|| warn.clone())
                            .flatten();
                        push(
                            0,
                            drop_check_sql(dialect, target_schema, &tb.name, tg, quote),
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
    let statements = drop_fks;
    SyncPlan {
        can_sync: true,
        blocked_reason: None,
        statements,
    }
}

/// Default selection for a comparison: every safe, verified, supported difference.
pub fn default_selection(target_dialect: Option<Dialect>, cmp: &SchemaCompare) -> HashSet<String> {
    let mut sel = HashSet::new();
    for tb in &cmp.tables {
        match tb.status {
            DiffStatus::OnlySource if tb.default_selected() && target_dialect.is_some() => {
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
        // Verify default selection excludes drops.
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
        // MySQL & MariaDB share DbKind::Mysql / Dialect::Mysql.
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

        let ms = generate(
            DbKind::SqlServer,
            DbKind::SqlServer,
            MysqlCaps::default(),
            &cmp,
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
        // Unticked extra table is still present.
        assert!(cmp_after.table("old_tmp").is_some());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
