//! Capsules: the one look of a view tab and of an item of a choice group ([`crate::seg`]).
//! The selected one has the neutral "on" fill, the others a hover fill; no underline.
//!
//! View tabs: a [`strip`] (36 px) of [`tab`]s (28 px), each optionally with a [`badge`].
use crate::bartext::bar_text;
use crate::scale::*;
use crate::theme::tokens;
use gpui_kit::component::h_flex;
use gpui_kit::{
    App, Div, ElementId, FontWeight, Hsla, InteractiveElement, MouseButton, ParentElement, Role,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled, px,
};

/// Width of the focus ring. It is a border that is always there, so focus moves nothing.
pub const RING: f32 = 2.0;
/// Side padding of a view tab, the ring included.
pub const TAB_PAD: f32 = 10.0;
/// Height of a badge inside a tab.
const H_COUNT: f32 = 16.0;

/// What every capsule shares. `rest` is the text colour and `fill` the selected fill;
/// the caller adds size, corner, content and the click.
pub(crate) fn dress(
    el: Stateful<Div>,
    on: bool,
    rest: Hsla,
    fill: Option<(Hsla, Hsla)>,
    cx: &App,
) -> Stateful<Div> {
    let t = tokens(cx);
    let el = el
        .items_center()
        .justify_center()
        .whitespace_nowrap()
        .cursor_pointer()
        // The same weight selected or not, so nothing changes width.
        .font_weight(FontWeight::MEDIUM)
        .border(px(RING))
        .border_color(gpui_kit::transparent_black())
        .focus_visible(|s| s.border_color(t.focus))
        .tab_index(0)
        // A pointer press leaves focus where it was (the editor, a field).
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .role(Role::Tab)
        .aria_selected(on);
    match (on, fill) {
        (true, Some((bg, text))) => el.bg(bg).text_color(text),
        (true, None) => el.text_color(t.tx1),
        (false, _) => el.text_color(rest).hover(|s| s.bg(t.hv).text_color(t.tx1)),
    }
}

/// The bar a row of view tabs sits in. A row that wraps grows it.
pub fn strip(cx: &App) -> Div {
    h_flex()
        .flex_none()
        .min_h(px(H_STRIP))
        .gap(px(S1))
        .items_center()
        .border_b_1()
        .border_color(tokens(cx).ln)
}

/// A view tab, 28 px high. The caller adds its content (a label, a [`badge`]), the click
/// and `test_support`.
pub fn tab(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    on: bool,
    cx: &App,
) -> Stateful<Div> {
    let t = tokens(cx);
    let el = h_flex()
        .id(id)
        .flex_none()
        .h(px(H_CONTROL))
        .px(px(TAB_PAD - RING))
        .gap(px(S3))
        .rounded(px(R_CONTROL))
        .text_size(text_rem(TX_SM));
    dress(el, on, t.tx3, Some((t.on, t.tx1)), cx).aria_label(name.into())
}

/// The count after a tab's name, in the accent's tint on the selected tab.
pub fn badge(text: impl Into<SharedString>, on: bool, cx: &App) -> Div {
    let t = tokens(cx);
    let (bg, fg) = if on {
        (t.acc.opacity(0.18), t.acc_text)
    } else {
        (t.hv, t.tx3)
    };
    h_flex()
        .flex_none()
        .h(px(H_COUNT))
        .px(px(S2))
        .items_center()
        .rounded(px(R_TAG))
        .bg(bg)
        .text_color(fg)
        .font_weight(FontWeight::SEMIBOLD)
        .child(bar_text(text, TX_TINY, cx).line_height(px(H_COUNT)))
}
