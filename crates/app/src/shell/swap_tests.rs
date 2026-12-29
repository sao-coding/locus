//! The setting that changes which side area has the tabs: the frame of the window stays, the
//! contents change places.
use super::sides::Side;
use super::tab_menu::Cmd;
use super::ui_inspect::{
    assert_left_aligned, assert_right_aligned, assert_v_centers_aligned, bounds, sweep,
};
use super::ui_tests::{diagram, frame, in_window, locus, sqlite};
use super::{Locus, RightPanel, Shortcut, SidebarMode, scale};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, Bounds, Entity, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, PlatformInput, Point, SharedString, TestAppContext, point, px,
};
use locus_core::connection::store::DbKind;
use locus_core::connection::store::Env;
use locus_core::redis::redis::Spec;
use locus_core::workspace::spaces::TabPage;

struct App<'a> {
    cx: &'a mut TestAppContext,
    h: AnyWindowHandle,
    l: Entity<Locus>,
    w: f32,
}

impl App<'_> {
    fn open(cx: &mut TestAppContext, w: f32) -> App<'_> {
        let conns = vec![sqlite("d1", "demo", Env::Dev)];
        let (h, l) = locus(cx, w, conns, &["d1"], Some("d1"));
        App { cx, h, l, w }
    }

    fn draw(&mut self) {
        for _ in 0..3 {
            frame(self.cx, self.h);
        }
    }

    fn set(&mut self, swapped: bool) {
        self.cx
            .update(|cx| crate::settings::update(cx, |s| s.tabs_right = swapped));
        self.draw();
    }

    fn areas(&mut self, mode: SidebarMode, panel: Option<RightPanel>) {
        let l = self.l.clone();
        in_window(self.cx, self.h, |_, cx| {
            l.update(cx, |l, cx| {
                l.set_sidebar_mode(mode, cx);
                l.set_right_panel(panel, cx);
            })
        });
        self.draw();
    }

    fn find(&mut self, id: &'static str) -> Option<Bounds<Pixels>> {
        in_window(self.cx, self.h, |w, _| w.try_find(id).map(|e| e.bounds()))
    }

    fn at(&mut self, id: &'static str) -> Bounds<Pixels> {
        self.find(id).unwrap_or_else(|| panic!("no {id}"))
    }

    fn state(&mut self) -> (SidebarMode, Option<RightPanel>) {
        let l = self.l.clone();
        self.cx
            .update(|cx| (l.read(cx).sidebar, l.read(cx).right_panel))
    }

    fn perform(&mut self, s: Shortcut) {
        let l = self.l.clone();
        in_window(self.cx, self.h, |window, cx| {
            l.update(cx, |l, cx| l.perform(s, false, window, cx))
        });
        self.draw();
    }

    fn click(&mut self, id: &'static str) {
        in_window(self.cx, self.h, |w, cx| w.click(id, cx));
        self.draw();
    }

    fn send(&mut self, event: PlatformInput) {
        in_window(self.cx, self.h, |w, cx| {
            w.dispatch_event(event, cx);
        });
        self.draw();
    }

    fn clean(&mut self, what: &str) {
        // The split's resize handle overlaps its neighbour on purpose, in either layout.
        let issues = in_window(self.cx, self.h, |w, _| sweep(w, 48., 1.0));
        let issues: Vec<String> = issues
            .into_iter()
            .filter(|i| !i.contains("resizable-handle"))
            // Rows further down a scrolled list are cut by it, as they should be.
            .filter(|i| {
                !(i.starts_with("sticks out bottom")
                    && (i.contains("/tab-list/") || i.contains("/conn-list/")))
            })
            .collect();
        assert!(issues.is_empty(), "{what}:\n{}", issues.join("\n"));
    }

    fn drag(&mut self, from: Point<Pixels>, x: f32) {
        in_window(self.cx, self.h, |w, cx| {
            w.drag(from, point(px(x), from.y), cx)
        });
        self.draw();
    }

    fn drag_left(&mut self, x: f32) {
        let from = self.at("sidebar-edge").center();
        self.drag(from, x);
    }

    fn drag_right(&mut self, from_window_edge: f32) {
        // The handle straddles the area's inner edge.
        let id = if self.find("right-area").is_some() {
            "right-area"
        } else {
            "right-panel"
        };
        let area = self.at(id);
        let from = point(area.left(), area.center().y);
        let x = self.w - from_window_edge;
        self.drag(from, x);
    }

    fn widths(&mut self) -> (f32, f32) {
        let l = self.l.clone();
        self.cx
            .update(|cx| (l.read(cx).sidebar_width, l.read(cx).right_width))
    }
}

