//! Custom colour picker popover for a connection's accent colour.
//!
//! Replaces the kit's generic `ColorPicker` with a Locus-styled surface: a
//! smooth 2D saturation/value pad, a pill hue slider, a balanced 9×5 swatch
//! grid behind a segmented switch, a live connection badge preview, and an
//! always-visible monospace hex input with copy action. All connection colours
//! are opaque `#rrggbb` values, so no alpha channel is exposed.

use super::{CONN_COLORS, ConnForm, badge, conn_icon, parse_hex, to_hex};
use crate::shell::scale::*;
use crate::shell::theme::{tokens, ui_mono};
use crate::ui::{btn, input, seg};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{IconName, Selectable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use std::cell::Cell;
use std::rc::Rc;

/// Balanced 9-hue × 5-tone palette (light tint → vivid core → deep shade).
/// Columns: slate, red, orange, amber, green, teal, cyan, blue, violet.
pub(super) const SWATCH_GRID: [[&str; SWATCH_COLS]; SWATCH_ROWS] = [
    [
        "#cbd5e1", "#fca5a5", "#fdba74", "#fcd34d", "#86efac", "#5eead4", "#67e8f9", "#93c5fd",
        "#c4b5fd",
    ],
    [
        "#94a3b8", "#f87171", "#fb923c", "#fbbf24", "#4ade80", "#2dd4bf", "#22d3ee", "#60a5fa",
        "#a78bfa",
    ],
    [
        "#64748b", "#ef4444", "#f97316", "#f59e0b", "#10b981", "#14b8a6", "#06b6d4", "#3b82f6",
        "#8b5cf6",
    ],
    [
        "#475569", "#dc2626", "#ea580c", "#d97706", "#059669", "#0d9488", "#0891b2", "#2563eb",
        "#7c3aed",
    ],
    [
        "#334155", "#991b1b", "#9a3412", "#92400e", "#065f46", "#115e59", "#155e75", "#1e40af",
        "#5b21b6",
    ],
];

const SWATCH_COLS: usize = 9;
const SWATCH_ROWS: usize = 5;
/// Swatch cell size in the popover grid.
const SWATCH_CELL: f32 = H_COMPACT; // 24 px
const SWATCH_GAP: f32 = S2; // 4 px
/// Exact inner width so the 9×5 grid fills it edge to edge: 9×24 + 8×4 = 248 px.
const INNER_W: f32 = SWATCH_COLS as f32 * SWATCH_CELL + (SWATCH_COLS - 1) as f32 * SWATCH_GAP;
/// Exact grid height: 5×24 + 4×4 = 136 px.
const GRID_H: f32 = SWATCH_ROWS as f32 * SWATCH_CELL + (SWATCH_ROWS - 1) as f32 * SWATCH_GAP;
/// Popover outer padding and total card width (272 px).
const POP_PAD: f32 = S5;
const CARD_W: f32 = INNER_W + 2.0 * POP_PAD;
/// SV pad height matches the swatch grid's height minus the hue bar row + gap,
/// so switching tabs keeps the popover height completely steady.
const HUE_HIT_H: f32 = 18.0;
const HUE_TRACK_H: f32 = 10.0;
const HUE_THUMB: f32 = 16.0;
const HUE_INSET: f32 = HUE_THUMB / 2.0;
const PAD_H: f32 = GRID_H - HUE_HIT_H - S4; // 110 px
const PAD_KNOB: f32 = 14.0;
/// Subtle swatch border width and trigger swatch size.
const TRIGGER_SWATCH: f32 = 14.0;
/// Default accent used when no colour has been picked yet.
const DEFAULT_ACCENT: Hsla = hsla(0.6, 0.6, 0.5, 1.0);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PaletteTab {
    Custom,
    Swatches,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Drag {
    None,
    Pad,
    Hue,
}

/// Interactive state for the custom colour picker popover.
///
/// Stores `(h, s, v)` directly so dragging to black, white, or grey never
/// loses the selected hue.
pub(super) struct PaletteState {
    open: bool,
    tab: PaletteTab,
    h: f32,
    s: f32,
    v: f32,
    hex: Entity<gpui_kit::component::input::InputState>,
    hex_invalid: bool,
    copied: bool,
    drag: Drag,
    pad_bounds: Rc<Cell<Bounds<Pixels>>>,
    hue_bounds: Rc<Cell<Bounds<Pixels>>>,
    _sub: Subscription,
}

impl PaletteState {
    pub(super) fn new(
        initial: Option<Hsla>,
        window: &mut Window,
        cx: &mut Context<ConnForm>,
    ) -> Self {
        let start = initial.unwrap_or(DEFAULT_ACCENT);
        let (h, s, v) = hsla_to_hsv(start);
        let hex_text = to_hex(start).to_uppercase();
        let hex = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .default_value(hex_text)
                .placeholder("#RRGGBB")
        });
        let sub = cx.subscribe_in(
            &hex,
            window,
            |this: &mut ConnForm,
             input,
             ev: &gpui_kit::component::input::InputEvent,
             window,
             cx| {
                use gpui_kit::component::input::InputEvent;
                match ev {
                    InputEvent::Change => {
                        let raw = input.read(cx).value().to_string();
                        this.palette.on_hex_change(&raw, &mut this.color, cx);
                    }
                    InputEvent::PressEnter { .. } => {
                        let raw = input.read(cx).value().to_string();
                        this.palette.on_hex_enter(&raw, &mut this.color, window, cx);
                    }
                    _ => {}
                }
            },
        );
        Self {
            open: false,
            tab: PaletteTab::Custom,
            h,
            s,
            v,
            hex,
            hex_invalid: false,
            copied: false,
            drag: Drag::None,
            pad_bounds: Rc::default(),
            hue_bounds: Rc::default(),
            _sub: sub,
        }
    }

    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    pub(super) fn close_if_open(&mut self, cx: &mut Context<ConnForm>) -> bool {
        if !self.open {
            return false;
        }
        self.open = false;
        self.drag = Drag::None;
        self.copied = false;
        cx.notify();
        true
    }

    pub(super) fn set_open(&mut self, open: bool, cx: &mut Context<ConnForm>) {
        if self.open == open {
            return;
        }
        self.open = open;
        self.drag = Drag::None;
        self.copied = false;
        cx.notify();
    }

    /// Syncs the picker from a colour picked outside the popover (e.g. a preset swatch).
    pub(super) fn set_color(
        &mut self,
        color: Hsla,
        window: &mut Window,
        cx: &mut Context<ConnForm>,
    ) {
        let (h, s, v) = hsla_to_hsv(color);
        // Preserve the hue when jumping to a pure greyscale swatch.
        if s > 0.001 && v > 0.001 {
            self.h = h;
        }
        self.s = s;
        self.v = v;
        self.hex_invalid = false;
        self.copied = false;
        self.write_hex(to_hex(color).to_uppercase(), window, cx);
    }

    fn current(&self) -> Hsla {
        hsv_to_hsla(self.h, self.s, self.v)
    }

    fn write_hex(&self, text: String, window: &mut Window, cx: &mut App) {
        self.hex.update(cx, |s, cx| s.set_value(text, window, cx));
    }

    fn on_hex_change(
        &mut self,
        raw: &str,
        color_out: &mut Option<String>,
        cx: &mut Context<ConnForm>,
    ) {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed == "#" {
            self.hex_invalid = false;
            cx.notify();
            return;
        }
        if let Some(c) = parse_hex_loose(trimmed) {
            let (h, s, v) = hsla_to_hsv(c);
            if s > 0.001 && v > 0.001 {
                self.h = h;
            }
            self.s = s;
            self.v = v;
            self.hex_invalid = false;
            self.copied = false;
            *color_out = Some(to_hex(c));
        } else {
            self.hex_invalid = true;
        }
        cx.notify();
    }

    fn on_hex_enter(
        &mut self,
        raw: &str,
        color_out: &mut Option<String>,
        window: &mut Window,
        cx: &mut Context<ConnForm>,
    ) {
        let Some(c) = parse_hex_loose(raw) else {
            self.hex_invalid = true;
            cx.notify();
            return;
        };
        self.set_color(c, window, cx);
        *color_out = Some(to_hex(c));
        self.open = false;
        self.drag = Drag::None;
        cx.notify();
    }

    fn apply_pad_at(
        &mut self,
        pos: Point<Pixels>,
        color_out: &mut Option<String>,
        window: &mut Window,
        cx: &mut Context<ConnForm>,
    ) {
        let b = self.pad_bounds.get();
        let w = b.size.width.as_f32().max(1.0);
        let h = b.size.height.as_f32().max(1.0);
        self.s = ((pos.x - b.origin.x).as_f32() / w).clamp(0.0, 1.0);
        self.v = (1.0 - (pos.y - b.origin.y).as_f32() / h).clamp(0.0, 1.0);
        self.commit_hsv(color_out, window, cx);
    }

    fn apply_hue_at(
        &mut self,
        pos: Point<Pixels>,
        color_out: &mut Option<String>,
        window: &mut Window,
        cx: &mut Context<ConnForm>,
    ) {
        let b = self.hue_bounds.get();
        let w = (b.size.width.as_f32() - 2.0 * HUE_INSET).max(1.0);
        self.h = (((pos.x - b.origin.x).as_f32() - HUE_INSET) / w).clamp(0.0, 1.0);
        self.commit_hsv(color_out, window, cx);
    }

    fn commit_hsv(
        &mut self,
        color_out: &mut Option<String>,
        window: &mut Window,
        cx: &mut Context<ConnForm>,
    ) {
        let hex = to_hex(self.current());
        self.hex_invalid = false;
        self.copied = false;
        *color_out = Some(hex.clone());
        self.write_hex(hex.to_uppercase(), window, cx);
        cx.notify();
    }

    fn handle_drag_event(
        &mut self,
        pos: Point<Pixels>,
        released: bool,
        color_out: &mut Option<String>,
        window: &mut Window,
        cx: &mut Context<ConnForm>,
    ) -> bool {
        if self.drag == Drag::None {
            return false;
        }
        if released {
            self.drag = Drag::None;
            return true;
        }
        match self.drag {
            Drag::Pad => self.apply_pad_at(pos, color_out, window, cx),
            Drag::Hue => self.apply_hue_at(pos, color_out, window, cx),
            Drag::None => return false,
        }
        true
    }
}

