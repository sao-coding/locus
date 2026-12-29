//! Settings chosen by picture (theme, window background, Space tint, new-tab position): small
//! drawings of the window in the colours the choice would give it.
use super::*;
use crate::shell::style::{Look, Sketch, sketch};

const PIC_H: f32 = 68.0;
const TINT_H: f32 = 36.0;
/// The ring of the chosen one, with its gap to the picture.
const RING: f32 = 4.0;
/// Widest a picture gets.
const PIC_MAX_W: f32 = 168.0;

/// A filled bar at `x`, `y`, `w` (shares of the parent), `h` px high.
fn bar(x: f32, y: f32, w: f32, h: f32, color: Hsla) -> Div {
    div()
        .absolute()
        .left(relative(x))
        .top(relative(y))
        .w(relative(w))
        .h(px(h))
        // A line of text in a drawing, not a UI corner (allow list of `ui/tests/radii.rs`).
        .rounded(px(2.))
        .bg(color)
}

fn fill() -> Div {
    div().absolute().inset_0()
}

/// Sidebar lines and the card with text and a button; `side` is the sidebar's share.
fn window(s: &Sketch, side: f32) -> Div {
    let t = s.tokens;
    let row = |y: f32, w: f32, h: f32, c: Hsla| bar(0.12, y, w, h, c);
    fill()
        .child(bar(0.05, 0.22, side - 0.13, 3., t.tx4))
        .child(bar(0.05, 0.40, side - 0.09, 8., t.on))
        .child(bar(0.08, 0.44, side - 0.17, 3., t.tx2))
        .child(bar(0.05, 0.66, side - 0.14, 3., t.tx4))
        .child(
            div()
                .absolute()
                .left(relative(side))
                .right(relative(0.04))
                .top(relative(0.14))
                .bottom(relative(0.10))
                .rounded(px(R_TAG))
                .border_1()
                .border_color(t.ln2)
                .bg(s.card)
                .child(row(0.18, 0.42, 3., t.tx1))
                .child(row(0.38, 0.76, 3., t.tx4))
                .child(row(0.56, 0.60, 3., t.tx4))
                .child(row(0.74, 0.26, 5., t.acc)),
        )
}

fn gradient(s: &Sketch, alpha: f32) -> Background {
    linear_gradient(
        160.,
        linear_color_stop(s.top.opacity(alpha), 0.),
        linear_color_stop(s.bottom.opacity(alpha), 1.),
    )
}

/// The theme: a light or dark window, or half of each.
fn theme_pic(v: &str, look: Look, tint: f32) -> Div {
    let one = |dark: bool| {
        let s = sketch(look, dark, tint);
        fill()
            .rounded(px(R_CONTROL))
            .bg(gradient(&s, 1.))
            .child(window(&s, 0.30))
    };
    if v != "system" {
        return one(v == "dark");
    }
    // Each half shows its side of a whole picture twice as wide as the half. Clipping is
    // square, so the half's own fill has the round corners.
    let half = |dark: bool| {
        let s = sketch(look, dark, tint);
        let whole = div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(relative(2.))
            .left(relative(if dark { -1. } else { 0. }))
            .child(window(&s, 0.30));
        let d = div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(relative(0.5))
            .left(relative(if dark { 0.5 } else { 0. }))
            .overflow_hidden()
            .bg(gradient(&s, 1.))
            .child(whole);
        if dark {
            d.rounded_r(px(R_CONTROL))
        } else {
            d.rounded_l(px(R_CONTROL))
        }
    };
    fill().child(half(false)).child(half(true))
}

/// The made-up desktop behind the window background pictures: a calm sky, a sun and land.
struct Desk {
    sky: [u32; 2],
    sun: u32,
    land: u32,
    /// The wallpaper's overall tone, all that Mica takes from it.
    tone: u32,
}
const DESK_DARK: Desk = Desk {
    sky: [0x2b3a5c, 0x55618a],
    sun: 0xd9a184,
    land: 0x3f7570,
    tone: 0x58709a,
};
const DESK_LIGHT: Desk = Desk {
    sky: [0x8eaed6, 0xc9d8ea],
    sun: 0xf0b483,
    land: 0x74a593,
    tone: 0x86a6c4,
};
const SUN_D: f32 = 30.0;
const LAND_H: f32 = 26.0;

/// The sun as the blur shows it: a soft spot without an edge.
fn glow(color: u32) -> Div {
    let c: Hsla = rgb(color).into();
    div()
        .absolute()
        .left(px(S3))
        .top(px(S3))
        .size(px(S4))
        .rounded_full()
        .shadow(vec![BoxShadow {
            color: c,
            offset: point(px(0.), px(0.)),
            blur_radius: px(S6),
            spread_radius: px(S4),
            inset: false,
        }])
}

/// The window background: a window over a desktop.
fn material_pic(m: &str, look: Look, tint: f32, dark: bool) -> Div {
    let s = sketch(look, dark, tint);
    let d = if dark { DESK_DARK } else { DESK_LIGHT };
    // The sun is on the left, behind the see-through sidebar.
    let desk = fill()
        .rounded(px(R_CONTROL))
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgb(d.sky[0]), 0.),
            linear_color_stop(rgb(d.sky[1]), 1.),
        ))
        .child(
            div()
                .absolute()
                .left(px(S2))
                .top(px(S2))
                .size(px(SUN_D))
                .rounded_full()
                .bg(rgb(d.sun)),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(px(LAND_H))
                .rounded_b(px(R_CONTROL))
                .bg(rgb(d.land)),
        );
    // What shows through: nothing, the desktop blurred, or only the wallpaper's tone.
    let (behind, alpha): (Background, f32) = match m {
        // The horizon, without its edge.
        "blur" => (
            linear_gradient(
                180.,
                linear_color_stop(rgb(d.sky[1]), 0.4),
                linear_color_stop(rgb(d.land), 0.8),
            ),
            0.42,
        ),
        "mica" => (rgb(d.tone).into(), 0.72),
        "mica_alt" => (rgb(d.tone).into(), 0.46),
        _ => (rgb(d.tone).into(), 1.0),
    };
    let window = div()
        .absolute()
        .left(relative(0.08))
        .right(relative(0.08))
        .top(relative(0.14))
        .bottom(relative(0.10))
        .child(
            fill()
                .rounded(px(R_TAG))
                .overflow_hidden()
                .bg(behind)
                .when(m == "blur", |el| el.child(glow(d.sun))),
        )
        .child(fill().rounded(px(R_TAG)).bg(gradient(&s, alpha)))
        .child(window(&s, 0.42));
    fill().child(desk).child(window)
}

