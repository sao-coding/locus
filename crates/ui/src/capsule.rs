//! Capsules: the one look of a view tab and of an item of a choice group ([`crate::seg`]).
//! The selected one has the neutral "on" fill, the others a hover fill; no underline.
//!
//! View tabs: a [`strip`] (36 px) of [`tab`]s (28 px), each optionally with a [`badge`].
//! The selected fill is one for the whole row and slides to the new choice: the row is drawn
//! by a [`Glide`], which each of its items goes through.
use crate::bartext::bar_text;
use crate::motion;
use crate::scale::*;
use crate::theme::tokens;
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::h_flex;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Div, Element, ElementId, FontWeight, GlobalElementId,
    Hsla, InspectorElementId, InteractiveElement, IntoElement, LayoutId, MouseButton,
    ParentElement, Pixels, Point, Role, SharedString, Size, Stateful,
    StatefulInteractiveElement as _, Styled, Window, div, point, px, size,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

/// Width of the focus ring. It is a border that is always there, so focus moves nothing.
pub const RING: f32 = 2.0;
/// Side padding of a view tab, the ring included.
pub const TAB_PAD: f32 = 10.0;
/// Height of a badge inside a tab.
const H_COUNT: f32 = 16.0;

/// What every capsule shares. `rest` is the text colour; the caller adds size, corner,
/// content and the click. The selected fill and its text colour are the [`Glide`]'s.
pub(crate) fn dress(el: Stateful<Div>, on: bool, rest: Hsla, cx: &App) -> Stateful<Div> {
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
    if on {
        el
    } else {
        el.text_color(rest).hover(|s| s.bg(t.hv).text_color(t.tx1))
    }
}

/// Where the selected item of a row is, and what it is filled with.
struct Lit {
    key: SharedString,
    bounds: Bounds<Pixels>,
    fill: Hsla,
}

/// One row's selected fill. Make one while rendering, give every item of the row to
/// [`Glide::item`] (or [`Glide::tab`]) and the row itself to [`Glide::row`].
pub struct Glide {
    id: SharedString,
    radius: f32,
    lit: Rc<RefCell<Option<Lit>>>,
}

impl Glide {
    /// The fill of the row called `id`, with corners of `radius`. The fill is measured by the
    /// UI tests as `{id}-fill`.
    pub fn new(id: impl Into<SharedString>, radius: f32) -> Self {
        Self {
            id: id.into(),
            radius,
            lit: Rc::default(),
        }
    }

    /// An item of the row: its text eases from `rest` to `text` as it becomes the selected
    /// one, and then `fill` is behind it.
    pub fn item<E: IntoElement + Styled + 'static>(
        &self,
        key: impl Into<SharedString>,
        on: bool,
        (rest, fill, text): (Hsla, Hsla, Hsla),
        el: E,
    ) -> AnyElement {
        let key: SharedString = key.into();
        let ink = SharedString::from(format!("{key}-ink"));
        let draw = move |window: &mut Window, cx: &mut App| {
            let v = motion::progress(ink, on, motion::SOFT, window, cx);
            // At rest the others keep the colour they have, hover and all.
            if v > 0.0 {
                el.text_color(motion::mix(rest, text, v)).into_any_element()
            } else {
                el.into_any_element()
            }
        };
        Track {
            draw: Some(Box::new(draw)),
            child: None,
            lit: on.then(|| (self.lit.clone(), key, fill)),
        }
        .into_any_element()
    }

    /// [`Glide::item`] with the colours of a view tab.
    pub fn tab<E: IntoElement + Styled + 'static>(
        &self,
        key: impl Into<SharedString>,
        on: bool,
        el: E,
        cx: &App,
    ) -> AnyElement {
        let t = tokens(cx);
        self.item(key, on, (t.tx3, t.on, t.tx1), el)
    }

    /// The row, with the fill drawn under it.
    pub fn row(self, row: impl IntoElement) -> AnyElement {
        Gliding {
            glide: self,
            row: row.into_any_element(),
        }
        .into_any_element()
    }
}

/// Colours one item and notes where the selected one was laid out. An element of its own,
/// without an id, so that the items keep theirs.
struct Track {
    draw: Option<Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>>,
    child: Option<AnyElement>,
    lit: Option<(Rc<RefCell<Option<Lit>>>, SharedString, Hsla)>,
}

