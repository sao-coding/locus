//! Rendering for the "Compare structure" page tab.

mod cells;
mod detail;
mod list;
mod picker;
mod row;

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
