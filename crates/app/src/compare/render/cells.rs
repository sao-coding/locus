//! What one side of a difference shows: tokens, with the changed ones marked.

use super::*;
use locus_core::connection::db::{StructColumn, StructForeignKey, StructIndex};

/// Text of a token and whether it differs from the other side.
pub(super) type Part = (String, bool);

/// Renders tokens of one side, keeping each token unbroken (`whitespace_nowrap`),
/// wrapping only between tokens, ellipsizing any single token wider than its cell
/// with a tooltip showing the full text, and pinning the first line to `CELL_LH`.
pub(super) fn tokens_el(
    tok_prefix: &str,
    parts: Vec<Part>,
    empty_label: &str,
    muted: bool,
    t: &crate::shell::theme::Tokens,
    cx: &App,
) -> AnyElement {
    if parts.is_empty() {
        return div()
            .h(px(CELL_LH))
            .line_height(px(CELL_LH))
            .text_color(t.tx3)
            .flex()
            .items_center()
            .child(bar_text(empty_label.to_string(), TX_XS, cx))
            .into_any_element();
    }
    h_flex()
        .flex_wrap()
        .w_full()
        .min_w_0()
        .gap_x(px(S2))
        .line_height(px(CELL_LH))
        .font_family(crate::shell::theme::ui_mono(cx))
        .text_size(text_rem(TX_MONO))
        .when(muted, |d| d.text_color(t.tx3))
        .children(parts.into_iter().enumerate().map(|(ix, (text, changed))| {
            let mut d = div()
                .id(SharedString::from(format!("{tok_prefix}-{ix}")))
                .max_w_full()
                .min_w_0()
                .h(px(CELL_LH))
                .flex()
                .items_center()
                .overflow_hidden()
                .tooltip(crate::shell::style::tip(text.clone()))
                // On the same baseline as the name beside it.
                .child(bar_mono(text, TX_MONO, cx).min_w_0().truncate());
            if changed {
                d = d.text_color(t.yel_text).font_weight(FontWeight::BOLD);
            }
            d
        }))
        .into_any_element()
}

