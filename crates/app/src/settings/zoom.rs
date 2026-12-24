//! Ctrl + mouse wheel over the SQL editor or the result grid: changes the font size that
//! Settings › Fonts sets for that place.
use super::page::fonts::Place;
use gpui_kit::*;

/// Touchpad scrolling that counts as one wheel notch.
const PIXELS_PER_STEP: f32 = 40.0;

/// Scrolling left over from the last events, too little for a step.
#[derive(Default)]
struct Rest {
    place: Option<Place>,
    steps: f32,
}
impl Global for Rest {}

/// Goes in as the first child of the element that shows `place`, which it covers. The kit's
/// editor and table scroll without looking at Ctrl and the table does so in the capture phase,
/// so this has to be painted, and thereby asked, before them.
pub(crate) fn wheel_zoom(place: Place) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            window.on_mouse_event(move |ev: &ScrollEvent, phase, window, cx| {
                if phase.capture() && ev.modifiers.control && hitbox.should_handle_scroll(window) {
                    cx.stop_propagation();
                    on_wheel(place, &ev.delta, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

fn on_wheel(place: Place, delta: &ScrollDelta, cx: &mut App) {
    let steps = match delta {
        ScrollDelta::Lines(d) => d.y / lines_per_notch(),
        ScrollDelta::Pixels(d) => d.y.as_f32() / PIXELS_PER_STEP,
    };
    let rest = cx.default_global::<Rest>();
    // Another place, or back the other way: start anew.
    if rest.place != Some(place) || rest.steps * steps < 0.0 {
        rest.steps = 0.0;
    }
    rest.place = Some(place);
    rest.steps += steps;
    // Three thirds of a notch are a whole one, also in floating point.
    let whole = (rest.steps + 0.001 * steps.signum()).trunc();
    if whole == 0.0 {
        return;
    }
    rest.steps -= whole;
    let (size, _, range) = place.size(super::get(cx));
    let to = (size + whole).clamp(*range.start(), *range.end());
    if to != size {
        super::update_soon(cx, |s| place.set_size(s, Some(to)));
    }
}

/// Lines GPUI reports for one wheel notch: what Windows is set to scroll by.
#[cfg(windows)]
fn lines_per_notch() -> f32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETWHEELSCROLLLINES, SystemParametersInfoW,
    };
    let mut lines = 3u32;
    // SAFETY: this call writes one u32, which `lines` has room for.
    unsafe { SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, (&raw mut lines).cast(), 0) };
    lines.max(1) as f32
}

/// Lines GPUI reports for one wheel notch.
#[cfg(not(windows))]
fn lines_per_notch() -> f32 {
    3.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::ui_tests::{frame, in_window, locus, sqlite};
    use gpui_kit::component::ActiveTheme as _;
    use gpui_kit::component::table::TableState;
    use locus_core::connection::db::{BatchBuilder, ColumnMeta};
    use locus_core::connection::store::Env;
    use locus_settings::{EDITOR_FONT_SIZES, GRID_FONT_SIZES};
    // `super::*` brings GPUI's `test` macro; plain `#[test]` must stay Rust's.
    use std::prelude::v1::test;

    /// A query tab with a long statement and a long, wide result.
    struct Fixture {
        window: AnyWindowHandle,
        tab: Entity<crate::query::tab::QueryTab>,
        table: Entity<TableState<crate::results::grid::ResultGrid>>,
    }

    impl Fixture {
        fn new(cx: &mut TestAppContext) -> Self {
            let (window, view) = locus(
                cx,
                1200.,
                vec![sqlite("d1", "demo", Env::Dev)],
                &["d1"],
                Some("d1"),
            );
            let tab = cx.update(|cx| view.read(cx).active_tab(cx));
            let table = in_window(cx, window, |window, cx| {
                let editor = tab.read(cx).editor.read(cx).state.clone();
                editor.update(cx, |e, cx| {
                    e.set_value("SELECT 1;\n".repeat(200), window, cx)
                });
                let cols = (0..30).map(|i| ColumnMeta {
                    name: format!("column_{i}"),
                    type_name: "INT".into(),
                    nullable: None,
                    origin: None,
                });
                tab.update(cx, |t, cx| t.test_push_columns(cols.collect(), window, cx));
                let table = tab.read(cx).current_table().unwrap().clone();
                let mut rows = BatchBuilder::new(30);
                for _ in 0..200 {
                    for _ in 0..30 {
                        rows.push(Some(b"1"));
                    }
                    rows.end_row();
                }
                table.update(cx, |t, cx| {
                    t.delegate_mut().push(rows.finish());
                    t.refresh(cx);
                });
                table
            });
            let f = Self { window, tab, table };
            f.settle(cx);
            f
        }

        fn settle(&self, cx: &mut TestAppContext) {
            for _ in 0..4 {
                frame(cx, self.window);
            }
        }

        /// The middle of the shown editor or grid.
        fn over(&self, place: Place, cx: &mut TestAppContext) -> Point<Pixels> {
            in_window(cx, self.window, |_, cx| match place {
                Place::Editor => {
                    let editor = self.tab.read(cx).editor.read(cx).state.clone();
                    editor.read(cx).input_bounds().center()
                }
                _ => {
                    let t = self.table.read(cx);
                    t.vertical_scroll_handle
                        .0
                        .borrow()
                        .base_handle
                        .bounds()
                        .center()
                }
            })
        }

        fn wheel(
            &self,
            at: Point<Pixels>,
            delta: ScrollDelta,
            modifiers: Modifiers,
            cx: &mut TestAppContext,
        ) {
            in_window(cx, self.window, |window, cx| {
                window.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: at,
                        ..Default::default()
                    }),
                    cx,
                );
                window.dispatch_event(
                    PlatformInput::Scroll(ScrollEvent {
                        position: at,
                        delta,
                        modifiers,
                        ..Default::default()
                    }),
                    cx,
                );
            });
            self.settle(cx);
        }

        /// (editor, grid) font sizes: set and drawn.
        fn sizes(&self, cx: &mut TestAppContext) -> (f32, f32) {
            cx.update(|cx| {
                let s = crate::settings::get(cx);
                let set = (s.editor_font_size(), s.grid_font_size());
                let drawn = (
                    cx.theme().mono_font_size.as_f32(),
                    crate::shell::theme::grid_size(cx),
                );
                assert_eq!(set, drawn);
                set
            })
        }

        /// Scroll positions of the editor and of the grid.
        fn scrolled(&self, cx: &mut TestAppContext) -> (Point<Pixels>, Point<Pixels>, Pixels) {
            in_window(cx, self.window, |_, cx| {
                let editor = self.tab.read(cx).editor.read(cx).state.clone();
                let t = self.table.read(cx);
                (
                    editor.read(cx).scroll_offset(),
                    t.vertical_scroll_handle.0.borrow().base_handle.offset(),
                    t.horizontal_scroll_handle.offset().x,
                )
            })
        }
    }

    fn notches(n: f32) -> ScrollDelta {
        ScrollDelta::Lines(point(0., n * lines_per_notch()))
    }

    fn pixels(y: f32) -> ScrollDelta {
        ScrollDelta::Pixels(point(px(0.), px(y)))
    }

    #[gpui_kit::test]
    fn ctrl_wheel_zooms_only_what_is_under_the_pointer(cx: &mut TestAppContext) {
        let f = Fixture::new(cx);
        let still = f.scrolled(cx);
        let (editor, grid) = (f.over(Place::Editor, cx), f.over(Place::Grid, cx));
        assert_eq!(f.sizes(cx), (14., 13.));
        f.wheel(editor, notches(1.), Modifiers::control(), cx);
        assert_eq!(f.sizes(cx), (15., 13.));
        f.wheel(grid, notches(-2.), Modifiers::control(), cx);
        assert_eq!(f.sizes(cx), (15., 11.));
        // Neither has scrolled as well.
        assert_eq!(f.scrolled(cx), still);
        // The sidebar and title bar have no zoom.
        f.wheel(point(px(5.), px(5.)), notches(1.), Modifiers::control(), cx);
        assert_eq!(f.sizes(cx), (15., 11.));
    }

    #[gpui_kit::test]
    fn sizes_stay_within_the_limits_of_the_settings_page(cx: &mut TestAppContext) {
        let f = Fixture::new(cx);
        for (place, range) in [
            (Place::Editor, EDITOR_FONT_SIZES),
            (Place::Grid, GRID_FONT_SIZES),
        ] {
            let at = f.over(place, cx);
            for (n, end) in [(50., *range.end()), (-50., *range.start())] {
                f.wheel(at, notches(n), Modifiers::control(), cx);
                f.wheel(at, notches(n.signum()), Modifiers::control(), cx);
                let (editor, grid) = f.sizes(cx);
                assert_eq!(if place == Place::Editor { editor } else { grid }, end);
            }
        }
    }

    #[gpui_kit::test]
    fn without_ctrl_the_wheel_scrolls(cx: &mut TestAppContext) {
        let f = Fixture::new(cx);
        let (editor, grid) = (f.over(Place::Editor, cx), f.over(Place::Grid, cx));
        let before = f.scrolled(cx);
        f.wheel(editor, notches(-1.), Modifiers::none(), cx);
        f.wheel(grid, notches(-1.), Modifiers::none(), cx);
        // The platform turns Shift + wheel into sideways lines.
        f.wheel(
            grid,
            ScrollDelta::Lines(point(-3., 0.)),
            Modifiers::shift(),
            cx,
        );
        let after = f.scrolled(cx);
        assert!(after.0.y < before.0.y, "editor");
        assert!(after.1.y < before.1.y, "grid");
        assert!(after.2 < before.2, "grid sideways");
        assert_eq!(f.sizes(cx), (14., 13.));
    }

    #[gpui_kit::test]
    fn small_touchpad_steps_add_up(cx: &mut TestAppContext) {
        let f = Fixture::new(cx);
        let at = f.over(Place::Editor, cx);
        let ctrl = Modifiers::control();
        let part = PIXELS_PER_STEP / 4.;
        for _ in 0..3 {
            f.wheel(at, pixels(part), ctrl, cx);
        }
        assert_eq!(f.sizes(cx).0, 14.);
        f.wheel(at, pixels(part), ctrl, cx);
        assert_eq!(f.sizes(cx).0, 15.);
        // Turning round does not first undo what is left over.
        f.wheel(at, pixels(3. * part), ctrl, cx);
        for _ in 0..4 {
            f.wheel(at, pixels(-part), ctrl, cx);
        }
        assert_eq!(f.sizes(cx).0, 14.);
        // Parts of a notch, as a free-spinning wheel sends them.
        for _ in 0..3 {
            f.wheel(at, notches(1. / 3.), ctrl, cx);
        }
        assert_eq!(f.sizes(cx).0, 15.);
    }

    #[gpui_kit::test]
    fn many_steps_are_saved_once_after_a_pause(cx: &mut TestAppContext) {
        let f = Fixture::new(cx);
        let at = f.over(Place::Editor, cx);
        let before = crate::settings::SAVES.get();
        for _ in 0..5 {
            f.wheel(at, notches(1.), Modifiers::control(), cx);
        }
        assert_eq!(f.sizes(cx).0, 19.);
        assert_eq!(crate::settings::SAVES.get(), before);
        cx.executor().advance_clock(crate::settings::SAVE_PAUSE);
        cx.run_until_parked();
        assert_eq!(crate::settings::SAVES.get(), before + 1);
    }
}
