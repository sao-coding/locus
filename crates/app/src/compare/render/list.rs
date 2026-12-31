//! Table list on the left.

use super::*;

#[derive(Clone)]
enum ListRow {
    Group(String),
    Table(String),
}

impl ComparePage {
    pub(super) fn render_left_list(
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
}