/// True when `hex` is a custom colour outside the 12 preset swatches.
pub(super) fn is_custom_color(color: &Option<String>) -> bool {
    let Some(c) = color.as_deref() else {
        return false;
    };
    !CONN_COLORS.iter().any(|p| p.eq_ignore_ascii_case(c))
}

/// High-contrast check icon ink for a swatch background.
pub(super) fn check_ink(c: Hsla) -> Hsla {
    if luminance(c) > 0.36 {
        rgb(0x181614).into()
    } else {
        gpui_kit::white()
    }
}

/// Subtle hairline border for a swatch so very light or dark colours stay distinct.
pub(super) fn swatch_edge(dark: bool) -> Hsla {
    if dark {
        hsla(0., 0., 1., 0.14)
    } else {
        hsla(0., 0., 0., 0.12)
    }
}

/// Relative WCAG luminance of an opaque colour.
fn luminance(c: Hsla) -> f64 {
    let r = Rgba::from(c);
    let lin = |x: f32| {
        let v = x.clamp(0.0, 1.0) as f64;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r.r) + 0.7152 * lin(r.g) + 0.0722 * lin(r.b)
}

/// Accepts `#rgb`, `#rrggbb`, with or without a leading `#`.
pub(super) fn parse_hex_loose(raw: &str) -> Option<Hsla> {
    let s = raw.trim();
    let h = s.strip_prefix('#').unwrap_or(s);
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match h.len() {
        3 => {
            let expand = |i: usize| u8::from_str_radix(&h[i..i + 1], 16).ok().map(|v| v * 0x11);
            let r = expand(0)?;
            let g = expand(1)?;
            let b = expand(2)?;
            Some(Hsla::from(Rgba {
                r: r as f32 / 255.0,
                g: g as f32 / 255.0,
                b: b as f32 / 255.0,
                a: 1.0,
            }))
        }
        6 => parse_hex(&format!("#{h}")),
        _ => None,
    }
}

