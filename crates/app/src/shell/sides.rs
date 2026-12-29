//! The window's two areas and what stands in them. The areas never move: the left one is on
//! the window, the right one inside the card, and each keeps its own width. The setting only
//! says which of them has the tabs and which the side panel.
use super::*;

/// Narrowest and widest a side area gets with the tabs in it, and with a side panel.
const LEFT_TABS_W: (f32, f32) = (180.0, 520.0);
const LEFT_PANEL_W: (f32, f32) = (200.0, 520.0);
const RIGHT_W: (f32, f32) = (200.0, 640.0);
/// What the areas leave of the window for the work between them: when an edge is dragged,
/// and whatever the widths say (they may come from a bigger window).
const DRAG_LEAVES: f32 = 240.0;
const ALWAYS_LEFT: f32 = 120.0;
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
        let (left, right) = self.fitted_widths(cx);
        match Self::panel_side(cx) {
            Side::Left => left,
            Side::Right => right,
        }
    }

    /// The narrowest and widest the area on `side` can be, with what stands in it.
    fn limits(side: Side, cx: &App) -> (f32, f32) {
        match side {
            Side::Left if Self::tabs_side(cx) == Side::Left => LEFT_TABS_W,
            Side::Left => LEFT_PANEL_W,
            Side::Right => RIGHT_W,
        }
    }

    /// What the window holds besides the two areas and the work: the gaps around the card,
    /// its border, and the rail when the panel is on the right.
    fn frame_extras(cx: &App) -> f32 {
        let rail = match Self::panel_side(cx) {
            Side::Right => scale::W_RAIL,
            Side::Left => 0.0,
        };
        6.0 + scale::S4 + 2.0 + rail
    }

    /// How wide the area on `side` is drawn now; nothing when it is shut.
    fn open_width(&self, side: Side, cx: &App) -> f32 {
        let (left, right) = (self.sidebar_width, self.right_width);
        let saved = match side {
            Side::Left => left.max(Self::limits(side, cx).0),
            Side::Right => right,
        };
        match (side == Self::tabs_side(cx), self.sidebar) {
            (true, SidebarMode::Full) => saved,
            (true, SidebarMode::Icons) => 56.0,
            (true, SidebarMode::Hidden) => 0.0,
            (false, _) if self.right_panel.is_some() && !self.page_window => saved,
            (false, _) => 0.0,
        }
    }

    /// The saved widths of the left and right areas, both narrowed in proportion where the
    /// window has no room for them and some work between them.
    fn fitted_widths(&self, cx: &App) -> (f32, f32) {
        let sides = [Side::Left, Side::Right];
        let saved = [
            self.sidebar_width.max(Self::limits(Side::Left, cx).0),
            self.right_width,
        ];
        let open = sides.map(|s| self.open_width(s, cx));
        let over = open[0] + open[1] + Self::frame_extras(cx) + ALWAYS_LEFT - self.frame_w;
        // What each can give: down to its narrowest, and nothing when it is shut or icons.
        let give = [0, 1].map(|i| {
            if open[i] > 56.0 {
                (open[i] - Self::limits(sides[i], cx).0).max(0.0)
            } else {
                0.0
            }
        });
        let all = give[0] + give[1];
        if over <= 0.0 || all <= 0.0 || self.frame_w <= 0.0 {
            return (saved[0], saved[1]);
        }
        let cut = over.min(all) / all;
        (saved[0] - give[0] * cut, saved[1] - give[1] * cut)
    }

    /// How wide the tabs' area is in `mode` when it is fully open.
    pub(crate) fn sidebar_px(&self, mode: SidebarMode, cx: &App) -> f32 {
        let (left, right) = self.fitted_widths(cx);
        match (mode, Self::tabs_side(cx)) {
            (SidebarMode::Full, Side::Left) => left,
            (SidebarMode::Full, Side::Right) => right,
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
        let (min, max) = Self::limits(side, cx);
        // Some work stays between the two; an area already wider than that does not jump.
        let other = self.open_width(
            match side {
                Side::Left => Side::Right,
                Side::Right => Side::Left,
            },
            cx,
        );
        let room = self.frame_w - other - Self::frame_extras(cx) - DRAG_LEAVES;
        let now = self.open_width(side, cx);
        let max = max.min(room.max(now)).max(min);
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
