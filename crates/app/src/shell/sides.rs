//! The window's two areas and what stands in them. The areas never move: the left one is on
//! the window, the right one inside the card, and each keeps its own width. The setting only
//! says which of them has the tabs and which the side panel.
use super::*;

/// Narrowest and widest a side area gets with the tabs in it, and with a side panel.
const LEFT_TABS_W: (f32, f32) = (180.0, 520.0);
const LEFT_PANEL_W: (f32, f32) = (200.0, 520.0);
const RIGHT_W: (f32, f32) = (200.0, 640.0);
/// Dragged narrower than this, the tabs keep only their icons.
const ICONS_BELOW: f32 = 140.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Side {
    Left,
    Right,
}

impl Locus {
    /// The area with the connections and tabs.
    pub(crate) fn tabs_side(cx: &App) -> Side {
        if crate::settings::get(cx).tabs_right {
            Side::Right
        } else {
            Side::Left
        }
    }

    /// The area with the Schema / Git panel.
    pub(crate) fn panel_side(cx: &App) -> Side {
        match Self::tabs_side(cx) {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }

    /// The side panel's width in its area.
    pub(crate) fn panel_width(&self, cx: &App) -> f32 {
        match Self::panel_side(cx) {
            Side::Left => self.sidebar_width.max(LEFT_PANEL_W.0),
            Side::Right => self.right_width,
        }
    }

    /// How wide the tabs' area is in `mode` when it is fully open.
    pub(crate) fn sidebar_px(&self, mode: SidebarMode, cx: &App) -> f32 {
        match (mode, Self::tabs_side(cx)) {
            (SidebarMode::Full, Side::Left) => self.sidebar_width,
            (SidebarMode::Full, Side::Right) => self.right_width,
            (SidebarMode::Icons, _) => 56.0,
            (SidebarMode::Hidden, _) => 0.0,
        }
    }

    /// The room for the tabs inside their area: the right one draws a line at its edge.
    pub(crate) fn tabs_width(&self, mode: SidebarMode, cx: &App) -> f32 {
        match Self::tabs_side(cx) {
            Side::Left => self.sidebar_px(mode, cx),
            Side::Right => self.sidebar_px(mode, cx) - 1.0,
        }
    }

    /// Whether anything stands in the left area.
    pub(crate) fn left_open(&self, cx: &App) -> bool {
        match Self::tabs_side(cx) {
            Side::Left => self.sidebar != SidebarMode::Hidden,
            Side::Right => self.right_panel.is_some(),
        }
    }

    /// The right area: a surface inside the card, resized from its inner edge.
    pub(crate) fn right_area(
        &self,
        id: &'static str,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let t = crate::shell::theme::tokens(cx);
        v_flex()
            .id(id)
            .bg(crate::shell::style::panel_bg(self.space().look(), cx))
            .flex_none()
            .relative()
            .w(px(width))
            .h_full()
            .border_l_1()
            .border_color(t.ln)
            .child(
                div()
                    .id("right-edge")
                    .absolute()
                    .left(px(-3.))
                    .top_0()
                    .bottom_0()
                    .w(px(6.))
                    .cursor(CursorStyle::ResizeLeftRight)
                    .hover(|s| s.bg(t.ln2))
                    .when(self.resizing == Some(Side::Right), |d| d.bg(t.ln2))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.resizing = Some(Side::Right);
                            cx.notify();
                        }),
                    ),
            )
    }

    /// An area's edge dragged to `x` px from the window's edge on its side.
    pub(crate) fn drag_side(&mut self, side: Side, x: f32, cx: &App) {
        let tabs = side == Self::tabs_side(cx);
        // The 8 px beside the card; right of the panel stands the rail, its line included.
        let rail = if side == Side::Right && !tabs {
            scale::W_RAIL + 4.0
        } else {
            0.0
        };
        let w = x - scale::S4 - rail;
        let (min, max) = match side {
            Side::Left if tabs => LEFT_TABS_W,
            Side::Left => LEFT_PANEL_W,
            Side::Right => RIGHT_W,
        };
        if tabs && w < ICONS_BELOW {
            self.sidebar = SidebarMode::Icons;
            return;
        }
        if tabs {
            self.sidebar = SidebarMode::Full;
        }
        match side {
            Side::Left => self.sidebar_width = w.clamp(min, max),
            Side::Right => self.right_width = w.clamp(min, max),
        }
    }

    /// The panel has just moved to the left: its buttons stand on top of it there, so it
    /// opens, or the swap would seem to have lost them.
    pub(crate) fn follow_tabs_side(&mut self, cx: &mut Context<Self>) {
        let side = Self::tabs_side(cx);
        if side == self.tabs_side_seen {
            return;
        }
        self.tabs_side_seen = side;
        // A drag under way would now resize the other content.
        self.resizing = None;
        if side == Side::Right && !self.page_window && self.right_panel.is_none() {
            self.right_panel = Some(self.last_panel());
            self.schedule_save(cx);
        }
    }

    fn last_panel(&self) -> RightPanel {
        self.right_shown
            .filter(|p| crate::panels::is_registered(*p))
            .unwrap_or(RightPanel::Schema)
    }

    /// The header button at its left end: shows and hides the left area.
    pub(crate) fn start_toggle(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.side_toggle(Side::Left, cx)
    }

    /// The header button at its right end: shows and hides the right area.
    pub(crate) fn end_toggle(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.side_toggle(Side::Right, cx)
    }

    /// For the headers of pages, which have no right button while the panel is there (the
    /// rail opens it). With the tabs there they need one.
    pub(crate) fn page_end_toggle(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        (Self::tabs_side(cx) == Side::Right)
            .then(|| self.end_toggle(cx))
            .flatten()
    }

    fn side_toggle(&self, side: Side, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.page_window {
            // A page window has no sides to bring back.
            return None;
        }
        let swapped = Self::tabs_side(cx) == Side::Right;
        let glyph = match side {
            Side::Left => "sidebar",
            Side::Right => "panel-right",
        };
        let button = if side == Self::tabs_side(cx) {
            // Ctrl+B. "The sidebar" would be the panel to someone who has swapped them.
            let tip = if swapped {
                t!("shell.toggle_tabs")
            } else {
                t!("shell.toggle_sidebar")
            };
            btn::icon("toggle-sidebar", crate::shell::icons::icon(glyph))
                .selected(self.sidebar != SidebarMode::Hidden)
                .tooltip(keymap::with_key(tip, Shortcut::ToggleSidebar, cx))
                .on_click(cx.listener(|this, _, _, cx| {
                    let m = if this.sidebar == SidebarMode::Hidden {
                        SidebarMode::Full
                    } else {
                        SidebarMode::Hidden
                    };
                    this.set_sidebar_mode(m, cx);
                }))
        } else {
            let tip = if swapped {
                t!("shell.side_panel")
            } else {
                t!("shell.right_panel")
            };
            btn::icon("panel-toggle", crate::shell::icons::icon(glyph))
                .selected(self.right_panel.is_some())
                .tooltip(keymap::with_key(tip, Shortcut::ToggleSchema, cx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let p = match this.right_panel {
                        Some(_) => None,
                        // On the left it holds the rail's buttons: come back to the same one.
                        None if swapped => Some(this.last_panel()),
                        None => Some(RightPanel::Schema),
                    };
                    this.set_right_panel(p, cx);
                }))
        };
        Some(button.into_any_element())
    }
}
