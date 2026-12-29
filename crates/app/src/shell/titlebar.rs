//! Title bar (40 px): logo, Space chip, room to drag the window, the search button in the
//! window's middle and the caption buttons. A page window shows its tab's name instead of
//! the chip and the search.
use super::*;
use gpui_kit::Decorations;
use gpui_kit::WindowControlArea;
use gpui_kit::WindowControls;
use gpui_kit::component::InteractiveElementExt as _;

/// Below this window width the search button is the short one.
const NARROW_W: f32 = 1000.0;
const SEARCH_W: (f32, f32) = (360.0, 240.0);
/// A caption button's click area; the last one is wider by the gap to the window's edge.
const CAPTION_W: f32 = 42.0;
/// What the hover fill keeps from the window's edge.
pub(crate) const CAPTION_EDGE: f32 = 6.0;
/// The fill under a hovered or pressed caption button.
const CAPTION_FACE: (f32, f32) = (40.0, scale::H_CONTROL);
/// Windows' own red for closing a window: not a colour of the theme.
const CLOSE_RED: u32 = 0xc42b1c;
const CLOSE_RED_PRESSED: u32 = 0xa82418;
/// Room left of the logo for the traffic lights, as the kit's title bar has it.
const MAC_LEFT: f32 = 80.0;
/// What stays free to drag between the chip and the search button.
const DRAG_MIN: f32 = 24.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Caption {
    Minimize,
    Maximize,
    Restore,
    Close,
}

impl Caption {
    fn id(self) -> &'static str {
        match self {
            Self::Minimize => "win-minimize",
            Self::Maximize => "win-maximize",
            Self::Restore => "win-restore",
            Self::Close => "win-close",
        }
    }

    fn face_id(self) -> &'static str {
        match self {
            Self::Minimize => "win-minimize-face",
            Self::Maximize => "win-maximize-face",
            Self::Restore => "win-restore-face",
            Self::Close => "win-close-face",
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Self::Minimize => "app/window-minimize.svg",
            Self::Maximize => "app/window-maximize.svg",
            Self::Restore => "app/window-restore.svg",
            Self::Close => "app/window-close.svg",
        }
    }

    /// What Windows is told is under the mouse. It acts on these itself: snap layouts over
    /// Maximize, the clicks, the system menu.
    pub(crate) fn area(self) -> WindowControlArea {
        match self {
            Self::Minimize => WindowControlArea::Min,
            Self::Maximize | Self::Restore => WindowControlArea::Max,
            Self::Close => WindowControlArea::Close,
        }
    }
}

/// The buttons to draw, left to right. None where the system draws them (macOS, or a Linux
/// window with server-side decorations); a Linux compositor may offer only some.
pub(crate) fn captions(
    system_draws: bool,
    offered: WindowControls,
    maximized: bool,
) -> Vec<Caption> {
    if system_draws {
        return Vec::new();
    }
    let mut out = Vec::new();
    if offered.minimize {
        out.push(Caption::Minimize);
    }
    if offered.maximize {
        out.push(if maximized {
            Caption::Restore
        } else {
            Caption::Maximize
        });
    }
    out.push(Caption::Close);
    out
}

struct Dragging(bool);

