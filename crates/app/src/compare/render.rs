//! Rendering for the "Compare structure" page tab, matching the approved demo
//! (`schema-compare-26.html`) using Locus design tokens, radii, and controls.

use super::{CachedSqlLine, ComparePage, FilterMode, PickerSide, SchemaListState};
use crate::shell::bartext::{bar_mono, bar_text};
use crate::shell::scale::*;
use crate::shell::seg::{SegItem, seg, seg_fill};
use crate::shell::tab_groups::{conn_dot, env_tag};
use crate::shell::theme::ChipSize;
use crate::shell::*;
use crate::ui::{input, toggle};
use locus_core::connection::schema_diff::{
    DiffItem, DiffStatus, ItemData, ItemSection, RiskKind, SchemaCompare, TableCompare,
};
use locus_core::query::schema_sync::{self, SyncPlan};
use std::rc::Rc;

const LIST_W: f32 = 236.0;
const LIST_W_NARROW: f32 = 168.0;
const SQL_H: f32 = 236.0;
const FOOTER_H: f32 = 46.0;
const ROW_H: f32 = 30.0;
const CELL_LH: f32 = 20.0;
const PICKER_W: f32 = 290.0;
const GRID_CHK_W: f32 = 20.0;
const GRID_MARK_W: f32 = 16.0;

fn is_data_loss(r: RiskKind) -> bool {
    matches!(r, RiskKind::DropTable | RiskKind::DropColumn)
}

#[derive(Clone)]
enum ListRow {
    Group(String),
    Table(String),
}

fn status_mark(s: DiffStatus, t: &crate::shell::theme::Tokens) -> (&'static str, Hsla) {
    match s {
        DiffStatus::OnlySource => ("+", t.grn_text),
        DiffStatus::OnlyTarget => ("−", t.red_text),
        DiffStatus::Changed => ("~", t.yel_text),
        DiffStatus::Same => ("=", t.tx3),
    }
}

fn status_bg(s: DiffStatus, t: &crate::shell::theme::Tokens) -> Option<Hsla> {
    match s {
        DiffStatus::OnlySource => Some(t.grn.opacity(0.11)),
        DiffStatus::OnlyTarget => Some(t.red.opacity(0.11)),
        DiffStatus::Changed => Some(t.yel.opacity(0.10)),
        DiffStatus::Same => None,
    }
}

fn mark_el(s: DiffStatus, t: &crate::shell::theme::Tokens, cx: &App) -> AnyElement {
    let (sym, color) = status_mark(s, t);
    div()
        .w(px(GRID_MARK_W))
        .h(px(CELL_LH))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .text_color(color)
        .font_weight(FontWeight::BOLD)
        .child(bar_mono(sym, TX_BASE, cx))
        .into_any_element()
}

/// Renders tokens of one side, keeping each token unbroken (`whitespace_nowrap`),
/// wrapping only between tokens, ellipsizing any single token wider than its cell
/// with a tooltip showing the full text, and pinning the first line to `CELL_LH`.
fn tokens_el(
    tok_prefix: &str,
    parts: Vec<(String, bool)>,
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
            .text_size(text_rem(TX_XS))
            .flex()
            .items_center()
            .whitespace_nowrap()
            .child(empty_label.to_string())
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
                .line_height(px(CELL_LH))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .tooltip(crate::shell::style::tip(text.clone()))
                .child(text);
            if changed {
                d = d.text_color(t.yel_text).font_weight(FontWeight::BOLD);
            }
            d
        }))
        .into_any_element()
}

