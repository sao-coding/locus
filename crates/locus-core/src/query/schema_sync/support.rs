//! What the target engine can sync, and why the rest cannot be ticked.

use crate::connection::schema_diff::{DiffItem, DiffStatus, ItemData, TableCompare, norm_idx_kind};
use crate::query::alter_columns::is_mysql_generated_extra;
use crate::util::copyfmt::Dialect;
use db_core::structure::{StructColumn, StructIndex};
use rust_i18n::t;

pub(super) fn is_sqlite_autoindex(name: &str) -> bool {
    name.to_ascii_lowercase().starts_with("sqlite_autoindex_")
}

pub(super) fn is_generated_col(d: Dialect, c: &StructColumn) -> bool {
    match d {
        Dialect::Mysql => is_mysql_generated_extra(c.extra.as_deref()),
        Dialect::SqlServer => c
            .extra
            .as_deref()
            .is_some_and(|e| e.trim_start().to_ascii_uppercase().starts_with("AS ")),
        Dialect::Postgres | Dialect::Oracle => c
            .extra
            .as_deref()
            .is_some_and(|e| e.starts_with("GENERATED ALWAYS AS (")),
        Dialect::Sqlite => false,
    }
}

pub(super) fn is_sqlite_non_constant_default(raw: &str) -> bool {
    let u = raw.trim().to_ascii_uppercase();
    if u.is_empty() {
        return false;
    }
    matches!(
        u.as_str(),
        "CURRENT_TIME" | "CURRENT_DATE" | "CURRENT_TIMESTAMP"
    ) || (u.contains('(') && !u.starts_with('\''))
}

pub(super) fn is_unique_constraint_index(idx: &StructIndex) -> bool {
    idx.kind.to_ascii_lowercase().contains("(constraint)")
}

/// Checks whether a non-primary index can be safely emitted in `d`.
pub(super) fn index_unsupported_reason(d: Dialect, idx: &StructIndex) -> Option<String> {
    if idx.columns.iter().any(|c| c.trim() == "<expr>") {
        return Some(t!("schema_compare.unsup_expr_index").into_owned());
    }
    let k = norm_idx_kind(&idx.kind);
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
        Dialect::SqlServer => matches!(k.as_str(), "btree" | "clustered" | "nonclustered"),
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
            // Without a type no ADD / ALTER statement can be written.
            if source
                .as_ref()
                .is_some_and(|s| s.type_name.trim().is_empty())
            {
                return Some(t!("schema_compare.unsup_incomplete_detail").into_owned());
            }
            // Only MySQL can switch auto-numbering on an existing column with one
            // MODIFY, and MySQL cannot add such a column without also adding its key.
            let auto_unsupported = match item.status {
                DiffStatus::Changed => {
                    *auto_diff && !matches!(target_dialect, Dialect::Mysql | Dialect::Sqlite)
                }
                DiffStatus::OnlySource => {
                    target_dialect == Dialect::Mysql
                        && source.as_ref().is_some_and(|s| s.auto_increment)
                }
                _ => false,
            };
            if auto_unsupported {
                return Some(t!("schema_compare.unsup_auto_increment").into_owned());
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