#[gpui_kit::test]
fn the_frame_stays_where_it_is(cx: &mut TestAppContext) {
    for w in [1300., 720.] {
        let mut app = App::open(cx, w);
        app.areas(SidebarMode::Full, Some(RightPanel::Schema));
        let ids = ["title-bar", "sidebar-edge", "card-header", "status-bar"];
        app.set(false);
        let before = ids.map(|id| app.find(id));
        app.set(true);
        assert_eq!(ids.map(|id| app.find(id)), before, "{w}");
        app.set(false);
        assert_eq!(ids.map(|id| app.find(id)), before, "{w}: and back");
    }
}

#[gpui_kit::test]
fn the_contents_change_places(cx: &mut TestAppContext) {
    let mut app = App::open(cx, 1300.);
    app.areas(SidebarMode::Full, Some(RightPanel::Schema));
    app.set(true);

    // The panel stands on the window where the sidebar was, under the rail's buttons.
    let (panel, rail) = (app.at("right-panel"), app.at("rail"));
    assert_eq!((panel.left(), panel.size.width), (px(0.), px(280.)));
    assert_eq!((rail.left(), rail.top()), (panel.left(), panel.top()));
    assert_eq!(rail.size.width, panel.size.width);
    // The tabs are inside the card, at its right, down to the status bar.
    let (side, area) = (app.at("sidebar"), app.at("right-area"));
    let (header, status) = (app.at("card-header"), app.at("status-bar"));
    assert_eq!(area.size.width, px(264.));
    assert_eq!(area.right(), header.right());
    assert_eq!((area.top(), area.bottom()), (header.bottom(), status.top()));
    assert_eq!(
        (side.left(), side.right()),
        (area.left() + px(1.), area.right())
    );
    assert_eq!(side.bottom(), status.top());

    let inset = px(scale::S4);
    let schema = app.at("rail-schema");
    let settings = app.at("rail-settings");
    let refresh = app.at("schema-refresh");
    assert_eq!(schema.left() - panel.left(), inset);
    assert_eq!(panel.right() - settings.right(), inset);
    in_window(app.cx, app.h, |w, _| {
        assert_right_aligned(
            &[
                ("settings", bounds(w, "rail-settings")),
                ("refresh", bounds(w, "schema-refresh")),
            ],
            0.5,
        );
        // The rail's row is level with the header's buttons beside it.
        assert_v_centers_aligned(
            &[
                ("schema", bounds(w, "rail-schema")),
                ("settings", bounds(w, "rail-settings")),
                ("left toggle", bounds(w, "panel-toggle")),
                ("right toggle", bounds(w, "toggle-sidebar")),
            ],
            0.5,
        );
        assert_left_aligned(&[("schema", bounds(w, "rail-schema"))], 0.5);
    });
    assert!(refresh.top() >= app.at("rail").bottom());
    // The buttons at the ends of the header: the left one for the left area.
    let (start, end) = (app.at("panel-toggle"), app.at("toggle-sidebar"));
    assert_eq!(start.left() - header.left(), header.right() - end.right());
}

#[gpui_kit::test]
fn both_layouts_are_clean_in_every_state(cx: &mut TestAppContext) {
    for w in [1300., 720.] {
        let mut app = App::open(cx, w);
        for swapped in [false, true] {
            app.set(swapped);
            for mode in [SidebarMode::Full, SidebarMode::Icons, SidebarMode::Hidden] {
                for panel in [Some(RightPanel::Schema), Some(RightPanel::Git), None] {
                    app.areas(mode, panel);
                    app.clean(&format!("{w} swapped {swapped} {mode:?} {panel:?}"));
                }
            }
        }
    }
}