#[expect(clippy::too_many_arguments, reason = "explicit diff highlight flags")]
fn column_parts(
    c: &locus_core::connection::db::StructColumn,
    other: Option<&locus_core::connection::db::StructColumn>,
    type_diff: bool,
    null_diff: bool,
    pk_diff: bool,
    default_diff: bool,
    auto_diff: bool,
    comment_diff: bool,
) -> Vec<(String, bool)> {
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
    if let Some(d) = c
        .default
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        out.push((format!("DEFAULT {d}"), cmp && default_diff));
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

fn push_col_list(
    out: &mut Vec<(String, bool)>,
    prefix: &str,
    cols: &[String],
    suffix: &str,
    changed: bool,
) {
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
    idx: &locus_core::connection::db::StructIndex,
    other: Option<&locus_core::connection::db::StructIndex>,
    unique_diff: bool,
    cols_diff: bool,
    primary_diff: bool,
    kind_diff: bool,
) -> Vec<(String, bool)> {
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
    fk: &locus_core::connection::db::StructForeignKey,
    other: Option<&locus_core::connection::db::StructForeignKey>,
    cols_diff: bool,
    ref_diff: bool,
    on_delete_diff: bool,
    on_update_diff: bool,
) -> Vec<(String, bool)> {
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

impl ComparePage {
    /// Header controls placed inside the card header by `render_compare_header`.
    pub(crate) fn render_header_controls(&self, entity: &Entity<Self>, cx: &App) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let side_btn = |id: &'static str, side: PickerSide, val: Option<&(String, String)>| {
            let role_label = if side == PickerSide::Source {
                t!("schema_compare.source")
            } else {
                t!("schema_compare.target")
            };
            let open = self.picker == Some(side);
            let e = entity.clone();
            let mut b = btn::ghost(id)
                .min_w_0()
                .flex_shrink(1.)
                .overflow_hidden()
                .dropdown_caret(true)
                .when(open, |d| d.bg(t.hv))
                .on_click(move |_, _, cx| {
                    e.update(cx, |p, cx| p.toggle_picker(side, cx));
                })
                .child(div().flex_none().text_color(t.tx3).child(bar_text(
                    role_label.into_owned(),
                    TX_XS,
                    cx,
                )));
            if let Some((cid, schema)) = val {
                let conn = self.conn_info(cid);
                let label = conn.map_or_else(
                    || format!("{cid} · {schema}"),
                    |c| format!("{} · {schema}", c.name),
                );
                if let Some(c) = conn {
                    b = b.child(c.badge.chip(
                        ChipSize {
                            w: 20.,
                            h: 18.,
                            text: 10.,
                        },
                        cx,
                    ));
                }
                b = b.child(
                    bar_text(label, TX_SM, cx)
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.tx1),
                );
                if let Some(c) = conn {
                    b = b.child(env_tag(c.env, cx));
                }
            } else {
                b = b.child(
                    bar_text(t!("schema_compare.pick_target").into_owned(), TX_SM, cx)
                        .min_w_0()
                        .truncate()
                        .text_color(t.acc_text),
                );
            }
            b
        };

        let can_swap = self.source.is_some() || self.target.is_some();
        let can_refresh = self.source.is_some() && self.target.is_some() && !self.loading;
        let can_copy = self.current_result().is_some();

        let e_swap = entity.clone();
        let e_ref = entity.clone();
        let e_copy = entity.clone();
        h_flex()
            .w_full()
            .min_w_0()
            .gap(px(S3))
            .items_center()
            .child(side_btn(
                "cmp-source",
                PickerSide::Source,
                self.source.as_ref(),
            ))
            .child(
                btn::icon("cmp-swap", crate::shell::icons::icon("arrow-left-right"))
                    .tooltip(t!("schema_compare.swap").to_string())
                    .disabled(!can_swap)
                    .on_click(move |_, _, cx| {
                        e_swap.update(cx, |p, cx| p.swap(cx));
                    }),
            )
            .child(side_btn(
                "cmp-target",
                PickerSide::Target,
                self.target.as_ref(),
            ))
            .child(div().flex_1().min_w(px(S2)))
            .child(
                btn::icon("cmp-refresh", crate::shell::icons::icon("refresh"))
                    .tooltip(t!("schema_compare.refresh").to_string())
                    .disabled(!can_refresh)
                    .on_click(move |_, _, cx| {
                        e_ref.update(cx, |p, cx| p.refresh(cx));
                    }),
            )
            .child(
                btn::icon("cmp-copy", crate::shell::icons::icon("copy"))
                    .tooltip(t!("schema_compare.copy").to_string())
                    .disabled(!can_copy)
                    .on_click(move |_, _, cx| {
                        e_copy.update(cx, |p, cx| p.copy_report(cx));
                    }),
            )
            .into_any_element()
    }

    fn render_picker(&self, side: PickerSide, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let current = match side {
            PickerSide::Source => self.source.as_ref(),
            PickerSide::Target => self.target.as_ref(),
        };
        let title = if side == PickerSide::Source {
            t!("schema_compare.choose_source")
        } else {
            t!("schema_compare.choose_target")
        };
        let left_px = if side == PickerSide::Source {
            S4
        } else {
            210.0
        };
        div()
            .id("cmp-picker")
            .absolute()
            .top(px(S2))
            .left(px(left_px))
            .w(px(PICKER_W))
            .max_h(px(380.))
            .flex()
            .flex_col()
            .bg(t.pop)
            .border_1()
            .border_color(t.ln)
            .rounded(px(R_SURFACE))
            .shadow_lg()
            .p(px(S3))
            .gap(px(S1))
            .overflow_y_scroll()
            .test_support()
            .child(
                div()
                    .px(px(S3))
                    .py(px(S2))
                    .text_size(text_rem(TX_XS))
                    .text_color(t.tx3)
                    .child(title.into_owned()),
            )
            .children(self.conns.iter().map(|c| {
                let cid = c.id.clone();
                let expanded = self.picker_conn.as_deref() == Some(cid.as_str());
                let cid_toggle = cid.clone();
                let schemas_el = expanded.then(|| match self.conn_schemas.get(&cid) {
                    None | Some(SchemaListState::Loading) => div()
                        .pl(px(S6))
                        .py(px(S2))
                        .text_size(text_rem(TX_XS))
                        .text_color(t.tx3)
                        .child(t!("objects.loading").into_owned())
                        .into_any_element(),
                    Some(SchemaListState::Failed(err)) => div()
                        .pl(px(S6))
                        .py(px(S2))
                        .text_size(text_rem(TX_XS))
                        .text_color(t.red_text)
                        .whitespace_normal()
                        .child(err.clone())
                        .into_any_element(),
                    Some(SchemaListState::Loaded(list)) => {
                        if list.is_empty() {
                            div()
                                .pl(px(S6))
                                .py(px(S2))
                                .text_size(text_rem(TX_XS))
                                .text_color(t.tx3)
                                .child(t!("objects.none").into_owned())
                                .into_any_element()
                        } else {
                            v_flex()
                                .pl(px(S5))
                                .gap(px(S1))
                                .children(list.iter().map(|s| {
                                    let active =
                                        current.is_some_and(|(cc, ss)| cc == &cid && ss == s);
                                    let (cid_pick, s_pick) = (cid.clone(), s.clone());
                                    h_flex()
                                        .id(SharedString::from(format!("cmp-pick-{cid}-{s}")))
                                        .h(px(H_CONTROL))
                                        .px(px(S3))
                                        .gap(px(S3))
                                        .items_center()
                                        .rounded(px(R_CONTROL))
                                        .cursor_pointer()
                                        .when(active, |d| d.bg(t.sel).text_color(t.tx1))
                                        .when(!active, |d| d.hover(|st| st.bg(t.hv)))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.set_side(
                                                side,
                                                (cid_pick.clone(), s_pick.clone()),
                                                cx,
                                            );
                                        }))
                                        .child(
                                            crate::shell::icons::icon("layers")
                                                .size(px(13.))
                                                .text_color(t.tx3),
                                        )
                                        .child(div().flex_1().min_w_0().truncate().child(
                                            bar_text(s.clone(), TX_SM, cx).min_w_0().truncate(),
                                        ))
                                        .test_support()
                                }))
                                .into_any_element()
                        }
                    }
                });
                v_flex()
                    .gap(px(S1))
                    .child(
                        h_flex()
                            .id(SharedString::from(format!("cmp-pconn-{cid}")))
                            .h(px(ROW_H))
                            .px(px(S3))
                            .gap(px(S3))
                            .items_center()
                            .rounded(px(R_CONTROL))
                            .cursor_pointer()
                            .when(expanded, |d| d.bg(t.hv))
                            .hover(|st| st.bg(t.hv))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.expand_picker_conn(cid_toggle.clone(), cx);
                            }))
                            .child(
                                Icon::new(if expanded {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .xsmall()
                                .text_color(t.tx3),
                            )
                            .child(conn_dot(c.color))
                            .child(
                                div().flex_1().min_w_0().truncate().child(
                                    bar_text(c.name.clone(), TX_SM, cx).min_w_0().truncate(),
                                ),
                            )
                            .child(env_tag(c.env, cx))
                            .test_support(),
                    )
                    .children(schemas_el)
            }))
            .into_any_element()
    }

    fn render_empty_state(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let (title, hint, show_pick, show_refresh) = if self.target.is_none() {
            (
                t!("schema_compare.no_target_title").into_owned(),
                t!("schema_compare.no_target_hint").into_owned(),
                true,
                false,
            )
        } else if self.restored_idle {
            (
                t!("schema_compare.restored_title").into_owned(),
                t!("schema_compare.restored_hint").into_owned(),
                false,
                true,
            )
        } else {
            (
                t!("schema_compare.reading").into_owned(),
                t!("schema_compare.no_target_hint").into_owned(),
                false,
                false,
            )
        };
        v_flex()
            .id("cmp-empty")
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap(px(S4))
            .p(px(S7))
            .test_support()
            .child(
                crate::shell::icons::icon("arrow-left-right")
                    .size(px(28.))
                    .text_color(t.tx3),
            )
            .child(
                div()
                    .text_size(text_rem(TX_MD))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.tx1)
                    .child(title),
            )
            .child(
                div()
                    .text_size(text_rem(TX_SM))
                    .text_color(t.tx3)
                    .whitespace_normal()
                    .text_center()
                    .max_w(px(380.))
                    .child(hint),
            )
            .when(show_pick, |d| {
                d.child(
                    btn::primary("cmp-choose-target")
                        .label(t!("schema_compare.pick_target").to_string())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_picker(PickerSide::Target, cx);
                        })),
                )
            })
            .when(show_refresh, |d| {
                d.child(
                    btn::primary("cmp-load-restored")
                        .label(t!("schema_compare.refresh").to_string())
                        .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                )
            })
            .into_any_element()
    }

    fn render_loading_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let msg = if self.progress_src.1 > 0 || self.progress_tgt.1 > 0 {
            t!(
                "schema_compare.reading_progress",
                sd = self.progress_src.0.to_string(),
                st = self.progress_src.1.to_string(),
                td = self.progress_tgt.0.to_string(),
                tt = self.progress_tgt.1.to_string()
            )
            .into_owned()
        } else {
            t!("schema_compare.reading").into_owned()
        };
        h_flex()
            .id("cmp-loading")
            .flex_none()
            .px(px(S5))
            .py(px(S3))
            .gap(px(S4))
            .items_center()
            .border_b_1()
            .border_color(t.ln)
            .bg(t.panel)
            .test_support()
            .child(crate::shell::style::spinner(t.acc))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(t.tx2)
                    .child(bar_text(msg, TX_SM, cx).min_w_0().truncate()),
            )
            .child(
                btn::secondary("cmp-cancel")
                    .compact()
                    .label(t!("common.cancel").to_string())
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_load(cx))),
            )
            .into_any_element()
    }

    fn render_left_list(
        &self,
        cmp: &SchemaCompare,
        list_w: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let diff_n = cmp.diff_table_count();
        let same_n = cmp.same_table_count();
        let all_n = cmp.tables.len();
        let me = cx.entity();
        let seg_item = |mode: FilterMode, id: &'static str, label: String| {
            let e = me.clone();
            SegItem::new(
                id,
                label,
                self.filter == mode,
                Rc::new(move |_, _, cx| {
                    e.update(cx, |p, cx| {
                        p.filter = mode;
                        cx.notify();
                    });
                }),
            )
        };
        let flt = seg_fill(
            vec![
                seg_item(
                    FilterMode::Diff,
                    "cmp-flt-diff",
                    t!("schema_compare.flt_diff", n = diff_n.to_string()).into_owned(),
                ),
                seg_item(
                    FilterMode::Same,
                    "cmp-flt-same",
                    t!("schema_compare.flt_same", n = same_n.to_string()).into_owned(),
                ),
                seg_item(
                    FilterMode::All,
                    "cmp-flt-all",
                    t!("schema_compare.flt_all", n = all_n.to_string()).into_owned(),
                ),
            ],
            cx,
        );
        let visible = self.filtered_tables(cmp);
        let groups: [(DiffStatus, &str); 4] = [
            (DiffStatus::OnlySource, "schema_compare.group_missing"),
            (DiffStatus::Changed, "schema_compare.group_diff"),
            (DiffStatus::OnlyTarget, "schema_compare.group_extra"),
            (DiffStatus::Same, "schema_compare.group_same"),
        ];
        let mut flat: Vec<ListRow> = Vec::new();
        for (st, key) in groups {
            let items: Vec<&TableCompare> = visible
                .iter()
                .copied()
                .filter(|tb| tb.status == st)
                .collect();
            if items.is_empty() {
                continue;
            }
            flat.push(ListRow::Group(
                t!(key, n = items.len().to_string()).into_owned(),
            ));
            for tb in items {
                flat.push(ListRow::Table(tb.name.clone()));
            }
        }
        let n = flat.len();
        let flat_rc = Rc::new(flat);
        let list_body: AnyElement = if n == 0 {
            div()
                .p(px(S6))
                .text_size(text_rem(TX_SM))
                .text_color(t.tx3)
                .child(t!("schema_compare.no_match").into_owned())
                .into_any_element()
        } else {
            let rows_scroll = self.rows_scroll.clone();
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(
                    uniform_list(
                        "cmp-rows",
                        n,
                        cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                            let t = crate::shell::theme::tokens(cx);
                            let me = cx.entity();
                            range
                                .filter_map(|ix| {
                                    let row = flat_rc.get(ix)?;
                                    match row {
                                        ListRow::Group(label) => Some(
                                            h_flex()
                                                .w_full()
                                                .h(px(ROW_H))
                                                .px(px(S3))
                                                .items_end()
                                                .pb(px(S1))
                                                .text_color(t.tx3)
                                                .child(bar_text(label.clone(), TX_XS, cx))
                                                .into_any_element(),
                                        ),
                                        ListRow::Table(name) => {
                                            let cmp = this.current_result()?;
                                            let tb = cmp.table(name)?;
                                            let active = this.current_table.as_deref()
                                                == Some(tb.name.as_str());
                                            let (has_chk, all_on, mixed) =
                                                this.item_checkbox_state(tb);
                                            let name_click = tb.name.clone();
                                            let name_chk = tb.name.clone();
                                            let count = tb.diff_count();
                                            let me = me.clone();
                                            Some(
                                                h_flex()
                                                    .id(SharedString::from(format!(
                                                        "cmp-tbl-{}",
                                                        tb.name
                                                    )))
                                                    .w_full()
                                                    .h(px(ROW_H))
                                                    .px(px(S3))
                                                    .gap(px(S3))
                                                    .items_center()
                                                    .rounded(px(R_CONTROL))
                                                    .cursor_pointer()
                                                    .when(active, |d| d.bg(t.on).text_color(t.tx1))
                                                    .when(!active, |d| d.hover(|s| s.bg(t.hv)))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.current_table =
                                                            Some(name_click.clone());
                                                        cx.notify();
                                                    }))
                                                    .child(if has_chk {
                                                        toggle::checkbox(SharedString::from(
                                                            format!("cmp-tchk-{}", tb.name),
                                                        ))
                                                        .checked(all_on)
                                                        .indeterminate(mixed)
                                                        .on_change({
                                                            let e = me;
                                                            move |_, _, cx| {
                                                                e.update(cx, |p, cx| {
                                                                    p.toggle_table(&name_chk, cx)
                                                                });
                                                            }
                                                        })
                                                        .into_any_element()
                                                    } else {
                                                        div()
                                                            .w(px(14.))
                                                            .flex_none()
                                                            .into_any_element()
                                                    })
                                                    .child(mark_el(tb.status, &t, cx))
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .overflow_hidden()
                                                            .child(
                                                                bar_text(
                                                                    tb.name.clone(),
                                                                    TX_SM,
                                                                    cx,
                                                                )
                                                                .w_full()
                                                                .min_w_0()
                                                                .truncate(),
                                                            ),
                                                    )
                                                    .when(tb.status == DiffStatus::Changed, |d| {
                                                        d.child(
                                                            div()
                                                                .id(SharedString::from(format!(
                                                                    "cmp-tcnt-{}",
                                                                    tb.name
                                                                )))
                                                                .flex_none()
                                                                .text_color(t.tx3)
                                                                .test_support()
                                                                .child(bar_text(
                                                                    count.to_string(),
                                                                    TX_XS,
                                                                    cx,
                                                                )),
                                                        )
                                                    })
                                                    .test_support()
                                                    .into_any_element(),
                                            )
                                        }
                                    }
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .track_scroll(&rows_scroll)
                    .size_full(),
                )
                .vertical_scrollbar(&rows_scroll)
                .into_any_element()
        };

        v_flex()
            .id("cmp-list")
            .w(px(list_w))
            .flex_none()
            .min_h_0()
            .h_full()
            .bg(t.main)
            .border_r_1()
            .border_color(t.ln)
            .p(px(S4))
            .gap(px(S3))
            .test_support()
            .child(input::search(&self.search))
            .child(flt)
            .child(list_body)
            .into_any_element()
    }

    fn render_item_row(
        &self,
        tb: &TableCompare,
        it: &DiffItem,
        stacked: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let dialect = self.target_dialect();
        let unsup = dialect.and_then(|d| schema_sync::unsupported_reason(d, tb, it));
        let selectable = self.item_selectable(tb, it);
        let checked = self.selected.contains(&it.key);
        let key_chk = it.key.clone();
        let none = t!("schema_compare.absent").into_owned();
        let plain = self.plain_mode;
        let muted_side = plain && it.status == DiffStatus::OnlyTarget;
        let src_prefix = format!("cmp-tsrc-{}", it.key);
        let tgt_prefix = format!("cmp-ttgt-{}", it.key);
        let (src_el, tgt_el) = match &it.data {
            ItemData::Column {
                source,
                target,
                type_diff,
                null_diff,
                pk_diff,
                default_diff,
                auto_diff,
                comment_diff,
                ..
            } => (
                tokens_el(
                    &src_prefix,
                    source
                        .as_ref()
                        .map(|s| {
                            column_parts(
                                s,
                                target.as_ref(),
                                *type_diff,
                                *null_diff,
                                *pk_diff,
                                *default_diff,
                                *auto_diff,
                                *comment_diff,
                            )
                        })
                        .unwrap_or_default(),
                    &none,
                    muted_side,
                    &t,
                    cx,
                ),
                tokens_el(
                    &tgt_prefix,
                    target
                        .as_ref()
                        .map(|tg| {
                            column_parts(
                                tg,
                                source.as_ref(),
                                *type_diff,
                                *null_diff,
                                *pk_diff,
                                *default_diff,
                                *auto_diff,
                                *comment_diff,
                            )
                        })
                        .unwrap_or_default(),
                    &none,
                    muted_side,
                    &t,
                    cx,
                ),
            ),
            ItemData::Index {
                source,
                target,
                unique_diff,
                cols_diff,
                primary_diff,
                kind_diff,
            } => (
                tokens_el(
                    &src_prefix,
                    source
                        .as_ref()
                        .map(|s| {
                            index_parts(
                                s,
                                target.as_ref(),
                                *unique_diff,
                                *cols_diff,
                                *primary_diff,
                                *kind_diff,
                            )
                        })
                        .unwrap_or_default(),
                    &none,
                    muted_side,
                    &t,
                    cx,
                ),
                tokens_el(
                    &tgt_prefix,
                    target
                        .as_ref()
                        .map(|tg| {
                            index_parts(
                                tg,
                                source.as_ref(),
                                *unique_diff,
                                *cols_diff,
                                *primary_diff,
                                *kind_diff,
                            )
                        })
                        .unwrap_or_default(),
                    &none,
                    muted_side,
                    &t,
                    cx,
                ),
            ),
            ItemData::ForeignKey {
                source,
                target,
                cols_diff,
                ref_diff,
                on_delete_diff,
                on_update_diff,
            } => (
                tokens_el(
                    &src_prefix,
                    source
                        .as_ref()
                        .map(|s| {
                            fk_parts(
                                s,
                                target.as_ref(),
                                *cols_diff,
                                *ref_diff,
                                *on_delete_diff,
                                *on_update_diff,
                            )
                        })
                        .unwrap_or_default(),
                    &none,
                    muted_side,
                    &t,
                    cx,
                ),
                tokens_el(
                    &tgt_prefix,
                    target
                        .as_ref()
                        .map(|tg| {
                            fk_parts(
                                tg,
                                source.as_ref(),
                                *cols_diff,
                                *ref_diff,
                                *on_delete_diff,
                                *on_update_diff,
                            )
                        })
                        .unwrap_or_default(),
                    &none,
                    muted_side,
                    &t,
                    cx,
                ),
            ),
            ItemData::Check { source, target } => (
                tokens_el(
                    &src_prefix,
                    source
                        .as_ref()
                        .map(|c| vec![(c.expression.clone(), target.is_some() && it.is_diff())])
                        .unwrap_or_default(),
                    &none,
                    muted_side,
                    &t,
                    cx,
                ),
                tokens_el(
                    &tgt_prefix,
                    target
                        .as_ref()
                        .map(|c| vec![(c.expression.clone(), source.is_some() && it.is_diff())])
                        .unwrap_or_default(),
                    &none,
                    muted_side,
                    &t,
                    cx,
                ),
            ),
        };
        // Unsupported items show only the muted reason, never a risk warning too.
        let risk_note = if unsup.is_none() {
            it.risk.map(|r| (r.warning_text(), is_data_loss(r)))
        } else {
            None
        };
        let me = cx.entity();
        let chk_el = div()
            .id(SharedString::from(format!("cmp-ichk-wrap-{}", it.key)))
            .w(px(GRID_CHK_W))
            .h(px(CELL_LH))
            .flex_none()
            .flex()
            .items_center()
            .test_support()
            .child(if selectable {
                toggle::checkbox(SharedString::from(format!("cmp-ichk-{}", it.key)))
                    .checked(checked)
                    .on_change(move |_, _, cx| {
                        me.update(cx, |p, cx| p.toggle_item(&key_chk, cx));
                    })
                    .into_any_element()
            } else {
                div().into_any_element()
            });
        let mark_wrap = div()
            .id(SharedString::from(format!("cmp-imark-wrap-{}", it.key)))
            .w(px(GRID_MARK_W))
            .h(px(CELL_LH))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .test_support()
            .child(mark_el(it.status, &t, cx));

        let name_cell = div()
            .id(SharedString::from(format!("cmp-iname-{}", it.key)))
            .h(px(CELL_LH))
            .line_height(px(CELL_LH))
            .flex()
            .items_center()
            .overflow_hidden()
            .text_color(if it.status == DiffStatus::Same || muted_side {
                t.tx3
            } else {
                t.tx1
            })
            .tooltip(crate::shell::style::tip(it.name.clone()))
            .test_support()
            .child(bar_mono(it.name.clone(), TX_MONO, cx).min_w_0().truncate());

        let main_row: AnyElement = if stacked {
            v_flex()
                .w_full()
                .gap(px(S1))
                .child(
                    h_flex()
                        .w_full()
                        .gap(px(S4))
                        .items_start()
                        .child(chk_el)
                        .child(mark_wrap)
                        .child(name_cell.flex_1().min_w_0()),
                )
                .child(
                    v_flex()
                        .pl(px(GRID_CHK_W + GRID_MARK_W + S4 * 2.))
                        .gap(px(S1))
                        .child(
                            h_flex()
                                .gap(px(S3))
                                .items_start()
                                .child(
                                    div()
                                        .flex_none()
                                        .h(px(CELL_LH))
                                        .line_height(px(CELL_LH))
                                        .flex()
                                        .items_center()
                                        .text_color(t.tx3)
                                        .child(bar_text(
                                            t!("schema_compare.source").into_owned(),
                                            TX_XS,
                                            cx,
                                        )),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("cmp-isrc-{}", it.key)))
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .test_support()
                                        .child(src_el),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap(px(S3))
                                .items_start()
                                .child(
                                    div()
                                        .flex_none()
                                        .h(px(CELL_LH))
                                        .line_height(px(CELL_LH))
                                        .flex()
                                        .items_center()
                                        .text_color(t.tx3)
                                        .child(bar_text(
                                            t!("schema_compare.target").into_owned(),
                                            TX_XS,
                                            cx,
                                        )),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("cmp-itgt-{}", it.key)))
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .test_support()
                                        .child(tgt_el),
                                ),
                        ),
                )
                .into_any_element()
        } else {
            h_flex()
                .w_full()
                .gap(px(S4))
                .items_start()
                .child(chk_el)
                .child(mark_wrap)
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(S4))
                        .items_start()
                        .child(
                            name_cell
                                .w(relative(0.28))
                                .flex_none()
                                .min_w(px(88.))
                                .pr(px(S2)),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("cmp-isrc-{}", it.key)))
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .test_support()
                                .child(src_el),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("cmp-itgt-{}", it.key)))
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .test_support()
                                .child(tgt_el),
                        ),
                )
                .into_any_element()
        };

        v_flex()
            .id(SharedString::from(format!("cmp-irow-{}", it.key)))
            .w_full()
            .px(px(S5))
            .py(px(7.))
            .gap(px(3.))
            .border_b_1()
            .border_color(t.ln)
            .when(!plain, |d| {
                d.when_some(status_bg(it.status, &t), |d, bg| d.bg(bg))
            })
            .hover(|s| s.bg(t.hv))
            .when(it.status == DiffStatus::Same, |d| d.text_color(t.tx3))
            .child(main_row)
            .when_some(risk_note, |d, (msg, danger)| {
                let icon_col = if danger { t.red_text } else { t.yel_text };
                let text_col = if danger { t.red_text } else { t.tx3 };
                d.child(
                    h_flex()
                        .pl(px(GRID_CHK_W + GRID_MARK_W + S4 * 2.))
                        .gap(px(S2))
                        .items_center()
                        .child(
                            crate::shell::icons::icon("warn")
                                .size(px(13.))
                                .flex_none()
                                .text_color(icon_col),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(text_rem(TX_XS))
                                .text_color(text_col)
                                .whitespace_normal()
                                .child(msg),
                        ),
                )
            })
            .when_some(unsup, |d, u| {
                d.child(
                    div()
                        .pl(px(GRID_CHK_W + GRID_MARK_W + S4 * 2.))
                        .text_size(text_rem(TX_XS))
                        .text_color(t.tx3)
                        .whitespace_normal()
                        .child(u),
                )
            })
            .test_support()
            .into_any_element()
    }

    fn render_detail(
        &self,
        cmp: &SchemaCompare,
        stacked: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let Some(tb) = self
            .current_table
            .as_deref()
            .and_then(|n| cmp.table(n))
            .or_else(|| cmp.tables.first())
        else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(t.tx3)
                .child(t!("schema_compare.no_match").into_owned())
                .into_any_element();
        };

        let subtitle = match tb.status {
            DiffStatus::OnlySource => t!("schema_compare.desc_missing").into_owned(),
            DiffStatus::OnlyTarget => t!("schema_compare.desc_extra").into_owned(),
            DiffStatus::Changed => {
                t!("schema_compare.desc_diff", n = tb.diff_count().to_string()).into_owned()
            }
            DiffStatus::Same => t!("schema_compare.desc_same").into_owned(),
        };
        let src_name = self
            .source
            .as_ref()
            .map(|s| self.side_label(s))
            .unwrap_or_default();
        let tgt_name = self
            .target
            .as_ref()
            .map(|s| self.side_label(s))
            .unwrap_or_default();

        let sections: [(ItemSection, &str); 4] = [
            (ItemSection::Column, "schema_compare.sec_columns"),
            (ItemSection::Index, "schema_compare.sec_indexes"),
            (ItemSection::ForeignKey, "schema_compare.sec_fks"),
            (ItemSection::Check, "schema_compare.sec_checks"),
        ];
        let mut body: Vec<AnyElement> = Vec::new();
        let mut all_warnings = tb.warnings.clone();
        if tb.status == DiffStatus::OnlySource
            && let Some(d) = self.target_dialect()
        {
            all_warnings.extend(schema_sync::missing_table_notes(d, tb));
        }
        for w in &all_warnings {
            body.push(
                h_flex()
                    .mx(px(S5))
                    .mt(px(S3))
                    .px(px(S4))
                    .py(px(S3))
                    .gap(px(S3))
                    .items_center()
                    .rounded(px(R_CONTROL))
                    .bg(t.yel.opacity(0.12))
                    .child(
                        crate::shell::icons::icon("warn")
                            .size(px(14.))
                            .text_color(t.yel_text),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(text_rem(TX_XS))
                            .text_color(t.yel_text)
                            .whitespace_normal()
                            .child(w.clone()),
                    )
                    .into_any_element(),
            );
        }
        for (sec, key) in sections {
            let skipped = tb.skipped_sections.contains(&sec);
            let items: Vec<&DiffItem> = tb
                .items
                .iter()
                .filter(|i| {
                    i.section == sec
                        && (tb.status != DiffStatus::Changed || self.show_same_items || i.is_diff())
                })
                .collect();
            if items.is_empty() && !skipped {
                continue;
            }
            body.push(
                div()
                    .px(px(S5))
                    .pt(px(14.))
                    .pb(px(5.))
                    .text_size(text_rem(TX_XS))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(t.tx3)
                    .child(t!(key).into_owned())
                    .into_any_element(),
            );
            if skipped {
                body.push(
                    div()
                        .px(px(S5))
                        .py(px(S2))
                        .text_size(text_rem(TX_XS))
                        .text_color(t.tx3)
                        .child(t!("schema_compare.section_skipped").into_owned())
                        .into_any_element(),
                );
            } else {
                for it in items {
                    body.push(self.render_item_row(tb, it, stacked, cx));
                }
            }
        }

        let me = cx.entity();
        let col_head = (!stacked).then(|| {
            h_flex()
                .flex_none()
                .h(px(ROW_H))
                .px(px(S5))
                .gap(px(S4))
                .items_center()
                .border_b_1()
                .border_color(t.ln)
                .bg(t.main)
                .text_color(t.tx3)
                .child(div().w(px(GRID_CHK_W)).flex_none())
                .child(div().w(px(GRID_MARK_W)).flex_none())
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(S4))
                        .items_center()
                        .child(
                            div()
                                .w(relative(0.28))
                                .flex_none()
                                .min_w(px(88.))
                                .pr(px(S2))
                                .child(bar_text(
                                    t!("schema_compare.col_name").into_owned(),
                                    TX_XS,
                                    cx,
                                )),
                        )
                        .child(
                            div().flex_1().min_w_0().truncate().child(
                                bar_text(
                                    t!("schema_compare.col_src", label = src_name).into_owned(),
                                    TX_XS,
                                    cx,
                                )
                                .min_w_0()
                                .truncate(),
                            ),
                        )
                        .child(
                            div().flex_1().min_w_0().truncate().child(
                                bar_text(
                                    t!("schema_compare.col_tgt", label = tgt_name).into_owned(),
                                    TX_XS,
                                    cx,
                                )
                                .min_w_0()
                                .truncate(),
                            ),
                        ),
                )
        });

        v_flex()
            .id("cmp-detail")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .test_support()
            .child(
                h_flex()
                    .id("cmp-table-head")
                    .flex_none()
                    .h(px(H_TAB))
                    .px(px(S5))
                    .gap(px(S4))
                    .items_center()
                    .border_b_1()
                    .border_color(t.ln)
                    .test_support()
                    .child(mark_el(tb.status, &t, cx))
                    .child(
                        div()
                            .id("cmp-table-name")
                            .flex_shrink_1()
                            .min_w(px(64.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.tx1)
                            .tooltip(crate::shell::style::tip(tb.name.clone()))
                            .child(bar_text(tb.name.clone(), TX_BASE, cx).min_w_0().truncate()),
                    )
                    .when(!stacked, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .text_color(t.tx3)
                                .child(bar_text(subtitle, TX_XS, cx)),
                        )
                    })
                    .child(div().flex_1().min_w(px(S2)))
                    .when(tb.status == DiffStatus::Changed, |d| {
                        d.child(
                            toggle::checkbox("cmp-show-same")
                                .label(t!("schema_compare.show_same").to_string())
                                .checked(self.show_same_items)
                                .on_change(move |next, _, cx| {
                                    me.update(cx, |p, cx| {
                                        p.show_same_items = *next;
                                        cx.notify();
                                    });
                                }),
                        )
                    })
                    .child({
                        let e_t = cx.entity();
                        let e_p = cx.entity();
                        seg(
                            vec![
                                SegItem::new(
                                    "cmp-view-tinted",
                                    t!("schema_compare.view_tinted").into_owned(),
                                    !self.plain_mode,
                                    Rc::new(move |_, _, cx| {
                                        e_t.update(cx, |p, cx| p.set_plain_mode(false, cx));
                                    }),
                                ),
                                SegItem::new(
                                    "cmp-view-plain",
                                    t!("schema_compare.view_plain").into_owned(),
                                    self.plain_mode,
                                    Rc::new(move |_, _, cx| {
                                        e_p.update(cx, |p, cx| p.set_plain_mode(true, cx));
                                    }),
                                ),
                            ],
                            cx,
                        )
                    }),
            )
            .children(col_head)
            .child(
                div()
                    .id("cmp-grid")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.grid_scroll)
                    .pb(px(S5))
                    .child(v_flex().children(body)),
            )
            .into_any_element()
    }

    fn render_sql_preview(&self, plan: &SyncPlan, cx: &App) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let mut lines: Vec<AnyElement> = Vec::new();
        if !plan.can_sync {
            lines.push(
                div()
                    .text_color(t.yel_text)
                    .whitespace_normal()
                    .child(plan.blocked_reason.clone().unwrap_or_default())
                    .into_any_element(),
            );
        } else {
            for (i, line) in self.cached_sql.iter().enumerate() {
                match line {
                    CachedSqlLine::Comment(s) => {
                        let mut d = div().text_color(t.tx3).child(s.clone());
                        if i == 1 {
                            d = d.pb(px(S3));
                        }
                        lines.push(d.into_any_element());
                    }
                    CachedSqlLine::Warning { text, danger } => {
                        lines.push(
                            div()
                                .text_color(if *danger { t.red_text } else { t.yel_text })
                                .whitespace_normal()
                                .child(text.clone())
                                .into_any_element(),
                        );
                    }
                    CachedSqlLine::Sql { text, runs } => {
                        lines.push(
                            div()
                                .text_color(t.tx)
                                .whitespace_normal()
                                .child(StyledText::new(text.clone()).with_highlights(runs.clone()))
                                .into_any_element(),
                        );
                    }
                }
            }
        }
        div()
            .id("cmp-sql-pane")
            .flex_none()
            .h(px(SQL_H))
            .w_full()
            .border_t_1()
            .border_color(t.ln)
            .bg(t.main)
            .overflow_y_scroll()
            .track_scroll(&self.sql_scroll)
            .p(px(S5))
            .font_family(crate::shell::theme::ui_mono(cx))
            .text_size(text_rem(TX_MONO))
            .line_height(px(20.))
            .test_support()
            .child(v_flex().children(lines))
            .into_any_element()
    }

    fn render_footer(&self, plan: &SyncPlan, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let tgt = self
            .target
            .as_ref()
            .map(|s| self.side_label(s))
            .unwrap_or_default();
        let warn_n = plan.warning_count();
        let summary_el: AnyElement = if !plan.can_sync {
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(t.yel_text)
                .child(
                    bar_text(plan.blocked_reason.clone().unwrap_or_default(), TX_SM, cx)
                        .min_w_0()
                        .truncate(),
                )
                .into_any_element()
        } else if plan.statements.is_empty() {
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(t.tx2)
                .child(
                    bar_text(t!("schema_compare.select_hint").into_owned(), TX_SM, cx)
                        .min_w_0()
                        .truncate(),
                )
                .into_any_element()
        } else {
            h_flex()
                .flex_1()
                .min_w_0()
                .gap(px(S2))
                .items_center()
                .child(
                    div().min_w_0().truncate().text_color(t.tx2).child(
                        bar_text(
                            t!(
                                "schema_compare.footer_summary",
                                n = plan.statements.len().to_string(),
                                target = tgt
                            )
                            .into_owned(),
                            TX_SM,
                            cx,
                        )
                        .min_w_0()
                        .truncate(),
                    ),
                )
                .when(warn_n > 0, |d| {
                    d.child(div().flex_none().text_color(t.red_text).child(bar_text(
                        t!("schema_compare.footer_risky", n = warn_n.to_string()).into_owned(),
                        TX_SM,
                        cx,
                    )))
                })
                .into_any_element()
        };

        let can_open = plan.can_sync && !plan.statements.is_empty();
        h_flex()
            .id("cmp-footer")
            .flex_none()
            .h(px(FOOTER_H))
            .px(px(S5))
            .gap(px(S4))
            .items_center()
            .border_t_1()
            .border_color(t.ln)
            .bg(t.main)
            .test_support()
            .child(summary_el)
            .child(
                btn::secondary("cmp-toggle-sql")
                    .label(
                        if self.show_sql {
                            t!("schema_compare.hide_sql")
                        } else {
                            t!("schema_compare.preview_sql")
                        }
                        .to_string(),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_sql = !this.show_sql;
                        cx.notify();
                    })),
            )
            .child(
                btn::primary("cmp-open-sql")
                    .disabled(!can_open)
                    .label(t!("schema_compare.open_query").to_string())
                    .on_click(cx.listener(|this, _, _, cx| this.open_sql(cx))),
            )
            .into_any_element()
    }
}