/// How much of the Space colour is in the window.
fn tint_pic(tint: f32, look: Look, dark: bool) -> Div {
    let s = sketch(look, dark, tint);
    fill().rounded(px(R_CONTROL)).bg(gradient(&s, 1.)).child(
        div()
            .absolute()
            .right_0()
            .bottom_0()
            .w(relative(0.5))
            .h(relative(0.6))
            .rounded_tl(px(R_TAG))
            .rounded_br(px(R_CONTROL))
            .bg(s.card),
    )
}

/// The tab list with the new tab first or last.
fn tab_pic(top: bool, cx: &App) -> Div {
    let t = crate::shell::theme::tokens(cx);
    let new = if top { 0 } else { 2 };
    let rows = [(0.36, 0.52), (0.56, 0.60), (0.76, 0.46)];
    fill()
        .rounded(px(R_CONTROL))
        .bg(t.hv)
        .child(bar(0.12, 0.13, 0.36, 4., t.tx4))
        .child(bar(0.12, 0.26, 0.76, 1., t.ln2))
        .children(rows.iter().enumerate().map(|(i, (y, w))| {
            if i == new {
                bar(0.12, *y, 0.70, 8., t.acc)
            } else {
                bar(0.12, *y, *w, 5., t.tx5)
            }
        }))
}

impl SettingsPage {
    /// The look of the Space in use (the default one without an app, in tests).
    fn space_look(&self, cx: &App) -> Look {
        self.host
            .as_ref()
            .and_then(|h| h.upgrade())
            .map(|h| h.read(cx).space().look())
            .unwrap_or_default()
    }

    /// The choices of a picture setting, side by side.
    pub(super) fn cards(&self, ctl: Ctl, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let look = self.space_look(cx);
        let (dark, tint) = (t.dark, self.s.space_tint());
        let choices = self.choices(ctl, &self.s);
        let n = choices.len();
        // Four pictures need more room than a narrow page has.
        let cols = if n == 4 && self.width.get() < PAGE_NARROW_W * zoom(cx) {
            2
        } else {
            n
        };
        let height = if ctl == Ctl::SpaceTint { TINT_H } else { PIC_H };
        let label_of =
            SharedString::from(def(ctl).map_or_else(String::new, |d| t!(d.label).into()));
        let cards = choices.into_iter().enumerate().map(|(i, ch)| {
            let v = ch.id.split_once('-').map_or("", |(_, v)| v);
            let pic = match ctl {
                Ctl::Theme => theme_pic(v, look, tint),
                Ctl::Material => material_pic(v, look, tint, dark),
                Ctl::SpaceTint => tint_pic(TINTS[i], look, dark),
                _ => tab_pic(v == "top", cx),
            };
            let sub = (ctl == Ctl::Material).then(|| {
                let k = format!("set.mat_{v}_d");
                t!(&k).into_owned()
            });
            let apply = ch.apply.clone();
            let pic_id = SharedString::from(format!("pic-{}", ch.id));
            let on = ch.on;
            v_flex()
                .id(SharedString::from(ch.id))
                .role(Role::RadioButton)
                .aria_selected(on)
                .aria_label(SharedString::from(ch.label.clone()))
                .min_w_0()
                .gap(px(S2))
                .items_center()
                .cursor_pointer()
                .text_size(text_rem(TX_SM))
                .text_color(if on { t.tx1 } else { t.tx2 })
                .when(on, |d| d.font_weight(FontWeight::MEDIUM))
                .hover(|s| s.text_color(t.tx1))
                .on_click(cx.listener(move |this, _, _, cx| this.change(|s| apply(s), cx)))
                .child(
                    // The ring of the chosen one, with a gap to the picture.
                    div()
                        .w_full()
                        .p(px(RING - 2.))
                        .rounded(px(R_CONTROL + RING))
                        .border_2()
                        .border_color(if on { t.acc } else { transparent_black() })
                        .child(
                            div()
                                .id(pic_id)
                                .test_support()
                                .relative()
                                .w_full()
                                .h(px(height))
                                .child(pic)
                                .child(
                                    fill().rounded(px(R_CONTROL)).border_1().border_color(t.ln2),
                                ),
                        ),
                )
                .child(div().text_center().child(ch.label))
                .children(sub.map(|s| {
                    div()
                        .text_center()
                        .text_size(text_rem(TX_XS))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(t.tx3)
                        .child(s)
                }))
                .test_support()
        });
        div()
            .id(SharedString::from(format!("cards-{ctl:?}")))
            .role(Role::RadioGroup)
            .aria_label(label_of)
            .grid()
            .grid_cols(cols as u16)
            .gap(px(S4))
            .w_full()
            // The first picture starts where the text does, its ring outside.
            .ml(px(-RING))
            .max_w(px(PIC_MAX_W * cols as f32))
            .children(cards)
            .test_support()
            .into_any_element()
    }
}
