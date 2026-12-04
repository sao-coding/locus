//! The one context-menu row component. Every right-click / dropdown menu in the app builds its
//! rows here (or uses a plain kit `PopupMenuItem::new` row, which has the same geometry), so
//! all menus share: kit frame (radius, border, shadow, `.occlude()`, scroll, Up/Down/Enter/Esc,
//! window clamping), the kit's icon column (12 px glyph + 4 px gap; it exists in every row of a
//! menu as soon as one row has an icon, so labels stay on one x), kit row height and text size,
//! the shortcut right-aligned in `tx4` mono, destructive rows in `red_text`, muted disabled rows,
//! the kit separator and submenu chevron.
//!
//! Rules: group rows with `PopupMenu::separator()` (safe actions first, destructive last), put
//! long lists into `PopupMenu::submenu_with_icon`, never add padding / height / font size to a row.
use super::scale::*;
use super::*;

/// Looks of a row's label.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Normal,
    Danger,
}

fn base(
    label: String,
    kbd: Option<&'static str>,
    meta: Option<String>,
    tone: Tone,
    check: bool,
) -> PopupMenuItem {
    // A bare label is the kit's own row: same geometry, and it carries the accessible label.
    if kbd.is_none() && meta.is_none() && tone == Tone::Normal && !check {
        return PopupMenuItem::new(label);
    }
    PopupMenuItem::element(move |_, cx| {
        let t = crate::shell::theme::tokens(cx);
        h_flex()
            .w_full()
            .gap(px(S5))
            .justify_between()
            .items_center()
            .when(tone == Tone::Danger, |d| d.text_color(t.red_text))
            .child(div().min_w_0().truncate().child(label.clone()))
            .children(
                meta.clone()
                    .map(|m| div().flex_none().text_color(t.tx4).child(m)),
            )
            .when(check, |d| {
                d.child(
                    crate::shell::icons::icon("check")
                        .size(px(12.))
                        .flex_none()
                        .text_color(t.tx2),
                )
            })
            .children(kbd.map(|k| {
                div()
                    .flex_none()
                    .text_size(px(TX_MONO))
                    .text_color(t.tx4)
                    .child(k)
            }))
    })
}

/// Width of the icon column. The kit draws its icon slot 12 px wide (`Icon::xsmall`), but a
/// minimum size on the icon's own style widens it, so every icon in every menu is 16 px and the
/// gap to the label (4 px) is the one of the Schema tree rows.
const ICON: f32 = 16.;

/// The icon of a row: the named glyph, or an empty one of the same size so that rows without an
/// icon keep their label on the same x. Every row has one, in every menu.
pub(crate) fn slot(name: Option<&str>) -> Icon {
    let i = match name {
        Some(n) => crate::shell::icons::icon(n),
        None => Icon::empty(),
    };
    i.min_w(px(ICON)).min_h(px(ICON))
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
    base(label, kbd, None, Tone::Normal, false)
        .disabled(true)
        .icon(slot(icon))
}

/// A section title inside a menu (muted, not clickable).
pub(crate) fn head(label: String) -> PopupMenuItem {
    off(label, None, None)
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

/// A row with a muted value on the right (a row count, ...) and the kit's check mark in the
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
        Lead::Icon(i, c) => i.min_w(px(ICON)).min_h(px(ICON)).text_color(c),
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
