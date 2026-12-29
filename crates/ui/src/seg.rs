//! Choice groups ("pick one"): one thin outline around capsules 24 px high, the selected one
//! filled like a selected view tab ([`crate::capsule`]). The outline is 28 px high, as the controls
//! beside it. Used for every either/or and one-of-many choice instead of primary buttons. [`seg`]
//! sizes segments by their labels (toolbars); [`seg_fill`] splits a row into equal segments.
//! Arrow keys move the choice from the focused segment.
//!
//! A group never wraps: one that does not fit its room is drawn as a 28 px dropdown button
//! with the choices in a menu (`adaptive.rs`).
use crate::adaptive::Adaptive;
use crate::bartext::bar_text;
use crate::capsule::{RING, dress};
use crate::motion;
use crate::scale::*;
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, FocusHandle, Hsla, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement as _, Styled, Window, px,
};
use std::rc::Rc;

/// Click handler of one segment.
pub type SegClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// One choice of a segmented control.
pub struct SegItem {
    /// Element id.
    pub id: SharedString,
    /// Segment text.
    pub label: String,
    /// Whether it is the selected one.
    pub on: bool,
    /// Text colour of the selected item (e.g. red for a risky choice); `None` = `tx`.
    pub tone: Option<Hsla>,
    /// A risky choice (Production): a red tint when selected.
    pub danger: bool,
    /// Called on click.
    pub click: SegClick,
}

impl SegItem {
    /// A segment with the default colours.
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<String>,
        on: bool,
        click: SegClick,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            on,
            tone: None,
            danger: false,
            click,
        }
    }
    /// Text colour when selected.
    pub fn tone(mut self, c: Hsla) -> Self {
        self.tone = Some(c);
        self
    }
    /// Red tint when selected.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    /// [`danger`](Self::danger) under its old name: the tint is the theme's, no outline.
    pub fn tone_fill(self, _bg: Hsla, _border: Hsla) -> Self {
        self.danger()
    }
}

/// Build the control for a toolbar or a form row: as wide as its items, each
/// segment sized by its label. In less room than that it is a dropdown.
pub fn seg(items: Vec<SegItem>, cx: &App) -> AnyElement {
    build(items, false, cx)
}

/// Build the control to fill its row (a dialog or form field, a panel switcher):
/// the row splits into equal segments whatever their labels, and a label that does
/// not fit its segment ends in "…". Cut to a few letters, it becomes a dropdown.
pub fn seg_fill(items: Vec<SegItem>, cx: &App) -> AnyElement {
    build(items, true, cx)
}

/// [`seg_fill`] under the name the connection form uses.
pub fn seg_fill_panel(items: Vec<SegItem>, cx: &App) -> AnyElement {
    build(items, true, cx)
}

fn build(items: Vec<SegItem>, fill: bool, _: &App) -> AnyElement {
    Adaptive::new(items, fill).into_any_element()
}

/// The group itself, where it fits.
pub(crate) fn group(
    items: Vec<SegItem>,
    fill: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = crate::theme::tokens(cx);
    let mut row = h_flex()
        .gap(px(S1))
        // With the 1 px outline: 2 px around the items, 28 px in all.
        .p(px(1.))
        .border_1()
        .border_color(t.ln2)
        .rounded(px(R_CONTROL))
        .when(fill, |r| r.w_full());
    let group_id = items
        .first()
        .map(|i| format!("{}-group", i.id))
        .unwrap_or_default();
    let clicks: Rc<[SegClick]> = items.iter().map(|i| i.click.clone()).collect();
    // Tab stops once per group, on the choice made; the arrows do the rest.
    let count = items.len();
    let stop = items.iter().position(|i| i.on).unwrap_or(0);
    let focus_id = SharedString::from(format!("{group_id}-focus"));
    let handles = window.use_keyed_state(focus_id, cx, |_, _| Vec::<FocusHandle>::new());
    let handles: Rc<[FocusHandle]> = handles.update(cx, |all, cx| {
        while all.len() < count {
            all.push(cx.focus_handle());
        }
        all[..count].into()
    });
    for (at, it) in items.into_iter().enumerate() {
        let (click, all, focus) = (it.click, clicks.clone(), handles.clone());
        let sel = it.on;
        let (bg, text) = if it.danger {
            let tint = if t.dark { 0.18 } else { 0.13 };
            (t.red.opacity(tint), t.red_text)
        } else {
            (t.on, it.tone.unwrap_or(t.tx1))
        };
        let name = SharedString::from(it.label.clone());
        let label = bar_text(it.label, TX_SM, cx);
        let fade = SharedString::from(format!("{}-on", it.id));
        let segment = h_flex()
            .id(it.id)
            .h(px(H_COMPACT))
            // Fill: a zero basis, so every segment gets the same share.
            .when(fill, |d| d.flex_1().min_w_0())
            .when(!fill, |d| d.flex_none().px(px(S5 - RING)))
            .rounded(px(inner(R_CONTROL, S1)))
            .text_size(text_rem(TX_SM));
        // The fill is added below, so it can fade with the selection.
        let segment = dress(segment, sel, t.tx2, None, cx)
            .test_support()
            .track_focus(&handles[at].clone().tab_index(0).tab_stop(at == stop))
            .when(sel, |d| d.text_color(text))
            .child(if fill {
                label.min_w_0().truncate()
            } else {
                label
            })
            .on_click(move |e, w, cx| click(e, w, cx))
            // Arrows pick the neighbour and take the focus along, round at the ends.
            .on_key_down(move |e, w, cx| {
                let n = all.len();
                let to = match e.keystroke.key.as_str() {
                    "left" | "up" => (at + n - 1) % n,
                    "right" | "down" => (at + 1) % n,
                    _ => return,
                };
                cx.stop_propagation();
                focus[to].focus(w, cx);
                all[to](&ClickEvent::default(), w, cx);
            })
            .aria_label(name);
        row = row.child(motion::eased(fade, sel, motion::FAST, move |v| {
            segment.when(v > 0.0, |d| d.bg(bg.opacity(v)))
        }));
    }
    // Measured by the UI tests.
    row.id(SharedString::from(group_id))
        .test_support()
        .into_any_element()
}
