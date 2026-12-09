//! The one context-menu row component. Every right-click / dropdown menu in the app builds its
//! rows here, so all menus share: kit frame (radius, border, shadow, `.occlude()`, scroll,
//! Up/Down/Enter/Esc, window clamping, hover and keyboard highlight), and Locus's own row
//! geometry on top of it: 32 px rows, 13 px labels, a 16 px icon column 8 px from the row edge
//! and 8 px from the label (it exists in every row of a menu as soon as one row has an icon, so
//! labels stay on one x), the shortcut right-aligned in 12 px mono `tx4`, destructive rows in
//! `red_text`, disabled rows in `tx5`, and a 224 px minimum menu width.
//!
//! The kit's own rows are sized in rem (Locus's rem is the UI font size, 13 px), which made
//! menus small; it has no option for the row size, so every row here is a kit element row
//! (`PopupMenuItem::element`) that sets its own height, text size and padding, and the icon
//! column is sized with margins on the icon. Use `new` instead of `PopupMenuItem::new` and
//! `head` instead of `PopupMenu::label`, or the row falls back to the kit's small size.
//!
//! Rules: group rows with `PopupMenu::separator()` (safe actions first, destructive last), put
//! long lists into `PopupMenu::submenu_with_icon` (with a [`slot`] icon, which also gives the
//! submenu row its 32 px height), never add padding / height / font size to a row.
use super::scale::*;
use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

/// Row height of every menu row.
pub(crate) const ROW: f32 = H_ROW;
/// Height of a section title row ([`head`]).
const HEAD: f32 = 28.;
/// The narrowest a menu gets.
pub(crate) const MIN_W: f32 = 224.;
/// Icon column: glyph box, and the space before it (from the row's left edge) and after it.
const ICON: f32 = 16.;
const ICON_LEFT: f32 = S4;
const ICON_GAP: f32 = S4;
/// Space between the label (or shortcut) and the row's right edge.
const RIGHT: f32 = 10.;
/// The kit's default maximum menu width, in rem.
const KIT_MAX_W: f32 = 31.25;

/// The kit's rem (the UI font size) in pixels, for the kit paddings the row geometry makes
/// up for: icons are built before there is a window to ask. Kept by `theme::apply`.
static REM: AtomicU32 = AtomicU32::new(theme::UI_FONT_SIZE.to_bits());

/// Records the rem the kit lays the menus out with (the UI font size).
pub(crate) fn set_rem(rem: f32) {
    REM.store(rem.to_bits(), Ordering::Relaxed);
}

fn rem() -> f32 {
    f32::from_bits(REM.load(Ordering::Relaxed))
}

// The kit's row: 0.5 rem padding on both sides, 0.25 rem between the icon and the rest;
// the item list: 0.25 rem padding. GPUI lays lengths out on whole pixels, rounding halves
// toward zero (6.5 px is 6 px), so the row geometry makes up for the rounded values.
fn snap(px: f32) -> f32 {
    (px - 0.5).ceil().max(0.)
}
fn kit_pad(rem: f32) -> f32 {
    snap(rem * 0.5)
}
fn kit_gap(rem: f32) -> f32 {
    snap(rem * 0.25)
}

/// Looks of a row's label.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Normal,
    Danger,
    Off,
    Head,
}