/// Converts an `Hsla` colour to HSV `(h, s, v)`, each in `0..=1`.
pub(super) fn hsla_to_hsv(c: Hsla) -> (f32, f32, f32) {
    let r = Rgba::from(c);
    let (cr, cg, cb) = (
        r.r.clamp(0.0, 1.0),
        r.g.clamp(0.0, 1.0),
        r.b.clamp(0.0, 1.0),
    );
    let max = cr.max(cg).max(cb);
    let min = cr.min(cg).min(cb);
    let delta = max - min;
    let h = if delta <= 1e-6 {
        0.0
    } else if (max - cr).abs() <= 1e-6 {
        ((cg - cb) / delta).rem_euclid(6.0) / 6.0
    } else if (max - cg).abs() <= 1e-6 {
        ((cb - cr) / delta + 2.0) / 6.0
    } else {
        ((cr - cg) / delta + 4.0) / 6.0
    };
    let s = if max <= 1e-6 { 0.0 } else { delta / max };
    (h.clamp(0.0, 1.0), s.clamp(0.0, 1.0), max.clamp(0.0, 1.0))
}

/// Converts HSV `(h, s, v)` (each in `0..=1`) to opaque `Hsla`.
pub(super) fn hsv_to_hsla(h: f32, s: f32, v: f32) -> Hsla {
    let h = h.rem_euclid(1.0) * 6.0;
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let i = h.floor() as i32 % 6;
    let f = h - h.floor();
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    let (r, g, b) = match i {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    Hsla::from(Rgba { r, g, b, a: 1.0 })
}

/// The framed trigger button matching Locus's `H_CONTROL` controls.
#[derive(IntoElement)]
struct ColorTrigger {
    accent: Hsla,
    custom_active: bool,
    hex_label: String,
    open: bool,
    selected: bool,
}

impl Selectable for ColorTrigger {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.selected
    }

    fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    fn is_open(&self) -> bool {
        self.open
    }
}