#[gpui_kit::test]
fn each_header_button_and_shortcut_toggles_what_it_says(cx: &mut TestAppContext) {
    let mut app = App::open(cx, 1300.);
    app.areas(SidebarMode::Full, Some(RightPanel::Git));
    app.set(true);
    let git = Some(RightPanel::Git);

    // The left button: the panel, which comes back as it was.
    app.click("panel-toggle");
    assert_eq!(app.state(), (SidebarMode::Full, None));
    assert_eq!(app.find("right-panel"), None);
    assert_eq!(app.find("sidebar-edge"), None);
    assert_eq!(app.at("card-header").left(), px(scale::S4 + 1.));
    app.click("panel-toggle");
    assert_eq!(app.state(), (SidebarMode::Full, git));
    // The right button: the tabs.
    app.click("toggle-sidebar");
    assert_eq!(app.state(), (SidebarMode::Hidden, git));
    assert_eq!(app.find("sidebar"), None);
    assert_eq!(app.find("right-area"), None);
    app.click("toggle-sidebar");
    assert_eq!(app.state(), (SidebarMode::Full, git));
    // The keys keep their meaning wherever the two stand.
    app.perform(Shortcut::ToggleSidebar);
    assert_eq!(app.state(), (SidebarMode::Hidden, git));
    app.perform(Shortcut::ToggleSidebar);
    app.perform(Shortcut::ToggleSchema);
    assert_eq!(app.state(), (SidebarMode::Full, Some(RightPanel::Schema)));
    app.perform(Shortcut::ToggleSchema);
    assert_eq!(app.state(), (SidebarMode::Full, None));
}

#[gpui_kit::test]
fn each_area_keeps_its_own_width_when_dragged(cx: &mut TestAppContext) {
    let mut app = App::open(cx, 1300.);
    app.areas(SidebarMode::Full, Some(RightPanel::Schema));

    // As before: the tabs on the left, the panel on the right of the rail's side.
    app.drag_left(308.);
    app.drag_right(8. + 44. + 360.);
    assert_eq!(app.widths(), (300., 360.));

    // Swapped, the areas keep those widths, and each edge moves only its own.
    app.set(true);
    assert_eq!(app.at("right-panel").size.width, px(300.));
    assert_eq!(app.at("right-area").size.width, px(360.));
    app.drag_left(408.);
    assert_eq!(app.widths(), (400., 360.));
    app.drag_right(8. + 240.);
    assert_eq!(app.widths(), (400., 240.));
    assert_eq!(app.at("right-area").size.width, px(240.));

    // The panel stops at its narrowest, the tabs keep only their icons.
    app.drag_left(60.);
    assert_eq!(app.widths(), (200., 240.));
    assert_eq!(app.state().0, SidebarMode::Full);
    app.drag_right(60.);
    assert_eq!(app.state().0, SidebarMode::Icons);
    assert_eq!(app.at("right-area").size.width, px(56.));
    assert_eq!(app.at("sidebar").size.width, px(55.));
    // The width to come back to is the narrowest passed on the way.
    assert_eq!(app.widths(), (200., 200.));
    app.drag_right(8. + 300.);
    assert_eq!(app.state().0, SidebarMode::Full);
    assert_eq!(app.widths(), (200., 300.));
    app.clean("swapped after the drags");
}

#[gpui_kit::test]
fn pinned_tabs_still_pair_up_inside_the_card(cx: &mut TestAppContext) {
    let mut app = App::open(cx, 1300.);
    app.set(true);
    let l = app.l.clone();
    in_window(app.cx, app.h, |window, cx| {
        l.update(cx, |l, cx| {
            let first = l.space().focused_tab_id();
            l.new_tab(window, cx);
            let second = l.space().focused_tab_id();
            l.set_pinned(&first, true, cx);
            l.set_pinned(&second, true, cx);
        })
    });
    app.draw();
    let tops = in_window(app.cx, app.h, |w, _| {
        [0usize, 1].map(|i| w.find(("pin", i)).bounds().top())
    });
    assert_eq!(tops[0], tops[1], "two to a row");
}

