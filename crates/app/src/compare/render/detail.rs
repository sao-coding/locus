//! Differences of the selected table.

use super::*;

impl ComparePage {
    pub(super) fn render_detail(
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

        let title = h_flex()
            .flex_1()
            .min_w_0()
            .gap(px(S4))
            .items_center()
            .child(mark_el(tb.status, &t, cx))
            .child(
                div()
                    .id("cmp-table-name")
                    .test_support()
                    .flex_shrink_1()
                    .min_w_0()
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.tx1)
                    .tooltip(crate::shell::style::tip(tb.name.clone()))
                    .child(bar_text(tb.name.clone(), TX_BASE, cx).min_w_0().truncate()),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(t.tx3)
                    .child(bar_text(subtitle, TX_XS, cx)),
            );
        let controls = h_flex()
            .flex_none()
            .max_w_full()
            .gap(px(S4))
            .items_center()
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
                let modes = seg(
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
                );
                div().id("cmp-view").min_w_0().test_support().child(modes)
            });
        // One line where both fit; a narrow page gives the name a line of its own.
        let head = if stacked {
            v_flex().py(px(S3)).gap(px(S3))
        } else {
            h_flex().h(px(H_TAB)).gap(px(S4)).items_center()
        };

        v_flex()
            .id("cmp-detail")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .test_support()
            .child(
                head.id("cmp-table-head")
                    .flex_none()
                    .px(px(S5))
                    .border_b_1()
                    .border_color(t.ln)
                    .test_support()
                    .child(title.when(stacked, |d| d.flex_none()))
                    .child(controls),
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
}
