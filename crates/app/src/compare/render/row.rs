//! One difference: checkbox, mark, name and both sides.

use super::cells::{item_parts, tokens_el};
use super::*;

impl ComparePage {
    pub(super) fn render_item_row(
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
        let (src_parts, tgt_parts) = item_parts(it);
        let src_el = tokens_el(
            &format!("cmp-tsrc-{}", it.key),
            src_parts,
            &none,
            muted_side,
            &t,
            cx,
        );
        let tgt_el = tokens_el(
            &format!("cmp-ttgt-{}", it.key),
            tgt_parts,
            &none,
            muted_side,
            &t,
            cx,
        );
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

        let value_cell = |id: String, el: AnyElement| {
            div()
                .id(SharedString::from(id))
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .test_support()
                .child(el)
        };
        let src_el = value_cell(format!("cmp-isrc-{}", it.key), src_el);
        let tgt_el = value_cell(format!("cmp-itgt-{}", it.key), tgt_el);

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
                                .child(src_el),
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
                                .child(tgt_el),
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
                        .child(src_el)
                        .child(tgt_el),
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
}