#[gpui_kit::test]
fn page_headers_can_toggle_both_sides_when_swapped(cx: &mut TestAppContext) {
    let mut app = App::open(cx, 1300.);
    app.areas(SidebarMode::Full, Some(RightPanel::Schema));
    app.set(true);
    let l = app.l.clone();
    for page in [TabPage::Settings, TabPage::History, TabPage::Saved] {
        in_window(app.cx, app.h, |window, cx| {
            l.update(cx, |l, cx| l.open_page(page, window, cx))
        });
        app.draw();
        let header = app.at("card-header");
        let (start, end) = (app.at("panel-toggle"), app.at("toggle-sidebar"));
        assert_eq!(start.left() - header.left(), px(8.), "{page:?}");
        assert_eq!(header.right() - end.right(), px(8.), "{page:?}");
        app.clean(&format!("swapped {page:?}"));
    }
    // With the default the rail opens the panel, as before.
    app.set(false);
    assert_eq!(app.find("panel-toggle"), None);
    assert!(app.find("toggle-sidebar").is_some());
}

#[gpui_kit::test]
fn swapping_opens_the_panel_that_holds_the_buttons(cx: &mut TestAppContext) {
    let mut app = App::open(cx, 1300.);
    app.areas(SidebarMode::Full, None);
    app.perform(Shortcut::SwapSides);
    assert_eq!(app.cx.update(|cx| Locus::tabs_side(cx)), Side::Right);
    assert_eq!(app.state().1, Some(RightPanel::Schema));
    assert!(app.find("rail-settings").is_some());
    // Closed by hand it stays closed.
    app.click("panel-toggle");
    assert_eq!(app.state().1, None);
    app.perform(Shortcut::SwapSides);
    assert_eq!(app.cx.update(|cx| Locus::tabs_side(cx)), Side::Left);
    assert_eq!(app.state().1, None);
}

#[gpui_kit::test]
fn a_diagram_header_has_the_same_two_ends(cx: &mut TestAppContext) {
    let h = diagram(cx, 1300.);
    cx.update(|cx| crate::settings::update(cx, |s| s.tabs_right = true));
    frame(cx, h);
    frame(cx, h);
    in_window(cx, h, |w, _| {
        let header = bounds(w, "card-header");
        let left = bounds(w, "panel-toggle");
        let right = bounds(w, "toggle-sidebar");
        assert_eq!(left.left() - header.left(), px(8.));
        assert_eq!(header.right() - right.right(), px(8.));
    });
}

#[gpui_kit::test]
fn a_tab_dragged_from_the_right_area_reorders_and_splits(cx: &mut TestAppContext) {
    let mut app = App::open(cx, 1300.);
    app.set(true);
    let l = app.l.clone();
    let first = app.cx.update(|cx| l.read(cx).space().focused_tab_id());
    in_window(app.cx, app.h, |window, cx| {
        l.update(cx, |l, cx| l.new_tab(window, cx))
    });
    app.draw();
    let second = app.cx.update(|cx| l.read(cx).space().focused_tab_id());
    let row = |id: &str| SharedString::from(format!("tab-{id}"));
    let order = |app: &mut App, l: &Entity<Locus>| {
        app.cx.update(|cx| {
            let s = l.read(cx).space();
            s.tabs
                .iter()
                .map(|t| t.read(cx).id.clone())
                .collect::<Vec<_>>()
        })
    };

    // Onto the top of the first row: in front of it.
    in_window(app.cx, app.h, |w, cx| {
        let from = w.find(row(&second)).bounds().center();
        let to = w.find(row(&first)).bounds();
        w.drag(from, point(to.center().x, to.top() + px(3.)), cx)
    });
    app.draw();
    assert_eq!(order(&mut app, &l), [second.clone(), first.clone()]);

    // Onto the right half of the work area.
    in_window(app.cx, app.h, |w, cx| {
        let from = w.find(row(&first)).bounds().center();
        let area = bounds(w, "right-area");
        let to = point(area.left() - px(120.), area.center().y);
        w.drag(from, to, cx)
    });
    app.draw();
    let panes = app.cx.update(|cx| l.read(cx).space().panes());
    assert_eq!(panes, [second, first], "dropped on the right half");
}

