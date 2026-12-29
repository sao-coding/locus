//! Short transitions shared by the controls and the app shell. All of them are over at once
//! with "reduce motion" (the app's setting or the Windows one), and none asks for frames at rest
//! or while its element is not drawn.
use crate::theme;
use gpui_kit::base::{Transition, transition};
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, AvailableSpace, Bounds, ContentMask, Element,
    ElementId, GlobalElementId, Hsla, InspectorElementId, IntoElement, LayoutId,
    ParentElement as _, Pixels, RenderOnce, Rgba, Style, Styled, Window, div, ease_out_quint,
    percentage, px, relative, size,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Menus, toasts and other popups: quick.
pub const FAST: Duration = Duration::from_millis(130);
/// Colour changes, and things that appear or leave in place.
pub const SOFT: Duration = Duration::from_millis(220);
/// Things that move or change size (panels, sections, rows, the selected fill).
pub const NORMAL: Duration = Duration::from_millis(320);

/// Where a two-state change is now: 0 = off, 1 = on. The first call for an `id` starts at its
/// target; a later change of `on` glides there, also from the middle of the previous change.
/// Call it while rendering.
pub fn progress(
    id: impl Into<ElementId>,
    on: bool,
    time: Duration,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    glide(id, if on { 1.0 } else { 0.0 }, time, window, cx)
}

/// Like [`progress`], for a number (a width): what to draw now on the way to `target`.
/// With a zero `time` it follows at once.
pub fn glide(
    id: impl Into<ElementId>,
    target: f32,
    time: Duration,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    if theme::reduce_motion(cx) {
        return target;
    }
    let policy = Transition::new(time).ease(ease_out_quint());
    transition(id.into(), target, policy, window, cx)
}

/// The time now, on the clock the transitions run on (tests move it by hand).
pub fn now(cx: &App) -> Instant {
    cx.background_executor().now()
}

/// How far (0 to 1, eased) a change that began at `start` has come, asking for the next frame
/// until it is there. For a change that `glide` cannot hold: more than one number, or a start
/// of its own.
pub fn since(start: Instant, time: Duration, window: &Window, cx: &App) -> f32 {
    let t = now(cx).saturating_duration_since(start).as_secs_f32() / time.as_secs_f32();
    if theme::reduce_motion(cx) || t >= 1.0 {
        return 1.0;
    }
    window.request_animation_frame();
    ease_out_quint()(t)
}

/// The colour `v` of the way from `a` to `b`. A see-through end does not darken the way.
pub fn mix(a: Hsla, b: Hsla, v: f32) -> Hsla {
    if v <= 0.0 {
        return a;
    }
    if v >= 1.0 {
        return b;
    }
    let (a, b) = (Rgba::from(a), Rgba::from(b));
    let alpha = a.a + (b.a - a.a) * v;
    let channel = |x: f32, y: f32| {
        if alpha <= 0.0 {
            return y;
        }
        (x * a.a * (1.0 - v) + y * b.a * v) / alpha
    };
    Rgba {
        r: channel(a.r, b.r),
        g: channel(a.g, b.g),
        b: channel(a.b, b.b),
        a: alpha,
    }
    .into()
}

/// An element drawn from the [`progress`] of `on`, for code that has no `Window` at hand.
pub fn eased<E: IntoElement>(
    id: impl Into<ElementId>,
    on: bool,
    time: Duration,
    draw: impl FnOnce(f32) -> E + 'static,
) -> Eased {
    Eased {
        id: id.into(),
        on,
        time,
        draw: Box::new(move |v| draw(v).into_any_element()),
    }
}

/// See [`eased`].
#[derive(IntoElement)]
pub struct Eased {
    id: ElementId,
    on: bool,
    time: Duration,
    draw: Box<dyn FnOnce(f32) -> AnyElement>,
}

impl RenderOnce for Eased {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let v = progress(self.id, self.on, self.time, window, cx);
        (self.draw)(v)
    }
}