impl RenderOnce for ColorTrigger {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx);
        let active = self.custom_active;
        let open = self.open;
        let label = if active {
            self.hex_label
        } else {
            t!("conn.custom_color").into_owned()
        };
        let tip = t!("conn.custom_color").into_owned();
        let leading = if active {
            div()
                .flex_none()
                .size(px(TRIGGER_SWATCH))
                .rounded(px(R_TAG))
                .bg(self.accent)
                .border_1()
                .border_color(swatch_edge(t.dark))
                .into_any_element()
        } else {
            gpui_kit::component::Icon::new(IconName::Palette)
                .size(px(TRIGGER_SWATCH))
                .text_color(t.tx2)
                .into_any_element()
        };

        h_flex()
            .id("conn-color-custom")
            .h(px(H_CONTROL))
            .px(px(S3))
            .gap(px(S2))
            .items_center()
            .rounded(px(R_CONTROL))
            .border_1()
            .border_color(if active { t.tx } else { t.ln2 })
            .bg(if open || active {
                t.on
            } else {
                gpui_kit::transparent_black()
            })
            .cursor_pointer()
            .hover(|s| s.bg(if open || active { t.on } else { t.hv }))
            .role(Role::Button)
            .aria_expanded(open)
            .aria_label(tip.clone())
            .tooltip(move |w, cx| crate::shell::style::Tip::new(tip.clone()).build(w, cx))
            .child(leading)
            .child(
                crate::shell::bar_text(label, TX_XS, cx)
                    .flex_none()
                    .when(active, |d| d.font_family(ui_mono(cx)).text_color(t.tx1))
                    .when(!active, |d| d.text_color(t.tx)),
            )
            .child(
                crate::shell::icons::icon("caret-down")
                    .size(px(12.))
                    .text_color(t.tx3),
            )
            .test_support()
    }
}

