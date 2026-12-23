//! Title bar (36 px): sidebar toggle, logo, Space chip, "Space — tab title",
//! window caption buttons (drawn by the component's `TitleBar`).
use super::*;

impl Locus {
    pub(crate) fn render_title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = crate::shell::theme::tokens(cx);
        let s = self.space();
        let col = s.accent(cx);
        let tab = self.active_tab(cx).read(cx).display_title(cx);
        let title = if self.viewer {
            tab
        } else {
            format!("{} — {}", s.name, tab)
        };
        let mut chip_bg = col;
        chip_bg.a = 0.14;
        TitleBar::new()
            .h(px(scale::H_TITLEBAR))
            .pl(px(scale::S4))
            .bg(gpui_kit::transparent_black())
            .border_b_0()
            // The kit's close button on Linux; without this it closes the window without asking.
            .on_close_window(cx.listener(|this, _, window, cx| this.close_window(window, cx)))
            .child(
                h_flex()
                    .gap(px(scale::S4))
                    .items_center()
                    .min_w_0()
                    .child(crate::shell::icons::mark(16.))
                    // A pop-out window shows the table or diagram, not a Space.
                    .when(!self.viewer, |h| h.child(self.space_chip(col, chip_bg, cx)))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(scale::text_rem(scale::TX_BASE))
                            .text_color(t.tx2)
                            .child(title),
                    ),
            )
    }
}

impl Locus {
    /// The Space chip: click for the list of Spaces (switch, new, options).
    fn space_chip(&self, col: Hsla, chip_bg: Hsla, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity().downgrade();
        let spaces: Vec<(usize, String, Option<String>, Hsla)> = self
            .spaces
            .iter()
            .enumerate()
            .map(|(i, s)| (i, s.name.clone(), s.icon.clone(), s.accent(cx)))
            .collect();
        let active = self.active_space;
        let icon = crate::shell::space_popover::space_icon(self.space().icon.as_deref());
        let mut button = btn::ghost("space-chip").compact();
        if let Some(i) = icon {
            button = button.icon(Icon::new(i).text_color(col));
        }
        let button = button
            .bg(chip_bg)
            .text_color(col)
            .label(self.space().name.clone())
            .tooltip(t!("space.menu").to_string())
            .dropdown_menu(move |mut menu, _, cx| {
                use crate::ui::menu::Lead;
                let t = crate::shell::theme::tokens(cx);
                use crate::shell::keymap::{menu_key, space_keys};
                for (i, name, key, c) in spaces.iter().cloned() {
                    let keys = space_keys(i, cx);
                    let keys = keys.split(" / ").next().filter(|k| !k.is_empty());
                    let me = me.clone();
                    let lead = match crate::shell::space_popover::space_icon(key.as_deref()) {
                        Some(n) => Lead::Icon(Icon::new(n), c),
                        None => Lead::Dot(c),
                    };
                    menu = menu.item(
                        crate::ui::menu::choice(name, lead, i == active, move |window, cx| {
                            let _ = me.update(cx, |this, cx| this.switch_space(i, window, cx));
                        })
                        .kbd(keys.map(str::to_string)),
                    );
                }
                let (m0, m1, m2) = (me.clone(), me.clone(), me.clone());
                menu.separator()
                    .item(
                        crate::ui::menu::lead_item(
                            t!("space.find").into_owned(),
                            Lead::Icon(crate::shell::icons::icon("search"), t.tx2),
                            move |window, cx| {
                                let _ =
                                    m0.update(cx, |this, cx| this.open_space_search(window, cx));
                            },
                        )
                        .kbd(menu_key(Shortcut::FindSpace, cx)),
                    )
                    .item(crate::ui::menu::lead_item(
                        t!("space.new").into_owned(),
                        Lead::Icon(crate::shell::icons::icon("plus"), t.tx2),
                        move |window, cx| {
                            let _ = m1.update(cx, |this, cx| this.new_space(window, cx));
                        },
                    ))
                    .item(crate::ui::menu::lead_item(
                        t!("space.menu").into_owned(),
                        Lead::Icon(crate::shell::icons::icon("gear"), t.tx2),
                        move |window, cx| {
                            let at = window.mouse_position();
                            let _ = m2.update(cx, |this, cx| {
                                this.open_space_popover(this.active_space, at, window, cx)
                            });
                        },
                    ))
            });
        div().flex_none().occlude().child(button)
    }
}

impl Locus {
    /// Show / hide the sidebar (Ctrl+B). Lives in each page header and stays put, so the
    /// same button that hides the sidebar brings it back.
    pub(crate) fn sidebar_toggle(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.viewer {
            // A pop-out window has no sidebar to bring back.
            return div().into_any_element();
        }
        let on = self.sidebar != SidebarMode::Hidden;
        btn::icon("toggle-sidebar", crate::shell::icons::icon("sidebar"))
            .selected(on)
            .tooltip(keymap::with_key(
                t!("shell.toggle_sidebar"),
                Shortcut::ToggleSidebar,
                cx,
            ))
            .on_click(cx.listener(|this, _, _, cx| {
                let m = if this.sidebar == SidebarMode::Hidden {
                    SidebarMode::Full
                } else {
                    SidebarMode::Hidden
                };
                this.set_sidebar_mode(m, cx);
            }))
            .into_any_element()
    }
}