impl Render for ComparePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = crate::shell::theme::tokens(cx);
        self.ensure_plan();
        if self.show_sql {
            self.ensure_sql_highlights(t.dark);
        }
        let vw = f32::from(window.viewport_size().width);
        let narrow = vw < 980.0;
        let list_w = if narrow { LIST_W_NARROW } else { LIST_W };
        let stacked = narrow;
        let body: AnyElement = if let Some(err) = &self.error {
            v_flex()
                .id("cmp-error")
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .gap(px(S4))
                .p(px(S7))
                .test_support()
                .child(
                    crate::shell::icons::icon("warn")
                        .size(px(24.))
                        .text_color(t.red_text),
                )
                .child(
                    div()
                        .text_size(text_rem(TX_SM))
                        .text_color(t.red_text)
                        .whitespace_normal()
                        .text_center()
                        .max_w(px(460.))
                        .child(err.clone()),
                )
                .child(
                    btn::secondary("cmp-retry")
                        .label(t!("schema_compare.refresh").to_string())
                        .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                )
                .into_any_element()
        } else if let Some(cmp) = self.current_result() {
            let plan = &self.cached_plan;
            v_flex()
                .flex_1()
                .min_h_0()
                .children(cmp.warnings.iter().map(|w| {
                    h_flex()
                        .flex_none()
                        .px(px(S5))
                        .py(px(S2))
                        .gap(px(S3))
                        .items_center()
                        .border_b_1()
                        .border_color(t.ln)
                        .bg(t.yel.opacity(0.10))
                        .child(
                            crate::shell::icons::icon("warn")
                                .size(px(13.))
                                .text_color(t.yel_text),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(text_rem(TX_XS))
                                .text_color(t.yel_text)
                                .whitespace_normal()
                                .child(w.clone()),
                        )
                }))
                .child(
                    h_flex()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .child(self.render_left_list(cmp, list_w, cx))
                        .child(self.render_detail(cmp, stacked, cx)),
                )
                .when(self.show_sql, |d| {
                    d.child(self.render_sql_preview(plan, cx))
                })
                .child(self.render_footer(plan, cx))
                .into_any_element()
        } else {
            self.render_empty_state(cx)
        };

        v_flex()
            .id("schema-compare-page")
            .relative()
            .size_full()
            .min_h_0()
            .key_context("SchemaCompare")
            .track_focus(&self.focus)
            .when(self.picker.is_some(), |d| {
                d.on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                    if e.keystroke.key == "escape" {
                        this.picker = None;
                        cx.notify();
                        cx.stop_propagation();
                    }
                }))
            })
            .when(self.loading, |d| d.child(self.render_loading_bar(cx)))
            .child(body)
            .when_some(self.picker, |d, side| d.child(self.render_picker(side, cx)))
            .test_support()
    }
}
