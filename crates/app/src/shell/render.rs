use super::*;
use crate::shell::sides::Side;

impl Render for Locus {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(f) = self.first_frame.take() {
            window.on_next_frame(f);
        }
        let look = self.space().look();
        // The accent, popups and gutter are the app's once: the window used last wins, so
        // two windows on different Spaces do not repaint each other for ever. Set before
        // anything below reads a colour.
        if crate::shell::windows::is_front(cx.entity_id(), cx) {
            let c = look.primary();
            crate::shell::theme::set_accent((c.h, c.s), cx);
            crate::shell::style::set_space_look(look, cx);
        }
        let theme = cx.theme().clone();
        let t = crate::shell::theme::tokens(cx);
        crate::shell::bartext::measure(window, cx);
        self.sync_space_appearance(window, cx);
        let mut bg = window_bg(look, cx);
        // Three colours: two gradient halves (GPUI gradients have two stops), drawn under
        // everything as the first child.
        let bg_layers = (bg.len() > 1).then(|| {
            bg.drain(..).fold(v_flex().absolute().inset_0(), |v, b| {
                v.child(div().flex_1().w_full().bg(b))
            })
        });
        let root_bg = bg.pop();
        self.sync_objects(cx);
        self.probe_conns(cx);
        self.sync_pages(cx);
        self.assign_conn_hues(cx);
        self.unfold_new_front_tab(cx);
        self.follow_tabs_side(cx);
        self.frame_w = f32::from(windows::frame(window).size.width);
        let mut counter = 0;
        let work = if self.space().zoomed() {
            // Maximised: only the focused pane, with the same header (restore button).
            self.render_pane(self.space().focused, &self.space().focused_tab_id(), cx)
        } else {
            self.render_layout(&self.space().layout, &mut counter, &self.space().id, cx)
        };
        // No connection yet: the welcome card, except over a page tab (Settings, History),
        // which works without one; the card itself links to Settings.
        let page_in_front = self.active_tab(cx).read(cx).pageslot.kind.is_some();
        let work = if self.space().connections.is_empty() && !page_in_front && !self.page_window {
            self.render_welcome(cx)
        } else {
            work
        };
        let work = self.fade_in_work(work, cx);
        let sidebar = self.sliding_sidebar(window, cx);
        let panel = if self.page_window {
            None
        } else {
            self.sliding_right_panel(window, cx)
        };
        // Which content stands in which area.
        let (left, right) = match Self::tabs_side(cx) {
            Side::Left => (sidebar, panel),
            Side::Right => (panel, sidebar),
        };
        let left_open = self.left_open(cx);
        // Still drawn while it slides shut: the margin of a bare card only once it is gone,
        // or the area would step aside by it first.
        let left_drawn = left.is_some();
        // The main card: header, panes + right area + rail, status bar.
        let card = self.render_main_card(work, right, cx);
        if window.focused(cx).is_none() {
            self.focus.focus(window, cx);
        }
        let root = v_flex().key_context("Workspace").track_focus(&self.focus);
        keymap::register(root, cx)
            .size_full()
            .relative()
            .when_some(root_bg, |d, b| d.bg(b))
            .children(bg_layers)
            .text_color(t.tx)
            .child(self.render_title_bar(window, cx))
            .children(self.render_space_popover(cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .pr(px(scale::S4))
                    .pb(px(scale::S4))
                    .when(!left_drawn, |h| h.pl(px(scale::S4)))
                    .children(left)
                    // Drag the left area's edge: its width is remembered. The tabs narrower
                    // than 140 px snap to icons, wider again return to full.
                    .when(left_drawn, |h| {
                        h.child(
                            div()
                                .id("sidebar-edge")
                                .flex_none()
                                .w(px(6.))
                                .h_full()
                                .when(left_open, |d| {
                                    d.cursor(CursorStyle::ResizeLeftRight)
                                        .hover(|s| s.bg(theme.border.opacity(0.6)))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                this.resizing = Some(Side::Left);
                                                cx.notify();
                                            }),
                                        )
                                })
                                .when(self.resizing == Some(Side::Left), |d| d.bg(theme.border))
                                .test_support(),
                        )
                    })
                    .child(card),
            )
            // Files dropped anywhere on the window: .sql files open in new tabs, a .csv / .xlsx
            // file goes to the import wizard.
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.on_files_dropped(paths.paths(), window, cx)
            }))
            // Last child: painted over the card (toasts are absolutely positioned).
            .child(self.toasts.clone())
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                this.on_window_mouse_move(ev, window, cx)
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.on_window_mouse_up(cx)),
            )
    }
}
impl Locus {
    /// The main card: header, panes with the right panel and rail, status bar.
    fn render_main_card(
        &self,
        work: AnyElement,
        right: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = crate::shell::theme::tokens(cx);
        let look = self.space().look();
        v_flex()
            .id("main-card")
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded(px(scale::R_SURFACE))
            .bg(crate::shell::style::card_bg(look, cx))
            .border_1()
            .border_color(t.ring)
            .shadow(vec![BoxShadow {
                color: t.shadow,
                offset: point(px(0.), px(6.)),
                blur_radius: px(24.),
                spread_radius: px(0.),
                inset: false,
            }])
            .overflow_hidden()
            .child(self.render_card_header(cx))
            .children(self.render_prodbar(cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(div().flex_1().min_w_0().h_full().child(work))
                    .children(right)
                    // With the panel on the left its buttons are on top of it.
                    .children(
                        (!self.page_window && Self::panel_side(cx) == Side::Right)
                            .then(|| self.render_rail(cx)),
                    ),
            )
            .child(self.render_status_bar(cx))
    }

    /// Dragging the edge of a side area.
    fn on_window_mouse_move(
        &mut self,
        ev: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(side) = self.resizing else {
            return;
        };
        if ev.pressed_button != Some(MouseButton::Left) {
            self.resizing = None;
            self.schedule_save(cx);
        } else {
            let frame = windows::frame(window);
            let x = match side {
                Side::Left => ev.position.x - frame.left(),
                Side::Right => frame.right() - ev.position.x,
            };
            self.drag_side(side, f32::from(x), cx);
        }
        cx.notify();
    }

    /// Releasing the mouse ends a panel resize.
    fn on_window_mouse_up(&mut self, cx: &mut Context<Self>) {
        if self.resizing.take().is_some() {
            self.schedule_save(cx);
            cx.notify();
        }
    }
}
