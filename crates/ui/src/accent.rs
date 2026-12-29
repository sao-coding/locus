//! Every accent colour, derived from one hue and saturation (the active Space's).
//!
//! Lightness is chosen here, not by the Space: the fill moves as little as it has to until
//! its text reads at 4.5 : 1 (also while hovered and pressed) and the fill itself shows on
//! the card at 3 : 1. The accent as text gets 4.5 : 1 on the window and card surfaces.

use crate::theme::Tokens;
use gpui_kit::*;

/// Hue and saturation (0..1) of the accent until a Space sets its own: orange.
pub const DEFAULT_SEED: (f32, f32) = (0.067, 0.55);

/// Dark ink for text on a light accent.
const INK: u32 = 0x1a1410;

/// Hover is one step lighter than the fill, pressed one step darker.
const HOVER: f32 = 0.05;
const PRESSED: f32 = 0.06;

/// A little over WCAG's 4.5 : 1, so rounding to 8-bit colours cannot drop below it.
const TEXT: f32 = 4.55;
/// Contrast of a fill, stroke or icon against its surface.
const SHAPE: f32 = 3.0;

fn luminance(c: Hsla) -> f32 {
    let c = Rgba::from(c);
    let lin = |v: f32| {
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

/// WCAG contrast ratio (1..21) of two opaque colours.
pub fn contrast(a: Hsla, b: Hsla) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// `over` at alpha `a` on the opaque `under`.
pub(crate) fn blend(over: Hsla, a: f32, under: Hsla) -> Hsla {
    let (o, u) = (Rgba::from(over), Rgba::from(under));
    let mix = |o: f32, u: f32| o * a + u * (1.0 - a);
    Hsla::from(Rgba {
        r: mix(o.r, u.r),
        g: mix(o.g, u.g),
        b: mix(o.b, u.b),
        a: 1.0,
    })
}

/// The surfaces accent text stands on: cards, popups and the window, plain and with the
/// Space tint at its default strength (the card's also at its strongest).
pub(crate) fn surfaces(t: &Tokens, (h, s): (f32, f32)) -> Vec<Hsla> {
    let tint = hsla(h, if t.dark { s * 0.75 } else { s }, 0.5, 1.0);
    let window = if t.dark { 0.18 } else { 0.12 };
    vec![
        t.main,
        t.ed,
        t.panel,
        t.pop,
        t.win,
        blend(tint, 0.12, t.main),
        blend(tint, 0.12, t.panel),
        blend(tint, 0.12, t.pop),
        blend(tint, window, t.win),
    ]
}

/// Puts the accent of `seed` into `t`, for its light or dark theme.
pub(crate) fn paint(t: &mut Tokens, seed: (f32, f32)) {
    let (h, s) = (seed.0.rem_euclid(1.0), seed.1.clamp(0.0, 1.0));
    // A Space colour is a soft tint; a button needs more of it. Grey stays grey.
    let sat = (s * 1.5).min(0.85);
    let shade = |l: f32| hsla(h, sat, l.clamp(0.0, 1.0), 1.0);
    let under = surfaces(t, (h, s));

    // The fill and its text: the lightness nearest to the usual one that works with dark
    // ink or with white. Each theme leans to one of them when both are close.
    let base = if t.dark { 0.58 } else { 0.50 };
    let ink = Hsla::from(rgb(INK));
    let mut best: Option<(f32, f32, Hsla)> = None;
    for (fg, preferred) in [(ink, t.dark), (gpui_kit::white(), !t.dark)] {
        let penalty = if preferred { 0.0 } else { 0.06 };
        let fits = |l: f32| {
            [l, l + HOVER, l - PRESSED]
                .into_iter()
                .all(|l| contrast(fg, shade(l)) >= TEXT)
                && [under[0], under[5]]
                    .into_iter()
                    .all(|bg| contrast(shade(l), bg) >= SHAPE)
        };
        let found = (0..=100)
            .flat_map(|i| [i as f32 * 0.005, -(i as f32) * 0.005])
            .find(|d| fits(base + d));
        if let Some(d) = found {
            let score = d.abs() + penalty;
            if best.is_none_or(|b| score < b.0) {
                best = Some((score, base + d, fg));
            }
        }
    }
    // Some lightness always fits (tested over the colour wheel).
    let (_, l, fg) = best.unwrap_or((0.0, base, ink));

    // As text: from the usual lightness away from the surfaces until it reads on all of
    // them, and on the tinted chips it labels.
    let (start, step) = if t.dark {
        (0.61, 0.005)
    } else {
        (0.37, -0.005)
    };
    let text = (0..=130)
        .map(|i| shade(start + step * i as f32))
        .find(|&c| {
            under.iter().all(|&bg| contrast(c, bg) >= TEXT)
                && [t.main, t.panel, t.pop]
                    .into_iter()
                    .all(|bg| contrast(c, blend(shade(l), 0.16, bg)) >= TEXT)
        })
        .unwrap_or(t.tx1);

    let acc = shade(l);
    t.acc = acc;
    t.acc_hover = shade(l + HOVER);
    t.acc_active = shade(l - PRESSED);
    t.acc_text = text;
    t.acc_fg = fg;
    t.sel = acc.opacity(if t.dark { 0.16 } else { 0.14 });
    t.sel_ring = acc.opacity(0.70);
    t.focus = acc.opacity(0.55);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tokens_for;
    // `super::*` brings GPUI's `test` macro; these are plain tests.
    use std::prelude::v1::test;

    fn check(seed: (f32, f32), name: &str) {
        for dark in [true, false] {
            let t = tokens_for(dark, seed);
            let at = format!("{name} {seed:?} dark={dark}");
            for (state, fill) in [
                ("rest", t.acc),
                ("hover", t.acc_hover),
                ("pressed", t.acc_active),
            ] {
                let r = contrast(t.acc_fg, fill);
                assert!(r >= 4.5, "{at}: text on the {state} fill {r:.2}");
            }
            let under = surfaces(&t, (seed.0, seed.1.clamp(0.0, 1.0)));
            for (i, &bg) in under.iter().enumerate() {
                let r = contrast(t.acc_text, bg);
                assert!(r >= 4.5, "{at}: accent text on surface {i} {r:.2}");
            }
            let r = contrast(t.acc, t.main);
            assert!(r >= 3.0, "{at}: fill on the card {r:.2}");
            // Editor selection keeps the text readable.
            let r = contrast(t.tx, blend(t.acc, 0.28, t.main));
            assert!(r >= 4.5, "{at}: text on a selection {r:.2}");
        }
    }

    #[test]
    fn whole_wheel_reads_in_both_themes() {
        for h in 0..72 {
            for s in [0.0, 0.05, 0.22, 0.4, 0.6, 0.8, 1.0] {
                check((h as f32 / 72.0, s), "wheel");
            }
        }
    }

    #[test]
    fn hard_colours_read() {
        for (name, c) in [
            ("pale yellow", 0xfff9c4_u32),
            ("near black", 0x050208),
            ("near white", 0xfdfcff),
            ("grey", 0x808080),
            ("pure yellow", 0xffff00),
            ("pure blue", 0x0000ff),
        ] {
            let c = Hsla::from(rgb(c));
            check((c.h, c.s), name);
        }
        check(DEFAULT_SEED, "default");
    }

    #[test]
    fn accent_keeps_the_hue() {
        for dark in [true, false] {
            let blue = tokens_for(dark, (0.60, 0.58));
            let green = tokens_for(dark, (0.38, 0.42));
            assert!((blue.acc.h - 0.60).abs() < 0.01);
            assert!((green.acc.h - 0.38).abs() < 0.01);
            // Status colours are not the Space's.
            assert_eq!(blue.red, green.red);
            assert_eq!(blue.yel, green.yel);
            assert_eq!(blue.grn, green.grn);
        }
    }
}