impl IntoElement for Track {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Track {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let draw = self.draw.take().expect("laid out once");
        let child = self.child.insert(draw(window, cx));
        (child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some((lit, key, fill)) = self.lit.take() {
            *lit.borrow_mut() = Some(Lit { key, bounds, fill });
        }
        if let Some(child) = &mut self.child {
            child.prepaint(window, cx);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(child) = &mut self.child {
            child.paint(window, cx);
        }
    }
}

/// What a row's fill was last frame. Places are within the row, so that a row that only moved
/// or was laid out again does not slide.
#[derive(Clone)]
struct Slide {
    key: SharedString,
    at: (Point<Pixels>, Size<Pixels>),
    fill: Hsla,
    /// Where the running slide set out from, and when.
    from: Option<(Point<Pixels>, Size<Pixels>, Hsla, Instant)>,
}

impl Glide {
    /// What to draw now, given where the selected item is.
    fn step(
        &self,
        origin: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<((Point<Pixels>, Size<Pixels>), Hsla)> {
        let lit = self.lit.borrow_mut().take();
        let id = SharedString::from(format!("{}-slide", self.id));
        let state = window.use_keyed_state(id, cx, |_, _| None::<Slide>);
        // Nothing selected (or not laid out): the next choice just appears.
        let Some(lit) = lit else {
            state.update(cx, |s, _| *s = None);
            return None;
        };
        let to = (lit.bounds.origin - origin, lit.bounds.size);
        let last = state.read(cx).clone();
        let mut from = match &last {
            _ if crate::theme::reduce_motion(cx) => None,
            Some(s) if s.key != lit.key => Some((s.at.0, s.at.1, s.fill, motion::now(cx))),
            Some(s) => s.from,
            None => None,
        };
        let (mut at, mut fill) = (to, lit.fill);
        if let Some((o, s, c, start)) = from {
            let v = motion::since(start, motion::NORMAL, window, cx);
            let way = |a: Pixels, b: Pixels| a + (b - a) * v;
            at = (
                point(way(o.x, to.0.x), way(o.y, to.0.y)),
                size(way(s.width, to.1.width), way(s.height, to.1.height)),
            );
            fill = motion::mix(c, lit.fill, v);
            if v >= 1.0 {
                from = None;
            }
        }
        let key = lit.key;
        state.update(cx, |s, _| {
            *s = Some(Slide {
                key,
                at,
                fill,
                from,
            })
        });
        Some((at, fill))
    }
}

struct Gliding {
    glide: Glide,
    row: AnyElement,
}

impl IntoElement for Gliding {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Gliding {
    type RequestLayoutState = ();
    type PrepaintState = Option<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.row.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        // The items say where they are while the row is prepared.
        self.row.prepaint(window, cx);
        let ((origin, area), colour) = self.glide.step(bounds.origin, window, cx)?;
        let mut fill = div()
            .id(SharedString::from(format!("{}-fill", self.glide.id)))
            .w(area.width)
            .h(area.height)
            .rounded(px(self.glide.radius))
            .bg(colour)
            .test_support()
            .into_any_element();
        let room = size(
            AvailableSpace::Definite(area.width),
            AvailableSpace::Definite(area.height),
        );
        fill.layout_as_root(room, window, cx);
        fill.prepaint_at(bounds.origin + origin, window, cx);
        Some(fill)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        fill: &mut Option<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(fill) = fill {
            fill.paint(window, cx);
        }
        self.row.paint(window, cx);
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
    dress(el, on, t.tx3, cx).aria_label(name.into())
}

/// The count after a tab's name, in the accent's tint on the selected tab.
pub fn badge(text: impl Into<SharedString>, on: bool, cx: &App) -> motion::Eased {
    let t = tokens(cx);
    let ((bg, fg), (rest_bg, rest_fg)) = ((t.acc.opacity(0.18), t.acc_text), (t.hv, t.tx3));
    let label = bar_text(text, TX_TINY, cx).line_height(px(H_COUNT));
    motion::eased("badge", on, motion::SOFT, move |v| {
        h_flex()
            .flex_none()
            .h(px(H_COUNT))
            .px(px(S2))
            .items_center()
            .rounded(px(R_TAG))
            .bg(motion::mix(rest_bg, bg, v))
            .text_color(motion::mix(rest_fg, fg, v))
            .font_weight(FontWeight::SEMIBOLD)
            .child(label)
    })
}