fn base(
    label: String,
    kbd: Option<&'static str>,
    meta: Option<String>,
    tone: Tone,
    check: bool,
) -> PopupMenuItem {
    PopupMenuItem::element(move |window, cx| {
        let t = crate::shell::theme::tokens(cx);
        let r = f32::from(window.rem_size());
        // Everything left of the label (list padding, row padding, icon column) and right of it
        // (row padding, list padding) is the kit's or the icon's: the label box takes the rest
        // of the menu's minimum width, and at most the rest of the kit's maximum width (the
        // kit does not let a row shrink, so a long label would run out of the menu).
        let chrome = kit_gap(r) * 2.
            + ICON_LEFT.max(kit_pad(r))
            + ICON
            + ICON_GAP.max(kit_gap(r))
            + kit_pad(r);
        let min_w = MIN_W - chrome;
        let max_w = (KIT_MAX_W * r).max(MIN_W) - chrome;
        let mono = cx.theme().mono_font_family.clone();
        let quiet = match tone {
            Tone::Off => t.tx5,
            _ => t.tx4,
        };
        h_flex()
            .id("menu-row")
            .role(Role::Label)
            .aria_label(label.clone())
            .w_full()
            .min_w(px(min_w))
            .max_w(px(max_w))
            .h(px(if tone == Tone::Head { HEAD } else { ROW }))
            .pr(px((RIGHT - kit_pad(r)).max(0.)))
            .gap(px(S5))
            .justify_between()
            .items_center()
            .text_size(px(if tone == Tone::Head { TX_SM } else { TX_BASE }))
            .map(|d| match tone {
                Tone::Danger => d.text_color(t.red_text),
                Tone::Off => d.text_color(t.tx5),
                Tone::Head => d.text_color(t.tx4).font_semibold(),
                Tone::Normal => d,
            })
            .child(div().flex_1().min_w_0().truncate().child(label.clone()))
            .children(
                meta.clone()
                    .map(|m| div().flex_none().text_color(quiet).child(m)),
            )
            .when(check, |d| {
                d.child(
                    crate::shell::icons::icon("check")
                        .size(px(ICON))
                        .flex_none()
                        .text_color(t.tx2),
                )
            })
            .children(kbd.map(|k| {
                div()
                    .flex_none()
                    .font_family(mono.clone())
                    .text_size(px(TX_SM))
                    .text_color(quiet)
                    .child(k)
            }))
            .test_support()
    })
}

/// Sizes an icon for the icon column: a 16 px glyph, 8 px from the row's left edge and from the
/// label, centred in a `h` px tall box (which is what makes rows the kit draws itself, the
/// submenu rows, as tall as the others).
fn fit(icon: Icon, h: f32) -> Icon {
    let r = rem();
    icon.min_w(px(ICON))
        .min_h(px(ICON))
        .ml(px((ICON_LEFT - kit_pad(r)).max(0.)))
        .mr(px((ICON_GAP - kit_gap(r)).max(0.)))
        .my(px((h - ICON) / 2.))
}

/// The icon of a row: the named glyph, or an empty one of the same size so that rows without an
/// icon keep their label on the same x. Every row has one, in every menu; pass it as the icon of
/// a `submenu_with_icon` too.
pub(crate) fn slot(name: Option<&str>) -> Icon {
    let i = match name {
        Some(n) => crate::shell::icons::icon(n),
        None => Icon::empty(),
    };
    fit(i, ROW)
}

/// One row: label, optional icon (kit column), optional shortcut, danger or not.
pub(crate) fn row(
    label: String,
    icon: Option<&'static str>,
    kbd: Option<&'static str>,
    danger: bool,
    f: impl Fn(&mut Window, &mut App) + 'static,
) -> PopupMenuItem {
    base(
        label,
        kbd,
        None,
        if danger { Tone::Danger } else { Tone::Normal },
        false,
    )
    .icon(slot(icon))
    .on_click(move |_, w, cx| f(w, cx))
}

/// A plain row.
pub(crate) fn item(
    label: String,
    icon: Option<&'static str>,
    f: impl Fn(&mut Window, &mut App) + 'static,
) -> PopupMenuItem {
    row(label, icon, None, false, f)
}

/// A destructive row (Delete …): red, last in the menu behind a separator.
pub(crate) fn danger(
    label: String,
    icon: Option<&'static str>,
    f: impl Fn(&mut Window, &mut App) + 'static,
) -> PopupMenuItem {
    row(label, icon, None, true, f)
}

