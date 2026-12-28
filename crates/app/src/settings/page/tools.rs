//! Settings › Toolbar: the buttons beside Run, in their order, and those that can be added.
use super::*;
use crate::shell::keymap::first_key;
use crate::shell::toolbar::{self, MAX_TOOLS, TOOLS, Tool};

impl SettingsPage {
    /// The chosen buttons as a list, the others below it.
    pub(super) fn tools_editor(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let on = toolbar::chosen(&self.s);
        let full = on.len() >= MAX_TOOLS;
        let last = on.len().saturating_sub(1);
        let rows: Vec<_> = on
            .iter()
            .enumerate()
            .map(|(i, tool)| self.tool_row(i, i == last, tool, cx))
            .collect();
        let frame = |id: &'static str| {
            v_flex()
                .id(id)
                .w_full()
                .rounded(px(R_SURFACE))
                .border_1()
                .border_color(t.ln)
                .test_support()
        };
        let list = frame("tools-on").children(rows).when(on.is_empty(), |d| {
            d.child(
                div()
                    .px(px(S5))
                    .py(px(S4))
                    .text_color(t.tx3)
                    .child(t!("tools.none").into_owned()),
            )
        });
        let others: Vec<_> = TOOLS
            .iter()
            .filter(|x| on.iter().all(|o| o.name != x.name))
            .enumerate()
            .map(|(i, tool)| {
                let name = tool.name;
                let add =
                    btn::icon(
                        SharedString::from(format!("tool-add-{name}")),
                        crate::shell::icons::icon("plus"),
                    )
                    .compact()
                    .disabled(full)
                    .tooltip(t!("tools.put").into_owned())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change(|s| toolbar::toggle(s, name), cx)
                    }));
                Self::tool_line(i, tool, add, cx)
            })
            .collect();
        let head = if full {
            t!("tools.full", n = MAX_TOOLS.to_string())
        } else {
            t!("tools.add")
        };
        v_flex()
            .w_full()
            .gap(px(S5))
            .child(list)
            .child(
                v_flex()
                    .gap(px(S4))
                    .child(
                        div()
                            .text_size(text_rem(TX_SM))
                            .text_color(t.tx3)
                            .child(head.into_owned()),
                    )
                    .child(frame("tools-off").children(others)),
            )
            .into_any_element()
    }

    fn tool_row(
        &self,
        i: usize,
        last: bool,
        tool: &'static Tool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = tool.name;
        let mv = |id: &str, icon: &'static str, tip: String, off: bool, to: usize| {
            btn::icon(
                SharedString::from(format!("tool-{id}-{name}")),
                crate::shell::icons::icon(icon),
            )
            .compact()
            .disabled(off)
            .tooltip(tip)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.change(|s| toolbar::change(s, |v| v.swap(i, to)), cx)
            }))
        };
        let up = mv(
            "up",
            "chevron-up",
            t!("tools.up").into_owned(),
            i == 0,
            i.saturating_sub(1),
        );
        let down = mv(
            "down",
            "chevron-down",
            t!("tools.down").into_owned(),
            last,
            i + 1,
        );
        let cut = btn::icon(
            SharedString::from(format!("tool-cut-{name}")),
            crate::shell::icons::icon("x"),
        )
        .compact()
        .tooltip(t!("tools.remove").into_owned())
        .on_click(cx.listener(move |this, _, _, cx| this.change(|s| toolbar::toggle(s, name), cx)));
        let buttons = h_flex().gap(px(S1)).child(up).child(down).child(cut);
        Self::tool_line(i, tool, buttons, cx)
    }

    /// Icon, name and key of a button, and what can be done with it.
    fn tool_line(i: usize, tool: &Tool, buttons: impl IntoElement, cx: &App) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        h_flex()
            .id(SharedString::from(format!("tool-row-{}", tool.name)))
            .w_full()
            .h(px(H_ROW))
            .pl(px(S5))
            .pr(px(S3))
            .gap(px(S4))
            .items_center()
            .when(i > 0, |d| d.border_t_1().border_color(t.ln))
            .child(
                crate::shell::icons::icon(tool.icon)
                    .flex_none()
                    .size(px(14.))
                    .text_color(t.tx2),
            )
            .child(div().flex_1().min_w_0().truncate().child(tool.label()))
            .child(
                div()
                    .flex_none()
                    .font_family(crate::shell::theme::ui_mono(cx))
                    .text_size(text_rem(TX_MONO))
                    .text_color(t.tx4)
                    .child(first_key(tool.cmd, cx)),
            )
            .child(div().flex_none().child(buttons))
            .test_support()
            .into_any_element()
    }
}
