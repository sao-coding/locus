//! Statement and clause builders for each dialect.

use super::support::{is_generated_col, is_sqlite_autoindex, is_unique_constraint_index};
use crate::connection::schema_diff::{TableDef, is_sequence_default, norm_idx_kind};
use crate::query::add_column;
use crate::query::alter_columns::{
    MysqlCaps, MysqlFlavor, is_mysql_generated_extra, mysql_on_update_clause, seed_default,
};
use crate::util::copyfmt::Dialect;
use db_core::structure::{StructCheck, StructColumn, StructForeignKey, StructIndex, bare_check};

pub(super) fn qualify(schema: &str, table: &str, quote: &dyn Fn(&str) -> String) -> String {
    add_column::qualify(schema, table, quote)
}

pub(super) fn col_list(cols: &[String], quote: &dyn Fn(&str) -> String) -> String {
    cols.iter().map(|c| quote(c)).collect::<Vec<_>>().join(", ")
}

pub(super) fn norm_fk_rule(rule: &str) -> Option<String> {
    let r = rule.trim().to_ascii_uppercase();
    if r.is_empty() || r == "NO ACTION" {
        None
    } else {
        Some(r)
    }
}

pub(super) fn fk_clause(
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

pub(super) fn normalized_source_default(
    d: Dialect,
    src_flavor: MysqlFlavor,
    c: &StructColumn,
) -> Option<String> {
    if c.auto_increment && is_sequence_default(c.default.as_deref()) {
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

pub(super) fn create_table_col_def(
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
    if d == Dialect::SqlServer && is_generated_col(d, c) {
        // `AS (expression)` replaces the type and the nullability.
        return format!("{qname} {}", c.extra.as_deref().unwrap_or_default());
    }
    if matches!(d, Dialect::Postgres | Dialect::Oracle) && is_generated_col(d, c) {
        // Its expression is also read as the default, which must not be written again.
        let clause = c.extra.as_deref().unwrap_or_default();
        let null = if c.nullable { "" } else { " NOT NULL" };
        return format!("{qname} {ty} {clause}{null}");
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

/// Statement that sets a column comment, for engines that keep it out of the column definition.
pub(super) fn column_comment_sql(
    d: Dialect,
    target_schema: &str,
    table: &str,
    c: &StructColumn,
    quote: &dyn Fn(&str) -> String,
) -> Option<String> {
    let cmt = c
        .comment
        .as_deref()
        .map(str::trim)
        .filter(|x| !x.is_empty())?;
    match d {
        Dialect::Postgres | Dialect::Oracle => Some(format!(
            "COMMENT ON COLUMN {}.{} IS {}",
            qualify(target_schema, table, quote),
            quote(&c.name),
            add_column::literal(cmt)
        )),
        Dialect::SqlServer => Some(add_column::mssql_comment(
            "sp_addextendedproperty",
            target_schema,
            table,
            &c.name,
            Some(cmt),
        )),
        Dialect::Mysql | Dialect::Sqlite => None,
    }
}

pub(super) fn create_table_sql(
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

pub(super) fn drop_index_sql(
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

pub(super) fn add_index_sql(
    d: Dialect,
    target_schema: &str,
    table: &str,
    idx: &StructIndex,
    quote: &dyn Fn(&str) -> String,
) -> String {
    let qual = qualify(target_schema, table, quote);
    let cols = col_list(&idx.columns, quote);
    let k = norm_idx_kind(&idx.kind);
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

pub(super) fn drop_fk_sql(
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

pub(super) fn add_fk_sql(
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

pub(super) fn drop_check_sql(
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

pub(super) fn add_check_sql(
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

pub(super) fn mysql_modify_col(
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