impl Locus {
    pub(crate) fn render_title_bar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = crate::shell::theme::tokens(cx);
        let width = f32::from(windows::frame(window).size.width);
        let search_w = if width < NARROW_W {
            SEARCH_W.1
        } else {
            SEARCH_W.0
        };
        let left = if !cfg!(target_os = "macos") {
            scale::S4
        } else if window.is_fullscreen() {
            scale::S5
        } else {
            MAC_LEFT
        };
        let logo = div()
            .id("title-logo")
            .flex_none()
            .size(px(scale::H_CONTROL))
            .flex()
            .items_center()
            .justify_center()
            .child(crate::shell::icons::mark(16.))
            .test_support();
        let drag = self.drag_area(window, cx).child(logo);
        let drag = if self.page_window {
            // A page window shows one page, not a Space.
            let name = self.active_tab(cx).read(cx).display_title(cx);
            drag.child(
                div()
                    .id("title-name")
                    .min_w_0()
                    .child(
                        bar_text(name, scale::TX_BASE, cx)
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.tx1),
                    )
                    .test_support(),
            )
        } else {
            // The chip may not reach the search button.
            let before = left + scale::H_CONTROL + scale::S4;
            let max = ((width - search_w) / 2. - before - DRAG_MIN).max(80.);
            drag.child(self.space_chip(max, cx))
        };
        h_flex()
            .id("title-bar")
            .relative()
            .flex_none()
            .w_full()
            .h(px(scale::H_TITLEBAR))
            .pl(px(left))
            .items_center()
            .child(drag)
            .when(!self.page_window, |bar| {
                // Over the whole bar, so that it is centred on the window.
                bar.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(self.title_search(search_w, cx)),
                )
            })
            .child(self.caption_buttons(window, cx))
            .test_support()
    }

    /// The part of the bar that moves the window: everything that is not a button.
    fn drag_area(&self, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let state = window.use_keyed_state("title-drag", cx, |_, _| Dragging(false));
        let client = matches!(window.window_decorations(), Decorations::Client { .. });
        h_flex()
            .id("title-drag")
            .flex_1()
            .h_full()
            .min_w_0()
            .gap(px(scale::S4))
            .items_center()
            .whitespace_nowrap()
            // Windows moves, maximizes and opens the system menu here by itself.
            .window_control_area(WindowControlArea::Drag)
            .when(cfg!(target_os = "linux"), |d| {
                d.on_double_click(|_, window, _| window.zoom_window())
                    .when(client, |d| {
                        d.on_mouse_down(MouseButton::Right, |ev, window, _| {
                            window.show_window_menu(ev.position)
                        })
                    })
            })
            .when(cfg!(target_os = "macos"), |d| {
                d.on_double_click(|_, window, _| window.titlebar_double_click())
            })
            .on_mouse_down_out(window.listener_for(&state, |s, _, _, _| s.0 = false))
            .on_mouse_down(
                MouseButton::Left,
                window.listener_for(&state, |s, _, _, _| s.0 = true),
            )
            .on_mouse_up(
                MouseButton::Left,
                window.listener_for(&state, |s, _, _, _| s.0 = false),
            )
            .on_mouse_move(window.listener_for(&state, |s, _, window, _| {
                if s.0 {
                    s.0 = false;
                    window.start_window_move();
                }
            }))
    }

    /// "Search ... Ctrl K": opens the command palette.
    fn title_search(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = crate::shell::theme::tokens(cx);
        h_flex()
            .id("title-search")
            .occlude()
            .flex_none()
            .w(px(width))
            .h(px(scale::H_CONTROL))
            .px(px(scale::S4))
            .gap(px(scale::S4))
            .items_center()
            .rounded(px(scale::R_CONTROL))
            .bg(t.hv)
            .text_color(t.tx3)
            .cursor_pointer()
            .hover(|st| st.bg(t.on))
            .child(crate::shell::icons::icon("search").size(px(14.)))
            .child(
                bar_text(t!("shell.search").into_owned(), scale::TX_BASE, cx)
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            )
            .children(keymap::menu_key(Shortcut::Palette, cx).map(|k| kbd(k.replace('+', " "), cx)))
            .on_click(cx.listener(|this, _, window, cx| this.open_palette(window, cx)))
            .test_support()
    }

    /// Minimize, maximize / restore and close.
    fn caption_buttons(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let linux = cfg!(target_os = "linux");
        let system_draws = cfg!(target_os = "macos")
            || (linux && !matches!(window.window_decorations(), Decorations::Client { .. }));
        let list = captions(
            system_draws,
            window.window_controls(),
            window.is_maximized(),
        );
        let t = crate::shell::theme::tokens(cx);
        let active = window.is_window_active();
        let fg = if active { t.tx } else { t.tx4 };
        let last = list.len().saturating_sub(1);
        h_flex()
            .flex_none()
            .h_full()
            .children(list.into_iter().enumerate().map(|(i, c)| {
                let close = c == Caption::Close;
                let group = SharedString::from(c.id());
                let (hover, pressed): (Hsla, Hsla) = if close {
                    (rgb(CLOSE_RED).into(), rgb(CLOSE_RED_PRESSED).into())
                } else {
                    (t.on, t.hv)
                };
                let glyph = svg()
                    .path(c.glyph())
                    .flex_none()
                    .size(px(10.))
                    .text_color(fg)
                    .when(close, |s| {
                        s.group_hover(group.clone(), |s| s.text_color(white()))
                    });
                let face = div()
                    .id(c.face_id())
                    .flex_none()
                    .w(px(CAPTION_FACE.0))
                    .h(px(CAPTION_FACE.1))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(scale::R_CONTROL))
                    .group_hover(group.clone(), |s| s.bg(hover))
                    .group_active(group.clone(), |s| s.bg(pressed))
                    .child(glyph)
                    .test_support();
                // The click area is the whole cell, up to the window's corner.
                let edge = if i == last {
                    CAPTION_EDGE - (CAPTION_W - CAPTION_FACE.0) / 2.
                } else {
                    0.
                };
                div()
                    .id(c.id())
                    .group(group)
                    .occlude()
                    .flex_none()
                    .h_full()
                    .w(px(CAPTION_W + edge))
                    .pr(px(edge))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(cfg!(target_os = "windows"), |d| {
                        d.window_control_area(c.area())
                    })
                    // Linux leaves the clicks to us.
                    .when(linux, |d| {
                        d.on_mouse_down(MouseButton::Left, |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                cx.stop_propagation();
                                match c {
                                    Caption::Minimize => window.minimize_window(),
                                    Caption::Maximize | Caption::Restore => window.zoom_window(),
                                    // Asks about unsaved work first.
                                    Caption::Close => this.close_window(window, cx),
                                }
                            },
                        ))
                    })
                    .child(face)
                    .test_support()
            }))
    }

    /// The Space chip: click for the list of Spaces (switch, new, options).
    fn space_chip(&self, max_w: f32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let me = cx.entity().downgrade();
        let col = self.space().accent(cx);
        let mut chip_bg = col;
        chip_bg.a = 0.18;
        let spaces: Vec<(usize, String, Option<String>, Hsla)> = self
            .spaces
            .iter()
            .enumerate()
            .map(|(i, s)| (i, s.name.clone(), s.icon.clone(), s.accent(cx)))
            .collect();
        let active = self.active_space;
        let icon = crate::shell::space_popover::space_icon(self.space().icon.as_deref());
        let mut button = btn::ghost("space-chip").max_w(px(max_w));
        if let Some(i) = icon {
            button = button.icon(Icon::new(i).text_color(col));
        }
        let button = button
            .bg(chip_bg)
            .text_color(col)
            .child(
                bar_text(self.space().name.clone(), scale::TX_BASE, cx)
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD),
            )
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
        div()
            .flex_none()
            .max_w(px(max_w))
            .overflow_hidden()
            .occlude()
            .child(button)
    }
}