/// Fades `el` in, coming from `dy` px below its place (negative: above), the first time `id`
/// is on screen.
pub fn appear<E: IntoElement + Styled + 'static>(
    id: impl Into<ElementId>,
    dy: f32,
    el: E,
    cx: &App,
) -> AnyElement {
    if theme::reduce_motion(cx) {
        return el.into_any_element();
    }
    el.with_animation(
        id,
        Animation::new(FAST).with_easing(ease_out_quint()),
        move |el, v| {
            let el = el.opacity(v);
            if dy == 0.0 {
                el
            } else {
                el.top(px(dy * (1.0 - v)))
            }
        },
    )
    .into_any_element()
}

/// Fades `el` in each time `key` changes while it is on screen (the content under a tab
/// strip). Not the first time: what comes with a whole view is simply there.
pub fn fade_on_change<E: IntoElement + Styled + 'static>(
    id: impl Into<ElementId>,
    key: u64,
    el: E,
) -> FadeOnChange {
    let id = id.into();
    FadeOnChange {
        id,
        key,
        draw: Box::new(move |v| {
            let el = if v < 1.0 { el.opacity(v) } else { el };
            el.into_any_element()
        }),
    }
}

/// See [`fade_on_change`].
#[derive(IntoElement)]
pub struct FadeOnChange {
    id: ElementId,
    key: u64,
    draw: Box<dyn FnOnce(f32) -> AnyElement>,
}

impl RenderOnce for FadeOnChange {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = self.key;
        let state = window.use_keyed_state(self.id, cx, |_, _| (key, None::<Instant>));
        let (old, mut start) = *state.read(cx);
        if old != key {
            start = Some(now(cx));
            state.update(cx, |s, _| *s = (key, start));
        }
        let v = start.map_or(1.0, |at| since(at, SOFT, window, cx));
        (self.draw)(v)
    }
}

/// A chevron that turns from pointing right (shut) to pointing down, `v` of the way. At rest
/// each end is drawn with its own glyph.
pub fn turning_chevron(v: f32, shut: Icon, open: Icon, size: Pixels) -> Icon {
    let icon = if v >= 1.0 {
        open
    } else if v <= 0.0 {
        shut
    } else {
        shut.rotate(percentage(v / 4.0))
    };
    icon.with_size(size)
}

/// A section that opens and closes: `v` of the height of its content, the rest clipped. At 1
/// it is its content and nothing else. `height` belongs to the section and remembers how high
/// it was, so that closing starts from there in the same frame.
pub fn unfold(v: f32, height: Rc<Cell<Pixels>>, content: impl IntoElement) -> Unfold {
    let v = v.clamp(0.0, 1.0);
    // On the way the content is laid out on its own, where a flex box is only as wide as what
    // is in it: a plain block around it gives it the width of the section again.
    let content = if v < 1.0 {
        div().w_full().child(content).into_any_element()
    } else {
        content.into_any_element()
    };
    Unfold { v, height, content }
}

/// See [`unfold`].
pub struct Unfold {
    v: f32,
    height: Rc<Cell<Pixels>>,
    content: AnyElement,
}

impl IntoElement for Unfold {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Unfold {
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
        if self.v >= 1.0 {
            return (self.content.request_layout(window, cx), ());
        }
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = (self.height.get() * self.v).into();
        (window.request_layout(style, None, cx), ())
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
        if self.v >= 1.0 {
            self.height.set(bounds.size.height);
            self.content.prepaint(window, cx);
            return;
        }
        let room = size(
            AvailableSpace::Definite(bounds.size.width),
            AvailableSpace::MinContent,
        );
        let full = self.content.layout_as_root(room, window, cx).height;
        // Not known yet (first opened), or the content changed on the way.
        if self.height.replace(full) != full {
            window.request_animation_frame();
        }
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            self.content.prepaint_at(bounds.origin, window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.v >= 1.0 {
            self.content.paint(window, cx);
            return;
        }
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            self.content.paint(window, cx);
        });
    }
}