/// ON UPDATE or a generated expression, without MySQL's markers for facts shown elsewhere.
fn extra_text(c: &StructColumn) -> String {
    let words = c.extra.as_deref().unwrap_or_default().split_whitespace();
    words
        .filter(|w| {
            !w.eq_ignore_ascii_case("DEFAULT_GENERATED")
                && !w.eq_ignore_ascii_case("auto_increment")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[expect(clippy::too_many_arguments, reason = "explicit diff highlight flags")]
fn column_parts(
    c: &StructColumn,
    other: Option<&StructColumn>,
    type_diff: bool,
    null_diff: bool,
    pk_diff: bool,
    default_diff: bool,
    auto_diff: bool,
    comment_diff: bool,
    extra_diff: bool,
) -> Vec<Part> {
    let cmp = other.is_some();
    let mut out = vec![(c.type_name.clone(), cmp && type_diff)];
    out.push((
        if c.nullable { "NULL" } else { "NOT NULL" }.to_string(),
        cmp && null_diff,
    ));
    if c.primary_key {
        out.push(("PK".to_string(), cmp && pk_diff));
    }
    if c.auto_increment {
        out.push(("AUTO".to_string(), cmp && auto_diff));
    }
    let extra = extra_text(c);
    // The expression of a generated column is also read as its default.
    let generated = extra.to_ascii_uppercase().starts_with("GENERATED ALWAYS");
    if let Some(d) = c
        .default
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !generated)
    {
        out.push((format!("DEFAULT {d}"), cmp && default_diff));
    }
    if !extra.is_empty() {
        let changed = cmp && (extra_diff || (generated && default_diff));
        out.push((extra, changed));
    }
    if let Some(cm) = c
        .comment
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && cmp
        && comment_diff
    {
        out.push((format!("COMMENT '{cm}'"), true));
    }
    out
}

fn push_col_list(out: &mut Vec<Part>, prefix: &str, cols: &[String], suffix: &str, changed: bool) {
    if cols.is_empty() {
        out.push((format!("{prefix}(){suffix}"), changed));
        return;
    }
    for (i, col) in cols.iter().enumerate() {
        let mut s = String::new();
        if i == 0 {
            s.push_str(prefix);
            s.push('(');
        }
        s.push_str(col);
        if i + 1 < cols.len() {
            s.push(',');
        } else {
            s.push(')');
            s.push_str(suffix);
        }
        out.push((s, changed));
    }
}

fn index_parts(
    idx: &StructIndex,
    other: Option<&StructIndex>,
    unique_diff: bool,
    cols_diff: bool,
    primary_diff: bool,
    kind_diff: bool,
) -> Vec<Part> {
    let cmp = other.is_some();
    let mut out = Vec::new();
    if idx.primary {
        out.push(("PRIMARY".to_string(), cmp && primary_diff));
    } else if idx.unique {
        out.push(("UNIQUE".to_string(), cmp && unique_diff));
    }
    let k = idx.kind.trim();
    if !k.is_empty() && !k.eq_ignore_ascii_case("btree") && !k.eq_ignore_ascii_case("normal") {
        out.push((k.to_string(), cmp && kind_diff));
    }
    push_col_list(&mut out, "", &idx.columns, "", cmp && cols_diff);
    out
}

fn fk_parts(
    fk: &StructForeignKey,
    other: Option<&StructForeignKey>,
    cols_diff: bool,
    ref_diff: bool,
    on_delete_diff: bool,
    on_update_diff: bool,
) -> Vec<Part> {
    let cmp = other.is_some();
    let mut out = Vec::new();
    push_col_list(&mut out, "", &fk.columns, " →", cmp && cols_diff);
    push_col_list(
        &mut out,
        &fk.ref_table,
        &fk.ref_columns,
        "",
        cmp && ref_diff,
    );
    let del = fk.on_delete.trim().to_ascii_uppercase();
    if !del.is_empty() && del != "NO ACTION" {
        out.push((format!("ON DELETE {del}"), cmp && on_delete_diff));
    }
    let upd = fk.on_update.trim().to_ascii_uppercase();
    if !upd.is_empty() && upd != "NO ACTION" {
        out.push((format!("ON UPDATE {upd}"), cmp && on_update_diff));
    }
    out
}

/// Tokens of one difference for the source and the target side; empty when that side has none.
pub(super) fn item_parts(it: &DiffItem) -> (Vec<Part>, Vec<Part>) {
    match &it.data {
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
        } => both(source, target, |c, other| {
            column_parts(
                c,
                other,
                *type_diff,
                *null_diff,
                *pk_diff,
                *default_diff,
                *auto_diff,
                *comment_diff,
                *on_update_diff || *generated_diff,
            )
        }),
        ItemData::Index {
            source,
            target,
            unique_diff,
            cols_diff,
            primary_diff,
            kind_diff,
        } => both(source, target, |i, other| {
            index_parts(
                i,
                other,
                *unique_diff,
                *cols_diff,
                *primary_diff,
                *kind_diff,
            )
        }),
        ItemData::ForeignKey {
            source,
            target,
            cols_diff,
            ref_diff,
            on_delete_diff,
            on_update_diff,
        } => both(source, target, |f, other| {
            fk_parts(
                f,
                other,
                *cols_diff,
                *ref_diff,
                *on_delete_diff,
                *on_update_diff,
            )
        }),
        ItemData::Check { source, target } => both(source, target, |c, other| {
            vec![(c.expression.clone(), other.is_some() && it.is_diff())]
        }),
    }
}

/// Applies `parts` to each side, with the other side to compare against.
fn both<T>(
    source: &Option<T>,
    target: &Option<T>,
    parts: impl Fn(&T, Option<&T>) -> Vec<Part>,
) -> (Vec<Part>, Vec<Part>) {
    let side =
        |a: &Option<T>, b: &Option<T>| a.as_ref().map(|x| parts(x, b.as_ref())).unwrap_or_default();
    (side(source, target), side(target, source))
}

#[cfg(test)]
mod tests {
    use super::{StructColumn, column_parts};

    fn shown(default: Option<&str>, extra: &str) -> Vec<String> {
        let c = StructColumn {
            name: "c".into(),
            type_name: "int".into(),
            nullable: true,
            default: default.map(str::to_string),
            primary_key: false,
            auto_increment: false,
            comment: None,
            extra: Some(extra.into()),
        };
        column_parts(&c, None, false, false, false, false, false, false, false)
            .into_iter()
            .skip(2)
            .map(|p| p.0)
            .collect()
    }

    #[test]
    fn extra_shows_the_clause_and_not_server_markers() {
        assert_eq!(
            shown(Some("(a * 2)"), "GENERATED ALWAYS AS (a * 2) STORED"),
            ["GENERATED ALWAYS AS (a * 2) STORED"]
        );
        assert_eq!(
            shown(Some("NOW()"), "DEFAULT_GENERATED on update NOW()"),
            ["DEFAULT NOW()", "on update NOW()"]
        );
        assert!(shown(None, "DEFAULT_GENERATED").is_empty());
        assert!(shown(None, "auto_increment").is_empty());
    }
}
