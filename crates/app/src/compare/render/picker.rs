//! Connection and schema picker of one side.

use super::*;

impl ComparePage {
    pub(super) fn render_picker(&self, side: PickerSide, cx: &mut Context<Self>) -> AnyElement {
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
}