#[gpui_kit::test]
fn the_dragged_tab_stays_inside_the_window(cx: &mut TestAppContext) {
    let mut app = App::open(cx, 1300.);
    app.set(true);
    let l = app.l.clone();
    let id = app.cx.update(|cx| l.read(cx).space().focused_tab_id());
    let row = SharedString::from(format!("tab-{id}"));
    // Held near the window's right edge, and over the editor.
    for x in [1270., 500.] {
        let from = in_window(app.cx, app.h, |w, _| w.find(row.clone()).bounds().center());
        let to = point(px(x), from.y);
        let button = MouseButton::Left;
        app.send(PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: from,
            click_count: 1,
            ..Default::default()
        }));
        for position in [point(from.x - px(8.), from.y), to, to] {
            app.send(PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button: Some(button),
                modifiers: Default::default(),
            }));
        }
        let ghost = app.at("tab-ghost");
        assert!(
            ghost.left() >= px(0.) && ghost.right() <= px(1300.),
            "{ghost:?}"
        );
        // Beside the pointer, not under it.
        assert!(ghost.right() < to.x || ghost.left() > to.x, "{ghost:?}");
        app.send(PlatformInput::MouseUp(MouseUpEvent {
            button,
            position: to,
            click_count: 1,
            ..Default::default()
        }));
        app.draw();
    }
}

#[gpui_kit::test]
fn wide_areas_leave_room_for_the_work_between_them(cx: &mut TestAppContext) {
    let mut app = App::open(cx, 1300.);
    for swapped in [false, true] {
        app.set(swapped);
        app.areas(SidebarMode::Full, Some(RightPanel::Schema));
        // Each edge dragged as far as it goes.
        app.drag_left(900.);
        app.drag_right(900.);
        let header = app.at("card-header");
        assert!(header.size.width >= px(240.), "{swapped}: {header:?}");
    }
    // Widths saved on a bigger window are only narrowed for drawing.
    let l = app.l.clone();
    app.cx
        .update(|cx| l.update(cx, |l, _| (l.sidebar_width, l.right_width) = (520., 640.)));
    for swapped in [false, true] {
        app.set(swapped);
        app.areas(SidebarMode::Full, Some(RightPanel::Schema));
        let header = app.at("card-header");
        assert!(header.size.width >= px(120.), "{swapped}: {header:?}");
        assert!(header.right() <= px(1300.), "{swapped}: {header:?}");
    }
    assert_eq!(app.widths(), (520., 640.), "what was saved stays");
}

#[gpui_kit::test]
fn renaming_a_tab_can_be_typed_at_once(cx: &mut TestAppContext) {
    let mut app = App::open(cx, 1300.);
    app.set(true);
    let l = app.l.clone();
    let id = app.cx.update(|cx| l.read(cx).space().focused_tab_id());
    let tab = id.clone();
    in_window(app.cx, app.h, |window, cx| {
        l.update(cx, |l, cx| l.run_tab_cmd(&tab, &Cmd::Rename, window, cx))
    });
    app.draw();
    in_window(app.cx, app.h, |w, cx| {
        w.input("XY", cx);
        w.click("redis-prompt-ok", cx);
    });
    app.draw();
    let title = app.cx.update(|cx| {
        let tab = l.read(cx).space().tab(&id, cx).unwrap();
        tab.read(cx).title.clone()
    });
    assert!(title.is_some_and(|t| t.contains("XY")), "not typed into");
}

