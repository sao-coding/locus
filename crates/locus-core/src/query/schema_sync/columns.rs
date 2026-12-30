//! `ALTER TABLE` statements for one column difference.

use super::ddl::*;
use crate::connection::schema_diff::{DiffItem, DiffStatus, ItemData, TableCompare};
use crate::query::add_column::{self, NewColumn, Position};
use crate::query::alter_columns::{
    self, EditColumn, MysqlCaps, MysqlFlavor, mysql_on_update_clause,
};
use crate::util::copyfmt::Dialect;
use db_core::structure::StructColumn;

/// Phase that adds and changes columns.
const ALTER: u8 = 2;
/// Phase that drops columns, after everything that used them is gone.
const DROP: u8 = 5;

pub(super) struct ColumnCx<'a> {
    pub dialect: Dialect,
    pub src_flavor: MysqlFlavor,
    pub mysql_caps: MysqlCaps,
    pub target_schema: &'a str,
    pub quote: &'a dyn Fn(&str) -> String,
}

/// Phase and statements that make the target column match the source.
pub(super) fn column_sql(cx: &ColumnCx, tb: &TableCompare, it: &DiffItem) -> (u8, Vec<String>) {
    let ItemData::Column {
        source,
        target,
        auto_diff,
        comment_diff,
        on_update_diff,
        ..
    } = &it.data
    else {
        return (ALTER, Vec::new());
    };
    match (it.status, source, target) {
        (DiffStatus::OnlySource, Some(s), _) => (ALTER, add(cx, &tb.name, s)),
        (DiffStatus::OnlyTarget, _, Some(tg)) => (DROP, remove(cx, &tb.name, tg)),
        (DiffStatus::Changed, Some(s), Some(tg)) => {
            // A comment only the target has is kept.
            let source_comment = s.comment.as_deref().filter(|c| !c.trim().is_empty());
            let comment = source_comment
                .filter(|_| *comment_diff)
                .or(tg.comment.as_deref());
            let modify = cx.dialect == Dialect::Mysql && (*auto_diff || *on_update_diff);
            let sql = if modify {
                let qual = qualify(cx.target_schema, &tb.name, cx.quote);
                vec![mysql_modify_col(&qual, cx.src_flavor, s, comment, cx.quote)]
            } else {
                change(cx, &tb.name, s, tg, comment)
            };
            (ALTER, sql)
        }
        _ => (ALTER, Vec::new()),
    }
}

fn add(cx: &ColumnCx, table: &str, s: &StructColumn) -> Vec<String> {
    let d = cx.dialect;
    let on_update = d == Dialect::Mysql && mysql_on_update_clause(s.extra.as_deref()).is_some();
    // `add_column` knows neither identity columns nor ON UPDATE.
    if s.auto_increment || on_update {
        let qual = qualify(cx.target_schema, table, cx.quote);
        let def = create_table_col_def(d, cx.src_flavor, s, false, cx.quote);
        let sql = match d {
            Dialect::Oracle => format!("ALTER TABLE {qual} ADD ({def})"),
            Dialect::SqlServer => format!("ALTER TABLE {qual} ADD {def}"),
            _ => format!("ALTER TABLE {qual} ADD COLUMN {def}"),
        };
        return std::iter::once(sql)
            .chain(column_comment_sql(d, cx.target_schema, table, s, cx.quote))
            .collect();
    }
    let new = NewColumn {
        name: s.name.clone(),
        type_sql: s.type_name.clone(),
        nullable: s.nullable,
        default_sql: normalized_source_default(d, cx.src_flavor, s).unwrap_or_default(),
        comment: match d {
            Dialect::Sqlite => String::new(),
            _ => s.comment.clone().unwrap_or_default(),
        },
        position: Position::End,
    };
    // Only a blank name or type fails, and `unsupported_reason` rules those out.
    add_column::statements(d, cx.target_schema, table, &new, cx.quote).unwrap_or_default()
}

fn remove(cx: &ColumnCx, table: &str, tg: &StructColumn) -> Vec<String> {
    let edited = EditColumn {
        origin: Some(tg.name.clone()),
        name: tg.name.clone(),
        type_sql: tg.type_name.clone(),
        nullable: tg.nullable,
        default_sql: tg.default.clone(),
        comment: tg.comment.clone(),
        deleted: true,
    };
    alter(cx, table, tg, &[edited])
}

fn change(
    cx: &ColumnCx,
    table: &str,
    s: &StructColumn,
    tg: &StructColumn,
    comment: Option<&str>,
) -> Vec<String> {
    let mut edited =
        alter_columns::from_original(cx.dialect, cx.mysql_caps.flavor, std::slice::from_ref(tg));
    for e in &mut edited {
        e.type_sql = s.type_name.clone();
        e.nullable = s.nullable;
        e.comment = comment.map(str::to_string);
        // Both sides number themselves: keep the target's own sequence default,
        // or its `nextval` would be dropped.
        if !(s.auto_increment && tg.auto_increment) {
            e.default_sql = normalized_source_default(cx.dialect, cx.src_flavor, s);
        }
    }
    alter(cx, table, tg, &edited)
}

fn alter(cx: &ColumnCx, table: &str, tg: &StructColumn, edited: &[EditColumn]) -> Vec<String> {
    alter_columns::plan(
        cx.dialect,
        cx.mysql_caps,
        cx.target_schema,
        table,
        std::slice::from_ref(tg),
        edited,
        cx.quote,
    )
    .map(|p| p.statements)
    .unwrap_or_default()
}
