//! The rail's buttons: one per registered side panel (see `crate::panels`), then History and
//! Settings, which open as tabs. Beside the panel they stand in a column at the window's
//! right (W_RAIL, always visible); with the panel on the left, in a row on top of it.
use super::*;
use crate::panels::PANELS;

impl Locus {
    pub(crate) fn set_right_panel(&mut self, p: Option<RightPanel>, cx: &mut Context<Self>) {
        if self.page_window {
            return self.in_main(None, cx, move |m, _, cx| m.set_right_panel(p, cx));
        }
        self.right_panel = p;
        self.schedule_save(cx);
        cx.notify();
    }

    pub(crate) fn toggle_right_panel(&mut self, p: RightPanel, cx: &mut Context<Self>) {
        let next = if self.right_panel == Some(p) {
            None
        } else {
            Some(p)
        };
        self.set_right_panel(next, cx);
    }

    /// The buttons that open something, and Settings, which stands apart from them.
    fn rail_buttons(&self, cx: &mut Context<Self>) -> (Vec<AnyElement>, AnyElement) {
        let rp = self.right_panel;
        let page = self.active_tab(cx).read(cx).pageslot.kind;
        let (on_history, on_settings) = (
            page == Some(locus_core::workspace::spaces::TabPage::History),
            page == Some(locus_core::workspace::spaces::TabPage::Settings),
        );
        let panel_buttons = PANELS.iter().map(|spec| {
            let panel = spec.panel;
            btn::icon(spec.rail_id, crate::shell::icons::icon(spec.icon))
                .selected(rp == Some(panel))
                .tooltip(keymap::with_key(
                    t!(spec.tip),
                    match panel {
                        RightPanel::Git => Shortcut::ToggleGit,
                        _ => Shortcut::ToggleSchema,
                    },
                    cx,
                ))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_right_panel(panel, cx)))
                .into_any_element()
        });
        let mut open: Vec<AnyElement> = panel_buttons.collect();
        let history = btn::icon("rail-history", crate::shell::icons::icon("history"))
            .selected(on_history)
            .tooltip(keymap::with_key(
                t!("shell.rail_history"),
                Shortcut::History,
                cx,
            ))
            .on_click(cx.listener(|this, _, window, cx| this.open_history(window, cx)));
        open.push(history.into_any_element());
        let settings = btn::icon("rail-settings", crate::shell::icons::icon("gear"))
            .selected(on_settings)
            .tooltip(keymap::with_key(
                t!("shell.settings"),
                Shortcut::Settings,
                cx,
            ))
            .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx)));
        (open, settings.into_any_element())
    }

    pub(crate) fn render_rail(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let (open, settings) = self.rail_buttons(cx);
        v_flex()
            .id("rail")
            .bg(crate::shell::style::panel_bg(self.space().look(), cx))
            .flex_none()
            .w(px(scale::W_RAIL))
            .h_full()
            .py(px(scale::S4))
            .gap(px(scale::S2))
            .items_center()
            .border_l_1()
            .border_color(t.ln)
            .children(open)
            .child(div().flex_1())
            .child(settings)
            .test_support()
            .into_any_element()
    }

    /// The rail laid flat, on top of a panel in the left area: as high as the card's header
    /// beside it, so its buttons line up with the header's.
    pub(crate) fn render_rail_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let (open, settings) = self.rail_buttons(cx);
        h_flex()
            .id("rail")
            .flex_none()
            .w_full()
            .h(px(scale::H_TAB))
            .px(px(scale::S4))
            .gap(px(scale::S2))
            .items_center()
            .children(open)
            .child(div().flex_1())
            .child(settings)
            .test_support()
            .into_any_element()
    }
}