impl Locus {
    /// Show / hide the sidebar (Ctrl+B). Lives in each page header and stays put, so the
    /// same button that hides the sidebar brings it back.
    pub(crate) fn sidebar_toggle(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.page_window {
            // A page window has no sidebar to bring back.
            return None;
        }
        let on = self.sidebar != SidebarMode::Hidden;
        let button = btn::icon("toggle-sidebar", crate::shell::icons::icon("sidebar"))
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
            }));
        Some(button.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    fn offered(minimize: bool, maximize: bool) -> WindowControls {
        WindowControls {
            minimize,
            maximize,
            ..Default::default()
        }
    }

    #[test]
    fn the_buttons_follow_the_window_and_the_compositor() {
        use Caption::*;
        let all = offered(true, true);
        assert_eq!(captions(false, all, false), [Minimize, Maximize, Close]);
        assert_eq!(captions(false, all, true), [Minimize, Restore, Close]);
        // A tiling compositor.
        assert_eq!(captions(false, offered(false, false), false), [Close]);
        // macOS, and server-side decorations on Linux.
        assert_eq!(captions(true, all, false), []);
    }

    /// The same areas as the kit's title bar reports, which Windows acts on.
    #[test]
    fn each_button_reports_its_own_area_to_the_system() {
        assert_eq!(Caption::Minimize.area(), WindowControlArea::Min);
        assert_eq!(Caption::Maximize.area(), WindowControlArea::Max);
        assert_eq!(Caption::Restore.area(), WindowControlArea::Max);
        assert_eq!(Caption::Close.area(), WindowControlArea::Close);
    }
}