impl ConnForm {
    /// Renders the custom colour picker trigger and its Locus-styled popover.
    pub(super) fn render_custom_color_picker(&self, cx: &mut Context<Self>) -> AnyElement {
        let accent = self.accent();
        let custom_active = is_custom_color(&self.color);
        let hex_label = to_hex(accent).to_uppercase();
        let open = self.palette.is_open();
        let form = cx.entity();
        let form_for_open = form.clone();

        Popover::new("conn-color-popover")
            .appearance(false)
            .anchor(Anchor::BottomRight)
            .offset(px(S2))
            .open(open)
            .on_open_change(move |next: &bool, _, cx| {
                let next = *next;
                form_for_open.update(cx, |this, cx| this.palette.set_open(next, cx));
            })
            .trigger(ColorTrigger {
                accent,
                custom_active,
                hex_label,
                open,
                selected: custom_active,
            })
            .content(move |_, _, cx| {
                let (tab, h, s, v, hex, invalid, copied, pad_bounds, hue_bounds) = {
                    let f = form.read(cx);
                    (
                        f.palette.tab,
                        f.palette.h,
                        f.palette.s,
                        f.palette.v,
                        f.palette.hex.clone(),
                        f.palette.hex_invalid,
                        f.palette.copied,
                        f.palette.pad_bounds.clone(),
                        f.palette.hue_bounds.clone(),
                    )
                };
                let (live_color, live_hex, name, icon_name) = {
                    let f = form.read(cx);
                    let c = f.accent();
                    let n = f.name.read(cx).value().to_string();
                    let n = if n.trim().is_empty() {
                        t!("conn.preview_name").into_owned()
                    } else {
                        n
                    };
                    (c, to_hex(c).to_uppercase(), n, f.icon.clone())
                };

                let t = tokens(cx);
                let tabs = [
                    (
                        "conn-color-tab-custom",
                        t!("conn.color_picker_tab").into_owned(),
                        PaletteTab::Custom,
                    ),
                    (
                        "conn-color-tab-swatches",
                        t!("conn.color_swatches_tab").into_owned(),
                        PaletteTab::Swatches,
                    ),
                ];
                let seg_items: Vec<seg::SegItem> = tabs
                    .into_iter()
                    .map(|(id, label, target)| {
                        let form = form.clone();
                        seg::SegItem::new(
                            id,
                            label,
                            tab == target,
                            Rc::new(move |_, _, cx| {
                                form.update(cx, |this, cx| {
                                    this.palette.tab = target;
                                    this.palette.drag = Drag::None;
                                    cx.notify();
                                });
                            }),
                        )
                    })
                    .collect();

                let body = match tab {
                    PaletteTab::Custom => {
                        render_custom_tab(form.clone(), h, s, v, pad_bounds, hue_bounds, cx)
                    }
                    PaletteTab::Swatches => render_swatches_tab(form.clone(), &live_hex, cx),
                };

                let copy_label = if copied {
                    t!("conn.color_copied").into_owned()
                } else {
                    t!("conn.color_copy").into_owned()
                };
                let copy_icon = if copied {
                    crate::shell::icons::icon("check").text_color(t.grn)
                } else {
                    crate::shell::icons::icon("copy").text_color(t.tx2)
                };
                let copy_hex = live_hex;
                let form_copy = form.clone();

                let footer = h_flex()
                    .w_full()
                    .gap(px(S3))
                    .items_center()
                    .child(badge(&name, live_color, conn_icon(&icon_name), H_CONTROL))
                    .child(
                        div().flex_1().min_w_0().child(
                            input::field(&hex)
                                .id("conn-color-hex")
                                .font_family(ui_mono(cx))
                                .when(invalid, |f| f.border_color(t.red)),
                        ),
                    )
                    .child(
                        btn::icon("conn-color-copy", copy_icon)
                            .secondary()
                            .tooltip(copy_label.clone())
                            .accessibility_label(copy_label)
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy_hex.clone()));
                                form_copy.update(cx, |this, cx| {
                                    this.palette.copied = true;
                                    cx.notify();
                                });
                            }),
                    );

                v_flex()
                    .id("conn-color-panel")
                    .w(px(CARD_W))
                    .p(px(POP_PAD))
                    .gap(px(S4))
                    .rounded(px(R_SURFACE))
                    .bg(t.pop)
                    .border_1()
                    .border_color(t.ln2)
                    .shadow_lg()
                    .occlude()
                    .child(seg::seg_fill(seg_items, cx))
                    .child(body)
                    .child(div().h(px(1.)).w_full().bg(t.ln))
                    .child(footer)
                    .test_support()
                    .into_any_element()
            })
            .into_any_element()
    }
}

fn drag_listener(form: Entity<ConnForm>, bounds: Rc<Cell<Bounds<Pixels>>>) -> impl IntoElement {
    let weak = form.downgrade();
    canvas(
        move |b, _, _| bounds.set(b),
        move |_, _, window, _| {
            let e = weak.clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble {
                    let held = ev.pressed_button == Some(MouseButton::Left);
                    if let Ok(true) = e.update(cx, |this, cx| {
                        this.palette.handle_drag_event(
                            ev.position,
                            !held,
                            &mut this.color,
                            window,
                            cx,
                        )
                    }) {
                        cx.stop_propagation();
                    }
                }
            });
            let e = weak;
            window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && ev.button == MouseButton::Left
                    && let Ok(true) = e.update(cx, |this, cx| {
                        this.palette.handle_drag_event(
                            ev.position,
                            true,
                            &mut this.color,
                            window,
                            cx,
                        )
                    })
                {
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

fn knob_shadow() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: hsla(0., 0., 0., 0.30),
        offset: point(px(0.), px(1.)),
        blur_radius: px(4.),
        spread_radius: px(0.),
        inset: false,
    }]
}