/// Enter confirms from a one-line field; in a text area it starts a new line.
#[gpui_kit::test]
fn enter_confirms_a_prompt_unless_it_is_typed_into_a_text_area(cx: &mut TestAppContext) {
    let app = App::open(cx, 1300.);
    for multiline in [false, true] {
        let got = std::rc::Rc::new(std::cell::RefCell::new(None));
        let sent = got.clone();
        in_window(app.cx, app.h, |window, cx| {
            let field = crate::redis::Field {
                label: "Value".into(),
                value: "a".into(),
                multiline,
            };
            let ok = std::rc::Rc::new(
                move |v: Vec<String>, _: &mut gpui_kit::Window, _: &mut gpui_kit::App| {
                    *sent.borrow_mut() = Some(v)
                },
            );
            crate::redis::prompt(window, cx, "T".into(), vec![field], "OK".into(), ok);
        });
        app.cx.run_until_parked();
        crate::shell::ui_tests::frame(app.cx, app.h);
        in_window(app.cx, app.h, |w, cx| w.press("enter", cx));
        app.cx.run_until_parked();
        let open = in_window(app.cx, app.h, |w, cx| {
            use gpui_kit::component::WindowExt as _;
            w.has_active_dialog(cx)
        });
        assert_eq!((got.borrow().is_some(), open), (!multiline, multiline));
    }
}

#[gpui_kit::test]
fn a_long_connection_list_shows_that_it_goes_on(cx: &mut TestAppContext) {
    let conns: Vec<_> = (0..16)
        .map(|i| sqlite(&format!("c{i}"), "db", Env::Dev))
        .collect();
    let ids: Vec<String> = (0..16).map(|i| format!("c{i}")).collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let (h, _) = crate::shell::ui_tests::locus(cx, 1300., conns, &ids, None);
    crate::shell::ui_tests::frame(cx, h);
    in_window(cx, h, |w, _| {
        let at = |i: usize| w.find(("conn", i)).bounds();
        let list = at(0).top() + px(6.5 * (scale::H_ROW + scale::S1));
        let cut = at(6);
        assert!(cut.top() < list && cut.bottom() > list, "{cut:?} {list:?}");
    });
}

#[gpui_kit::test]
fn a_redis_page_has_the_same_two_ends(cx: &mut TestAppContext) {
    let mut c = sqlite("r1", "cache", Env::Dev);
    c.kind = DbKind::Redis;
    c.host = "127.0.0.1".into();
    let (h, l) = locus(cx, 1300., vec![c], &["r1"], Some("r1"));
    let mut app = App { cx, h, l, w: 1300. };
    app.set(true);
    let l = app.l.clone();
    in_window(app.cx, app.h, |window, cx| {
        l.update(cx, |l, cx| {
            let spec = Spec::Browser { db: 0, key: None };
            l.open_redis("r1".into(), spec, window, cx)
        })
    });
    app.draw();
    let header = app.at("card-header");
    let (start, end) = (app.at("panel-toggle"), app.at("toggle-sidebar"));
    assert_eq!(start.left() - header.left(), px(8.));
    assert_eq!(header.right() - end.right(), px(8.));
}