/// A row without a click handler yet: the caller adds `.on_click(..)` (a `|_, w, cx|` closure).
pub(crate) fn plain(label: String, icon: Option<&'static str>) -> PopupMenuItem {
    base(label, None, None, Tone::Normal, false).icon(slot(icon))
}

/// A row that cannot be used now (muted, no click). Prefer hiding a row; use this only where
/// seeing that the action exists helps (see `shell::tab_menu`).
pub(crate) fn off(
    label: String,
    icon: Option<&'static str>,
    kbd: Option<&'static str>,
) -> PopupMenuItem {
    base(label, kbd, None, Tone::Off, false)
        .disabled(true)
        .icon(slot(icon))
}

/// A section title inside a menu (muted, semibold, not clickable). Use it instead of
/// `PopupMenu::label`.
pub(crate) fn head(label: String) -> PopupMenuItem {
    base(label, None, None, Tone::Head, false)
        .disabled(true)
        .icon(fit(Icon::empty(), HEAD))
}

/// A row for call sites that chain `.on_click(..)` / `.disabled(..)` themselves (replaces
/// `PopupMenuItem::new`): label plus the empty icon column.
pub(crate) fn new(label: impl Into<String>) -> PopupMenuItem {
    plain(label.into(), None)
}

/// Marks a row of a pick list as the current one: a check in the icon column (every row of
/// the list has the column, checked or not).
pub(crate) trait Tick {
    fn tick(self, on: bool) -> Self;
}

impl Tick for PopupMenuItem {
    fn tick(self, on: bool) -> Self {
        self.icon(slot(on.then_some("check")))
    }
}

/// A row with a muted value on the right (a row count, ...) and a check mark in the
/// icon column when `checked`.
pub(crate) fn meta_row(
    label: String,
    meta: Option<String>,
    checked: bool,
    f: impl Fn(&mut Window, &mut App) + 'static,
) -> PopupMenuItem {
    base(label, None, meta, Tone::Normal, false)
        .tick(checked)
        .on_click(move |_, w, cx| f(w, cx))
}

/// What stands in the icon column of a Space row.
#[derive(Clone)]
pub(crate) enum Lead {
    Icon(Icon, Hsla),
    Dot(Hsla),
}

fn lead_icon(lead: Lead) -> Icon {
    match lead {
        Lead::Icon(i, c) => fit(i, ROW).text_color(c),
        Lead::Dot(c) => slot(Some("dot")).text_color(c),
    }
}

/// A choice row (one of several, e.g. a Space): the lead in the icon column and, for the
/// current one, the kit's check mark on the right.
pub(crate) fn choice(
    label: String,
    lead: Lead,
    checked: bool,
    f: impl Fn(&mut Window, &mut App) + 'static,
) -> PopupMenuItem {
    // The icon column holds the Space's own icon, so the current one gets a check on the right.
    base(label, None, None, Tone::Normal, checked)
        .icon(lead_icon(lead))
        .on_click(move |_, w, cx| f(w, cx))
}

/// An action row in the same layout as [`choice`], for menus that mix both.
pub(crate) fn lead_item(
    label: String,
    lead: Lead,
    f: impl Fn(&mut Window, &mut App) + 'static,
) -> PopupMenuItem {
    base(label, None, None, Tone::Normal, false)
        .icon(lead_icon(lead))
        .on_click(move |_, w, cx| f(w, cx))
}

/// A menu entity shown at window position `pos` above everything else, clamped inside the
/// window with the same 4 px margin the kit uses for submenus. Use this for every menu opened
/// by hand (grid cells, diagram tables); `context_menu` / `dropdown_menu` do the same themselves.
pub(crate) fn popup_at(menu: &Entity<PopupMenu>, pos: Point<Pixels>) -> impl IntoElement {
    deferred(
        anchored()
            .position(pos)
            .snap_to_window_with_margin(Edges::all(px(4.)))
            .child(menu.clone()),
    )
    .with_priority(1)
}
