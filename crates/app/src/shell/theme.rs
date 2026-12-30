//! The database side of the design tokens: engine chips, tab kinds, environment
//! badges and connection states. The general tokens are `locus_ui::theme`,
//! re-exported here.

use gpui_kit::*;
use locus_core::connection::store::{DbKind, Env};
pub(crate) use locus_ui::theme::*;

fn hex(v: u32) -> Hsla {
    Hsla::from(rgb(v))
}

fn hexa(v: u32, a: f32) -> Hsla {
    let mut c = hex(v);
    c.a = a;
    c
}

/// Light-theme version of a mid-tone colour: more saturated, darker.
fn ink(c: Hsla) -> Hsla {
    hsla(c.h, (c.s + 0.1).min(1.0), c.l * 0.6, 1.0)
}

const TAB_COLORS: [u32; 9] = [
    0xb7aea1, 0x8fa7b3, 0xa79bbd, 0xa8a090, 0xbfa27a, 0x9fb58f, 0xc19585, 0x9aa3ad, 0x8fa7b3,
];
const DB_COLORS: [u32; 7] = [
    0xb98a62, 0xc79a5b, 0x7d96b4, 0xc46b5a, 0xa68fb0, 0x86a8a4, 0xbf7a7a,
];

/// Badge colour of engine `ix` (`EngineSpec::theme_color_index`) in the theme in use.
pub fn engine_color(ix: usize, cx: &App) -> Hsla {
    let c = hex(DB_COLORS[ix]);
    if tokens(cx).dark { c } else { ink(c) }
}

// ---- database badges (`DB` in the mockup) ----------------------------------------

/// Short label and colour of an engine badge (tokens `db`).
pub fn db_badge(kind: DbKind, mariadb: bool, cx: &App) -> (&'static str, Hsla) {
    let spec = locus_core::connection::engine::spec(kind);
    let label = if mariadb {
        spec.mariadb_badge_label.unwrap_or(spec.badge_label)
    } else {
        spec.badge_label
    };
    let color_index = if mariadb {
        spec.mariadb_theme_color_index
            .unwrap_or(spec.theme_color_index)
    } else {
        spec.theme_color_index
    };
    (label, engine_color(color_index, cx))
}

/// Size of an engine chip: box `w` x `h`, `text` px for the label
/// fallback.
#[derive(Clone, Copy)]
pub struct ChipSize {
    pub w: f32,
    pub h: f32,
    pub text: f32,
}

/// The engine chip: the engine colour's tinted box with the engine logo centred in it
/// (two thirds of the box height), or the short label for an engine without a logo.
pub fn engine_chip(kind: DbKind, mariadb: bool, size: ChipSize, cx: &App) -> AnyElement {
    let (label, color) = db_badge(kind, mariadb, cx);
    let (bg, fg) = badge_colors(color, cx);
    chip_plate(bg, fg, size)
        .font_family(crate::shell::theme::ui_mono(cx))
        .child(crate::shell::icons::engine_mark(
            kind,
            mariadb,
            chip_mark(size),
            label,
        ))
        .test_support()
        .into_any_element()
}

/// The chip of a connection with an icon of its own: that icon in place of the engine's
/// logo, on the same plate, in the connection's colour.
pub fn icon_chip(
    icon: gpui_kit::component::Icon,
    color: Hsla,
    size: ChipSize,
    cx: &App,
) -> AnyElement {
    // A custom colour can be anything: keep the icon apart from the background.
    let mut color = color;
    color.l = if tokens(cx).dark {
        color.l.max(0.6)
    } else {
        color.l.min(0.75)
    };
    let (bg, fg) = badge_colors(color, cx);
    let mark = chip_mark(size);
    chip_plate(bg, fg, size)
        .child(
            div()
                .id("own-icon")
                .flex_none()
                .size(px(mark))
                .flex()
                .items_center()
                .justify_center()
                .child(icon.size(px(mark)))
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

/// Side of the mark in a chip: two thirds of the box height.
fn chip_mark(size: ChipSize) -> f32 {
    (size.h * 2. / 3.).round()
}

fn chip_plate(bg: Hsla, fg: Hsla, size: ChipSize) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id("engine-chip")
        .flex_none()
        .w(px(size.w))
        .h(px(size.h))
        .rounded(px(crate::shell::scale::R_TAG))
        .flex()
        .items_center()
        .justify_center()
        .bg(bg)
        .text_color(fg)
        .text_size(px(size.text))
        .font_weight(FontWeight::SEMIBOLD)
}

/// Badge colours: background (colour at 15 %), text (the light tokens are already darkened).
pub fn badge_colors(c: Hsla, cx: &App) -> (Hsla, Hsla) {
    let mut bg = c;
    bg.a = if tokens(cx).dark { 0.15 } else { 0.2 };
    let fg = if tokens(cx).dark {
        c
    } else {
        hsla(c.h, (c.s + 0.1).min(1.0), (c.l * 0.62).max(0.2), 1.0)
    };
    (bg, fg)
}

// ---- tab types (`TC`) ------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[expect(dead_code, reason = "Table, Ddl, Analysis: tab types of later tasks")]
pub enum TabKind {
    Query,
    Table,
    Schema,
    History,
    Ddl,
    Script,
    Analysis,
    Settings,
    Compare,
}

impl TabKind {
    pub fn color(self, cx: &App) -> Hsla {
        let c = hex(TAB_COLORS[self as usize]);
        if tokens(cx).dark { c } else { ink(c) }
    }

    /// Icon path (mockup's `IC` glyphs, served by `icons::AppAssets`).
    pub fn icon(self) -> &'static str {
        match self {
            TabKind::Query => "app/query.svg",
            TabKind::Table => "app/table.svg",
            TabKind::Schema => "app/schema.svg",
            TabKind::History => "app/history.svg",
            TabKind::Ddl => "app/ddl.svg",
            TabKind::Script => "app/script.svg",
            TabKind::Analysis => "app/analysis.svg",
            TabKind::Settings => "app/gear.svg",
            TabKind::Compare => "app/arrow-left-right.svg",
        }
    }
}

// ---- environment badges ------------------------------------------------------------

/// Background and text colour of an environment badge.
pub fn env_colors(env: Env, cx: &App) -> (Hsla, Hsla) {
    let t = tokens(cx);
    match env {
        Env::Prod => {
            let mut bg = t.red;
            bg.a = if t.dark { 0.16 } else { 0.14 };
            (bg, t.red_text)
        }
        Env::Staging => (
            t.hv.opacity(1.2),
            hex(if t.dark { 0xcdb07a } else { 0x8f6d2a }),
        ),
        _ => (
            if t.dark {
                hexa(0xfff4e6, 0.06)
            } else {
                hexa(0x3c2814, 0.07)
            },
            t.tx3,
        ),
    }
}

// ---- connection status dots ---------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConnState {
    Ok,
    Slow,
    Connecting,
    Failed,
    Idle,
}

pub fn state_color(s: ConnState, cx: &App) -> Hsla {
    let t = tokens(cx);
    match s {
        ConnState::Ok => t.grn,
        ConnState::Slow | ConnState::Connecting => t.yel,
        ConnState::Failed => t.red,
        ConnState::Idle => t.idle,
    }
}