fn render_custom_tab(
    form: Entity<ConnForm>,
    h: f32,
    s: f32,
    v: f32,
    pad_bounds: Rc<Cell<Bounds<Pixels>>>,
    hue_bounds: Rc<Cell<Bounds<Pixels>>>,
    cx: &App,
) -> AnyElement {
    let t = tokens(cx);
    let pure_hue = hsv_to_hsla(h, 1.0, 1.0);
    let current = hsv_to_hsla(h, s, v);
    let knob_x = s * INNER_W - PAD_KNOB / 2.0;
    let knob_y = (1.0 - v) * PAD_H - PAD_KNOB / 2.0;

    let form_pad = form.clone();
    let pad = div()
        .id("conn-color-pad")
        .relative()
        .w(px(INNER_W))
        .h(px(PAD_H))
        .cursor(CursorStyle::Crosshair)
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(R_CONTROL))
                .overflow_hidden()
                .bg(linear_gradient(
                    90.,
                    linear_color_stop(gpui_kit::white(), 0.),
                    linear_color_stop(pure_hue, 1.),
                ))
                .child(div().absolute().inset_0().bg(linear_gradient(
                    180.,
                    linear_color_stop(gpui_kit::transparent_black(), 0.),
                    linear_color_stop(gpui_kit::black(), 1.),
                )))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(R_CONTROL))
                        .border_1()
                        .border_color(swatch_edge(t.dark)),
                ),
        )
        .child(drag_listener(form.clone(), pad_bounds))
        .child(
            div()
                .absolute()
                .left(px(knob_x))
                .top(px(knob_y))
                .size(px(PAD_KNOB))
                .rounded_full()
                .bg(current)
                .border_2()
                .border_color(gpui_kit::white())
                .shadow(knob_shadow()),
        )
        .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            window.prevent_default();
            form_pad.update(cx, |this, cx| {
                this.palette.drag = Drag::Pad;
                this.palette
                    .apply_pad_at(ev.position, &mut this.color, window, cx);
            });
        })
        .test_support();

    // Smooth 6-stop hue spectrum track.
    let mut track = h_flex()
        .w_full()
        .h(px(HUE_TRACK_H))
        .rounded(px(pill(HUE_TRACK_H)))
        .overflow_hidden();
    for k in 0..6 {
        let a = hsv_to_hsla(k as f32 / 6.0, 1.0, 1.0);
        let b = hsv_to_hsla((k + 1) as f32 / 6.0, 1.0, 1.0);
        track = track.child(div().flex_1().h_full().bg(linear_gradient(
            90.,
            linear_color_stop(a, 0.),
            linear_color_stop(b, 1.),
        )));
    }
    let hue_x = HUE_INSET + h * (INNER_W - 2.0 * HUE_INSET) - HUE_THUMB / 2.0;
    let form_hue = form.clone();
    let hue = div()
        .id("conn-color-hue")
        .relative()
        .w(px(INNER_W))
        .h(px(HUE_HIT_H))
        .flex()
        .items_center()
        .cursor(CursorStyle::PointingHand)
        .child(
            div()
                .relative()
                .w_full()
                .h(px(HUE_TRACK_H))
                .child(track)
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(pill(HUE_TRACK_H)))
                        .border_1()
                        .border_color(swatch_edge(t.dark)),
                ),
        )
        .child(drag_listener(form, hue_bounds))
        .child(
            div()
                .absolute()
                .left(px(hue_x))
                .top(px((HUE_HIT_H - HUE_THUMB) / 2.0))
                .size(px(HUE_THUMB))
                .rounded_full()
                .bg(pure_hue)
                .border_2()
                .border_color(gpui_kit::white())
                .shadow(knob_shadow()),
        )
        .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            window.prevent_default();
            form_hue.update(cx, |this, cx| {
                this.palette.drag = Drag::Hue;
                this.palette
                    .apply_hue_at(ev.position, &mut this.color, window, cx);
            });
        })
        .test_support();

    v_flex()
        .w(px(INNER_W))
        .h(px(GRID_H))
        .gap(px(S4))
        .child(pad)
        .child(hue)
        .into_any_element()
}