/// Very long connection, Space and tab names, everything PROD: nothing leaves its area or
/// breaks its row, in either layout, down to the narrowest areas.
#[gpui_kit::test]
fn long_names_stay_in_their_rows(cx: &mut TestAppContext) {
    let long = [
        "analytics_production_replica_eu_central_1_customer_orders_warehouse_primary",
        "台灣北區電子商務訂單與會員資料正式環境唯讀副本資料庫以及對帳報表專用連線請勿任意寫入",
    ];
    for w in [1300., 720.] {
        let ids: Vec<String> = (0..16).map(|i| format!("c{i}")).collect();
        let conns = (0..16)
            .map(|i| sqlite(&ids[i], &format!("{} {i}", long[i % 2]), Env::Prod))
            .collect();
        let space: Vec<&str> = ids.iter().map(String::as_str).collect();
        let (h, l) = locus(cx, w, conns, &space, Some("c0"));
        let mut app = App { cx, h, l, w };
        let l = app.l.clone();
        let tabs: Vec<String> = in_window(app.cx, app.h, |window, cx| {
            l.update(cx, |l, cx| {
                for i in 0..23 {
                    l.space_mut().name = format!("{} {i}", long[i % 2]);
                    l.push_space(window, cx);
                }
                l.space_mut().name = long[0].into();
                (0..40)
                    .map(|i| {
                        l.new_tab_on(Some(format!("c{}", i / 10)), window, cx);
                        let id = l.space().focused_tab_id();
                        let tab = l.space().tab(&id, cx).unwrap();
                        tab.update(cx, |t, _| t.title = Some(format!("{} {i}", long[i % 2])));
                        id
                    })
                    .collect()
            })
        });
        in_window(app.cx, app.h, |_, cx| {
            l.update(cx, |l, cx| {
                l.set_pinned(&tabs[0], true, cx);
                l.set_pinned(&tabs[1], true, cx);
            })
        });
        for swapped in [false, true] {
            app.set(swapped);
            for (left, right) in [(264., 264.), (180., 200.)] {
                app.areas(SidebarMode::Full, Some(RightPanel::Schema));
                app.cx.update(|cx| {
                    l.update(cx, |l, cx| {
                        (l.sidebar_width, l.right_width) = (left, right);
                        cx.notify();
                    })
                });
                app.draw();
                let what = format!("long names, {w}, swapped {swapped}, {left}/{right}");
                app.clean(&what);
                let side = app.at("sidebar");
                let inside = |b: Bounds<Pixels>, id: &str| {
                    assert!(
                        b.left() >= side.left() && b.right() <= side.right(),
                        "{what}: {id} {b:?} outside {side:?}"
                    );
                };
                let new_query = app.at("sb-new-query");
                inside(new_query, "new query");
                in_window(app.cx, app.h, |window, _| {
                    let rows = [0usize, 1, 2].map(|i| window.find(("conn", i)).bounds());
                    for row in rows {
                        inside(row, "connection");
                        assert_eq!(row.size.height, px(scale::H_ROW), "{what}");
                    }
                    let head = window.find(("tab-group", 0usize)).bounds();
                    inside(head, "group");
                    let name = window.find(("tab-group-name", 0usize)).bounds();
                    assert!(name.size.width >= px(20.), "{what}: group name {name:?}");
                    assert!(name.size.height <= head.size.height, "{what}: one line");
                    let chevron = window.find(("tab-group-chevron", 0usize)).bounds();
                    inside(chevron, "chevron");
                });
            }
            for mode in [SidebarMode::Icons, SidebarMode::Hidden] {
                app.areas(mode, Some(RightPanel::Schema));
                app.clean(&format!("long names, {w}, swapped {swapped}, {mode:?}"));
                if mode == SidebarMode::Icons {
                    in_window(app.cx, app.h, |window, _| {
                        for i in [0usize, 15] {
                            let icon = window.find(("conn-icon", i)).bounds();
                            assert_eq!(icon.size.height, px(scale::H_ROW), "icon {i} squeezed");
                        }
                    });
                }
            }
        }
    }
}

/// A split pane's head shows the connection beside a short title, and drops it whole, not down
/// to a lone dot of an ellipsis, when the title takes the room.
#[gpui_kit::gpui::test]
fn a_pane_head_shows_the_connection_only_where_it_fits(cx: &mut TestAppContext) {
    let conns = vec![sqlite("c0", "shop", Env::Local)];
    let (h, l) = locus(cx, 1300., conns, &["c0"], Some("c0"));
    let mut app = App { cx, h, l, w: 1300. };
    let l = app.l.clone();
    for (title, shown) in [("q".to_string(), true), ("long title ".repeat(20), false)] {
        in_window(app.cx, app.h, |window, cx| {
            l.update(cx, |l, cx| {
                for id in l.space().panes() {
                    let tab = l.space().tab(&id, cx).unwrap();
                    tab.update(cx, |t, _| t.title = Some(title.clone()));
                }
                if l.space().panes().len() < 2 {
                    l.perform(Shortcut::SplitRight, false, window, cx);
                    let id = l.space().focused_tab_id();
                    let tab = l.space().tab(&id, cx).unwrap();
                    tab.update(cx, |t, _| t.title = Some(title.clone()));
                }
                cx.notify();
            })
        });
        app.draw();
        in_window(app.cx, app.h, |window, _| {
            let head = window.find(("pane-head", 0usize)).bounds();
            let conn = window.find(("pane-conn", 0usize)).bounds();
            assert_eq!(
                conn.bottom() <= head.bottom() && conn.size.width >= px(scale::S8) / 2.,
                shown,
                "{title}: {conn:?} in {head:?}"
            );
        });
    }
}