fn render_swatches_tab(form: Entity<ConnForm>, current_hex: &str, cx: &App) -> AnyElement {
    let t = tokens(cx);
    let edge = swatch_edge(t.dark);
    let mut grid = v_flex()
        .id("conn-color-grid")
        .w(px(INNER_W))
        .h(px(GRID_H))
        .gap(px(SWATCH_GAP))
        .test_support();
    for (r, row) in SWATCH_GRID.iter().enumerate() {
        let mut line = h_flex().gap(px(SWATCH_GAP)).items_center();
        for (c_ix, hex) in row.iter().enumerate() {
            let color = parse_hex(hex).expect("valid swatch hex");
            let selected = current_hex.eq_ignore_ascii_case(hex);
            let h = (*hex).to_string();
            let form = form.clone();
            line = line.child(
                div()
                    .id(("conn-palette-swatch", r * SWATCH_COLS + c_ix))
                    .size(px(SWATCH_CELL))
                    .rounded(px(R_TAG))
                    .bg(color)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .border_1()
                    .border_color(if selected { t.tx } else { edge })
                    .hover(|s| s.border_color(t.tx2))
                    .tooltip({
                        let tip = h.to_uppercase();
                        move |w, cx| crate::shell::style::Tip::new(tip.clone()).build(w, cx)
                    })
                    .when(selected, |d| {
                        d.child(
                            crate::shell::icons::icon("check")
                                .size(px(12.))
                                .text_color(check_ink(color)),
                        )
                    })
                    .on_click(move |_, window, cx| {
                        let h = h.clone();
                        form.update(cx, |this, cx| {
                            this.color = Some(h);
                            this.palette.set_color(color, window, cx);
                            this.palette.set_open(false, cx);
                        });
                    })
                    .test_support(),
            );
        }
        grid = grid.child(line);
    }
    grid.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{
        CONN_COLORS, SWATCH_GRID, check_ink, hsla_to_hsv, hsv_to_hsla, is_custom_color, parse_hex,
        parse_hex_loose, rgb, to_hex,
    };

    #[test]
    fn hex_loose_accepts_short_and_full_forms() {
        let expected = parse_hex("#ff8800").unwrap();
        assert_eq!(to_hex(parse_hex_loose("#f80").unwrap()), to_hex(expected));
        assert_eq!(to_hex(parse_hex_loose("f80").unwrap()), to_hex(expected));
        assert_eq!(to_hex(parse_hex_loose("FF8800").unwrap()), to_hex(expected));
        assert_eq!(
            to_hex(parse_hex_loose(" #ff8800 ").unwrap()),
            to_hex(expected)
        );
        for bad in ["", "#", "#12", "#12345", "#1234567", "#zzzzzz", "red"] {
            assert!(parse_hex_loose(bad).is_none(), "{bad} should be rejected");
        }
    }

    #[test]
    fn hsv_round_trips_colors() {
        for hex in CONN_COLORS {
            let c = parse_hex(hex).unwrap();
            let (h, s, v) = hsla_to_hsv(c);
            let back = hsv_to_hsla(h, s, v);
            assert_eq!(to_hex(back), *hex, "{hex}");
        }
        for row in SWATCH_GRID {
            for hex in row {
                let c = parse_hex(hex).unwrap();
                let (h, s, v) = hsla_to_hsv(c);
                let back = hsv_to_hsla(h, s, v);
                assert_eq!(to_hex(back), hex, "{hex}");
            }
        }
    }

    #[test]
    fn custom_color_detection_matches_presets() {
        assert!(!is_custom_color(&None));
        assert!(!is_custom_color(&Some(CONN_COLORS[0].into())));
        assert!(!is_custom_color(&Some(CONN_COLORS[0].to_uppercase())));
        assert!(is_custom_color(&Some("#123456".into())));
    }

    #[test]
    fn check_ink_picks_readable_contrast() {
        assert_eq!(check_ink(parse_hex("#1e40af").unwrap()), gpui_kit::white());
        assert_eq!(
            check_ink(parse_hex("#f8fafc").unwrap()),
            rgb(0x181614).into()
        );
        assert_eq!(
            check_ink(parse_hex("#84cc16").unwrap()),
            rgb(0x181614).into()
        );
    }
}
