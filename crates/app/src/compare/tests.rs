//! UI integration tests for the "Compare structure" page tab: opening with no
//! target, picking a target, ticking (including mixed table checkbox), swapping,
//! SQL preview, opening a query tab without running it, restored tabs not
//! auto-connecting, and layout / alignment assertions.

use super::load::LoadedCompare;
use super::*;
use crate::shell::ui_inspect::{assert_clean, assert_v_centers_aligned, bounds, dump_to_file};
use crate::shell::ui_tests::{
    frame, in_window, locus, painted_baseline, sqlite, text_named, with_fallback_text,
};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, TestAppContext};
use locus_core::connection::db::{StructColumn, StructForeignKey, StructIndex};
use locus_core::connection::schema_diff::{SchemaSnapshot, TableDef};
use locus_core::connection::store::{DbKind, Env};
use std::prelude::v1::test;

fn col(name: &str, ty: &str, nullable: bool, default: Option<&str>, pk: bool) -> StructColumn {
    StructColumn {
        name: name.into(),
        type_name: ty.into(),
        nullable,
        default: default.map(str::to_string),
        primary_key: pk,
        auto_increment: false,
        comment: None,
        extra: None,
    }
}

fn tbl(name: &str, columns: Vec<StructColumn>) -> TableDef {
    TableDef {
        name: name.into(),
        columns,
        indexes: Vec::new(),
        foreign_keys: Vec::new(),
        checks: Vec::new(),
        detail_loaded: true,
        fks_loaded: true,
        detail_error: None,
        detail_truncated: false,
    }
}

fn sample_loaded(source_kind: DbKind, target_kind: DbKind) -> LoadedCompare {
    let mut s_orders = tbl(
        "orders",
        vec![
            col("id", "bigint", false, None, true),
            col("coupon_id", "bigint", true, None, false),
            col("amount", "decimal(12,2)", false, None, false),
            col("status", "varchar(20)", false, Some("'pending'"), false),
            col("note", "varchar(200)", true, None, false),
        ],
    );
    s_orders.indexes = vec![
        StructIndex {
            name: "PRIMARY".into(),
            columns: vec!["id".into()],
            unique: true,
            primary: true,
            kind: "BTREE".into(),
        },
        StructIndex {
            name: "idx_status".into(),
            columns: vec!["status".into()],
            unique: false,
            primary: false,
            kind: "BTREE".into(),
        },
    ];
    s_orders.foreign_keys = vec![StructForeignKey {
        name: "fk_orders_coupon".into(),
        schema: "shop".into(),
        table: "orders".into(),
        columns: vec!["coupon_id".into()],
        ref_schema: "shop".into(),
        ref_table: "coupons".into(),
        ref_columns: vec!["id".into()],
        on_delete: "NO ACTION".into(),
        on_update: "NO ACTION".into(),
    }];
    let s_coupons = tbl(
        "coupons",
        vec![
            col("id", "bigint", false, None, true),
            col("code", "varchar(32)", false, None, false),
        ],
    );
    let s_same = tbl("products", vec![col("id", "bigint", false, None, true)]);

    let mut t_orders = tbl(
        "orders",
        vec![
            col("id", "bigint", false, None, true),
            col("amount", "decimal(10,2)", false, None, false),
            col("status", "varchar(20)", true, None, false),
            col("note", "varchar(500)", true, None, false),
            col("legacy_no", "varchar(30)", true, None, false),
        ],
    );
    t_orders.indexes = vec![
        StructIndex {
            name: "PRIMARY".into(),
            columns: vec!["id".into()],
            unique: true,
            primary: true,
            kind: "BTREE".into(),
        },
        StructIndex {
            name: "idx_legacy".into(),
            columns: vec!["legacy_no".into()],
            unique: false,
            primary: false,
            kind: "BTREE".into(),
        },
    ];
    let t_bak = tbl(
        "orders_bak_2024",
        vec![col("id", "bigint", false, None, true)],
    );

    LoadedCompare {
        source_kind,
        target_kind,
        target_version: Some("8.0.35".into()),
        source: SchemaSnapshot {
            schema: "shop".into(),
            tables: vec![s_orders, s_coupons, s_same.clone()],
            ..Default::default()
        },
        target: SchemaSnapshot {
            schema: "shop".into(),
            tables: vec![t_orders, t_bak, s_same],
            ..Default::default()
        },
    }
}

fn open_compare(
    cx: &mut TestAppContext,
    w: f32,
) -> (AnyWindowHandle, Entity<Locus>, Entity<ComparePage>) {
    let mut c1 = sqlite("c1", "Orders Dev", Env::Dev);
    c1.kind = DbKind::Mysql;
    let mut c2 = sqlite("c2", "Orders Prod", Env::Prod);
    c2.kind = DbKind::Mysql;
    let (h, view) = locus(cx, w, vec![c1, c2], &["c1", "c2"], Some("c1"));
    in_window(cx, h, |window, cx| {
        view.update(cx, |l, cx| {
            l.open_schema_compare("c1".into(), "shop".into(), window, cx);
        });
    });
    for _ in 0..3 {
        frame(cx, h);
    }
    let page = view.read_with(cx, |l, cx| {
        l.active_tab(cx)
            .read(cx)
            .pageslot
            .view
            .clone()
            .unwrap()
            .downcast::<ComparePage>()
            .unwrap()
    });
    (h, view, page)
}

fn click(cx: &mut TestAppContext, h: AnyWindowHandle, id: &str) {
    let id = SharedString::from(id.to_string());
    in_window(cx, h, |w, cx| w.click(id, cx));
    for _ in 0..3 {
        frame(cx, h);
    }
}

#[gpui_kit::test]
fn opens_without_target_then_picks_swaps_ticks_and_opens_query_without_running(
    cx: &mut TestAppContext,
) {
    let (h, locus_ent, page) = open_compare(cx, 1180.);

    // Initially no target chosen: empty state prompt is shown.
    in_window(cx, h, |w, _| {
        assert!(w.try_find("cmp-empty").is_some());
        assert!(w.try_find("cmp-choose-target").is_some());
        assert_clean(w, "compare-no-target");
    });

    // Inject loaded schemas as target picker finishes (avoids real network/MySQL).
    page.update(cx, |p, cx| {
        p.set_schemas(
            "c2".into(),
            SchemaListState::Loaded(vec!["shop".into()]),
            cx,
        );
        p.set_side(PickerSide::Target, ("c2".into(), "shop".into()), cx);
        let read_id = p.read_id;
        p.apply_loaded(read_id, Ok(sample_loaded(DbKind::Mysql, DbKind::Mysql)), cx);
    });
    for _ in 0..3 {
        frame(cx, h);
    }

    // Safe differences ticked; risky (drop table, narrow type, NOT NULL, drop col/idx) NOT ticked.
    page.read_with(cx, |p, _| {
        assert!(p.selected.contains("coupons"));
        assert!(!p.selected.contains("orders_bak_2024"));
        assert!(p.selected.contains("orders/col/coupon_id"));
        assert!(p.selected.contains("orders/col/amount"));
        assert!(!p.selected.contains("orders/col/status"));
        assert!(!p.selected.contains("orders/col/note"));
        assert!(!p.selected.contains("orders/col/legacy_no"));
        // Orders has both ticked and unticked items -> mixed/indeterminate checkbox!
        let cmp = p.result.as_ref().unwrap();
        let (has, all, mixed) = p.item_checkbox_state(cmp.table("orders").unwrap());
        assert!(has && !all && mixed);
    });

    // Toggle SQL preview open and inspect layout.
    click(cx, h, "cmp-toggle-sql");
    in_window(cx, h, |w, _| {
        assert!(w.try_find("cmp-sql-pane").is_some());
        let src = bounds(w, "cmp-source");
        let swap = bounds(w, "cmp-swap");
        let tgt = bounds(w, "cmp-target");
        assert_v_centers_aligned(&[("src", src), ("swap", swap), ("tgt", tgt)], 1.0);
        dump_to_file(w, "schema-compare-sql");
        assert_clean(w, "schema-compare-sql");
    });

    // Select the changed table `orders` (coupons sorts first alphabetically).
    click(cx, h, "cmp-tbl-orders");
    // Toggle an individual item off, verify selection changes.
    click(cx, h, "cmp-ichk-orders/col/coupon_id");
    page.read_with(cx, |p, _| {
        assert!(!p.selected.contains("orders/col/coupon_id"));
    });
    click(cx, h, "cmp-ichk-orders/col/coupon_id");

    // Swap source and target.
    page.update(cx, |p, cx| {
        p.swap(cx);
        assert_eq!(p.source.as_ref().unwrap().0, "c2");
        assert_eq!(p.target.as_ref().unwrap().0, "c1");
        let read_id = p.read_id;
        p.apply_loaded(read_id, Ok(sample_loaded(DbKind::Mysql, DbKind::Mysql)), cx);
    });
    for _ in 0..3 {
        frame(cx, h);
    }

    // Outdated result with old read_id is ignored.
    page.update(cx, |p, cx| {
        let stale = p.read_id.wrapping_sub(1);
        p.apply_loaded(stale, Err("should be ignored".into()), cx);
        assert!(p.error.is_none());
    });

    // Open in new query tab: MUST NOT run the SQL.
    let tabs_before = locus_ent.read_with(cx, |l, _| l.space().tabs.len());
    click(cx, h, "cmp-open-sql");
    locus_ent.read_with(cx, |l, cx| {
        assert_eq!(l.space().tabs.len(), tabs_before + 1);
        let tab = l.active_tab(cx).read(cx);
        assert!(!tab.has_run, "sync SQL must never run automatically");
        assert_eq!(tab.conn_id.as_deref(), Some("c1"));
        let sql = tab.editor.read(cx).state.read(cx).value().to_string();
        assert!(sql.contains("CREATE TABLE `shop`.`coupons`"), "{sql}");
    });
}

#[gpui_kit::test]
fn restored_tab_with_both_sides_does_not_auto_connect(cx: &mut TestAppContext) {
    let spec = CompareSpec {
        source: Some(("c1".into(), "shop".into())),
        target: Some(("c2".into(), "shop".into())),
    };
    let mut c1 = sqlite("c1", "Dev", Env::Dev);
    let mut c2 = sqlite("c2", "Prod", Env::Prod);
    c1.kind = DbKind::Mysql;
    c2.kind = DbKind::Mysql;
    let (h, view) = locus(cx, 1180., vec![c1, c2], &["c1", "c2"], Some("c1"));
    in_window(cx, h, |window, cx| {
        view.update(cx, |l, cx| {
            let mut data = l.blank_tab(Some("c1".into()), cx);
            data.page = Some(locus_core::workspace::spaces::TabPage::SchemaCompare);
            data.sql = spec.to_json();
            let tab = l.make_tab(&data, window, cx);
            l.space_mut().add_tab(tab, cx);
            l.show_tab(&data.id, window, cx);
        });
    });
    for _ in 0..3 {
        frame(cx, h);
    }
    let page = view.read_with(cx, |l, cx| {
        l.active_tab(cx)
            .read(cx)
            .pageslot
            .view
            .clone()
            .unwrap()
            .downcast::<ComparePage>()
            .unwrap()
    });
    page.read_with(cx, |p, _| {
        assert!(p.restored_idle);
        assert!(!p.loading);
        assert!(p.result.is_none());
    });
    in_window(cx, h, |w, _| {
        assert!(w.try_find("cmp-load-restored").is_some());
        assert_clean(w, "compare-restored");
    });
}

#[gpui_kit::test]
fn bug_1_changing_side_or_failed_read_clears_stale_result_and_blocks_sql(cx: &mut TestAppContext) {
    let (h, locus_ent, page) = open_compare(cx, 1180.);
    page.update(cx, |p, cx| {
        p.set_side(PickerSide::Target, ("c2".into(), "shop".into()), cx);
        let rid = p.read_id;
        p.apply_loaded(rid, Ok(sample_loaded(DbKind::Mysql, DbKind::Mysql)), cx);
    });
    for _ in 0..2 {
        frame(cx, h);
    }
    // Change target to another schema: old result MUST be cleared immediately.
    page.update(cx, |p, cx| {
        p.set_side(PickerSide::Target, ("c2".into(), "other".into()), cx);
        assert!(
            p.result.is_none(),
            "stale result must be cleared on side change"
        );
        assert!(
            p.sync_plan().statements.is_empty(),
            "stale SQL must not be offered while loading"
        );
    });
    let tabs_before = locus_ent.read_with(cx, |l, _| l.space().tabs.len());
    page.update(cx, |p, cx| p.open_sql(cx));
    assert_eq!(
        locus_ent.read_with(cx, |l, _| l.space().tabs.len()),
        tabs_before
    );

    // Failed read leaves no stale result.
    page.update(cx, |p, cx| {
        let rid = p.read_id;
        p.apply_loaded(rid, Err("boom".into()), cx);
        assert!(p.error.is_some());
        assert!(p.result.is_none());
    });

    // Swap clears stale result immediately.
    page.update(cx, |p, cx| {
        let rid = p.read_id;
        p.apply_loaded(rid, Ok(sample_loaded(DbKind::Mysql, DbKind::Mysql)), cx);
        assert!(p.current_result().is_some());
        p.swap(cx);
        assert!(p.result.is_none());
        assert!(p.current_result().is_none());
    });
}

#[gpui_kit::test]
fn bug_19_plan_is_cached_and_500_tables_render_cleanly(cx: &mut TestAppContext) {
    let (h, _locus_ent, page) = open_compare(cx, 1180.);
    let mut s_tables = Vec::with_capacity(500);
    let mut t_tables = Vec::with_capacity(500);
    for i in 0..500 {
        let name = format!("tbl_{i:03}");
        s_tables.push(tbl(
            &name,
            vec![
                col("id", "bigint", false, None, true),
                col("v", "varchar(100)", true, None, false),
            ],
        ));
        t_tables.push(tbl(
            &name,
            vec![
                col("id", "bigint", false, None, true),
                col(
                    "v",
                    if i % 2 == 0 {
                        "varchar(50)"
                    } else {
                        "varchar(100)"
                    },
                    true,
                    None,
                    false,
                ),
            ],
        ));
    }
    let loaded = LoadedCompare {
        source_kind: DbKind::Mysql,
        target_kind: DbKind::Mysql,
        target_version: Some("8.4.0".into()),
        source: SchemaSnapshot {
            schema: "s".into(),
            tables: s_tables,
            ..Default::default()
        },
        target: SchemaSnapshot {
            schema: "t".into(),
            tables: t_tables,
            ..Default::default()
        },
    };
    let t0 = std::time::Instant::now();
    page.update(cx, |p, cx| {
        p.set_side(PickerSide::Target, ("c2".into(), "t".into()), cx);
        let rid = p.read_id;
        p.apply_loaded(rid, Ok(loaded), cx);
    });
    for _ in 0..3 {
        frame(cx, h);
    }
    let render_ms = t0.elapsed().as_millis();
    page.read_with(cx, |p, _| {
        assert!(!p.plan_dirty, "plan should stay cached after rendering");
        assert!(!p.cached_plan.statements.is_empty());
    });
    page.update(cx, |p, cx| {
        p.toggle_item("tbl_000/col/v", cx);
        assert!(p.plan_dirty, "toggle_item should invalidate cached plan");
    });
    frame(cx, h);
    page.read_with(cx, |p, _| {
        assert!(!p.plan_dirty, "next render refreshes cached plan");
    });
    println!("500-table compare load + 3 renders elapsed: {render_ms} ms");
}

#[gpui_kit::test]
fn r2_item4_left_list_rows_fill_width_and_align_counts(cx: &mut TestAppContext) {
    let (h, _locus_ent, page) = open_compare(cx, 1180.);
    let mut loaded = sample_loaded(DbKind::Mysql, DbKind::Mysql);
    // Add a second changed table (`customers`) so we can compare two count right edges.
    loaded.source.tables.push(tbl(
        "customers",
        vec![
            col("id", "bigint", false, None, true),
            col("phone", "varchar(32)", true, None, false),
        ],
    ));
    loaded.target.tables.push(tbl(
        "customers",
        vec![col("id", "bigint", false, None, true)],
    ));
    page.update(cx, |p, cx| {
        p.set_side(PickerSide::Target, ("c2".into(), "shop".into()), cx);
        let rid = p.read_id;
        p.apply_loaded(rid, Ok(loaded), cx);
    });
    for _ in 0..3 {
        frame(cx, h);
    }
    in_window(cx, h, |w, _| {
        let list = bounds(w, "cmp-list");
        let row_orders = bounds(w, "cmp-tbl-orders");
        let expected_w = f32::from(list.size.width) - 2.0 * crate::shell::scale::S4;
        assert!(
            (f32::from(row_orders.size.width) - expected_w).abs() <= 1.5,
            "row width {} should match list inner width {} (list width {})",
            f32::from(row_orders.size.width),
            expected_w,
            f32::from(list.size.width)
        );
        let c1 = bounds(w, "cmp-tcnt-customers");
        let c2 = bounds(w, "cmp-tcnt-orders");
        let r1 = f32::from(c1.origin.x + c1.size.width);
        let r2 = f32::from(c2.origin.x + c2.size.width);
        assert!(
            (r1 - r2).abs() <= 1.0,
            "count right edges misaligned: customers={r1}, orders={r2}"
        );
    });
}

#[gpui_kit::test]
fn r3_item2_wrapped_rows_align_first_line_at_scale_1_and_1_5(cx: &mut TestAppContext) {
    let (h, _locus_ent, page) = open_compare(cx, 1180.);
    let mut s_wrap = col("wrap_src", "varchar(40)", false, Some("'pending'"), false);
    s_wrap.auto_increment = true;
    s_wrap.comment = Some("source wrapping comment text".into());
    let t_wrap = col("wrap_src", "varchar(20)", true, None, false);

    let s_rev = col("wrap_tgt", "varchar(20)", true, None, false);
    let mut t_rev = col("wrap_tgt", "varchar(40)", false, Some("'pending'"), false);
    t_rev.auto_increment = true;
    t_rev.comment = Some("target wrapping comment text".into());

    let loaded = LoadedCompare {
        source_kind: DbKind::Mysql,
        target_kind: DbKind::Mysql,
        target_version: Some("8.4.13".into()),
        source: SchemaSnapshot {
            schema: "shop".into(),
            tables: vec![tbl(
                "orders",
                vec![col("id", "bigint", false, None, true), s_wrap, s_rev],
            )],
            dialect: Some(locus_core::util::copyfmt::Dialect::Mysql),
            ..Default::default()
        },
        target: SchemaSnapshot {
            schema: "shop".into(),
            tables: vec![tbl(
                "orders",
                vec![col("id", "bigint", false, None, true), t_wrap, t_rev],
            )],
            dialect: Some(locus_core::util::copyfmt::Dialect::Mysql),
            ..Default::default()
        },
    };
    page.update(cx, |p, cx| {
        p.set_side(PickerSide::Target, ("c2".into(), "shop".into()), cx);
        let rid = p.read_id;
        p.apply_loaded(rid, Ok(loaded), cx);
    });

    for scale in [1.0f32, 1.5f32] {
        cx.simulate_window_scale_factor_change(h, scale);
        for _ in 0..3 {
            frame(cx, h);
        }
        in_window(cx, h, |w, _| {
            for (chk_id, mark_id, name_id, src_id, tgt_id) in [
                (
                    "cmp-ichk-wrap-orders/col/wrap_src",
                    "cmp-imark-wrap-orders/col/wrap_src",
                    "cmp-iname-orders/col/wrap_src",
                    "cmp-isrc-orders/col/wrap_src",
                    "cmp-itgt-orders/col/wrap_src",
                ),
                (
                    "cmp-ichk-wrap-orders/col/wrap_tgt",
                    "cmp-imark-wrap-orders/col/wrap_tgt",
                    "cmp-iname-orders/col/wrap_tgt",
                    "cmp-isrc-orders/col/wrap_tgt",
                    "cmp-itgt-orders/col/wrap_tgt",
                ),
            ] {
                let chk = bounds(w, chk_id);
                let mark = bounds(w, mark_id);
                let name = bounds(w, name_id);
                let src = bounds(w, src_id);
                let tgt = bounds(w, tgt_id);
                assert_v_centers_aligned(
                    &[
                        (
                            "chk",
                            Bounds {
                                size: size(chk.size.width, px(20.)),
                                ..chk
                            },
                        ),
                        (
                            "mark",
                            Bounds {
                                size: size(mark.size.width, px(20.)),
                                ..mark
                            },
                        ),
                        (
                            "name",
                            Bounds {
                                size: size(name.size.width, px(20.)),
                                ..name
                            },
                        ),
                        (
                            "src",
                            Bounds {
                                size: size(src.size.width, px(20.)),
                                ..src
                            },
                        ),
                        (
                            "tgt",
                            Bounds {
                                size: size(tgt.size.width, px(20.)),
                                ..tgt
                            },
                        ),
                    ],
                    1.0,
                );
            }
            // Also verify switching Plain/Tinted does not shift the row position or height.
            let before = bounds(w, "cmp-irow-orders/col/wrap_src");
            assert!(f32::from(before.size.height) >= 20.0);
        });
        // Flip Tinted -> Plain and ensure the exact row bounds stay identical.
        let before_rect = in_window(cx, h, |w, _| bounds(w, "cmp-irow-orders/col/wrap_src"));
        page.update(cx, |p, cx| p.set_plain_mode(true, cx));
        for _ in 0..2 {
            frame(cx, h);
        }
        let after_rect = in_window(cx, h, |w, _| bounds(w, "cmp-irow-orders/col/wrap_src"));
        assert!(
            (f32::from(before_rect.origin.y) - f32::from(after_rect.origin.y)).abs() <= 0.5
                && (f32::from(before_rect.size.height) - f32::from(after_rect.size.height)).abs()
                    <= 0.5,
            "scale {scale}: switching Tinted/Plain moved row: {before_rect:?} vs {after_rect:?}"
        );
        page.update(cx, |p, cx| p.set_plain_mode(false, cx));
    }
}

#[gpui_kit::test]
fn bug_2_closing_tab_cancels_running_read(cx: &mut TestAppContext) {
    let (h, locus_ent, page) = open_compare(cx, 1180.);
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    page.update(cx, |p, _| {
        p.loading = true;
        p.cancel = Some(cancel.clone());
    });
    let tab_id = locus_ent.read_with(cx, |l, cx| l.active_tab(cx).read(cx).id.clone());
    in_window(cx, h, |window, cx| {
        locus_ent.update(cx, |l, cx| l.close_tab_now(&tab_id, window, cx));
    });
    assert!(
        cancel.load(std::sync::atomic::Ordering::Relaxed),
        "closing a compare tab must cancel its running read"
    );
}

/// One changed column, shown on the open page.
fn show_changed_column(cx: &mut TestAppContext, page: &Entity<ComparePage>) {
    let side = |ty: &str| SchemaSnapshot {
        schema: "shop".into(),
        tables: vec![tbl("orders", vec![col("amount", ty, false, None, false)])],
        dialect: Some(locus_core::util::copyfmt::Dialect::Mysql),
        ..Default::default()
    };
    page.update(cx, |p, cx| {
        p.set_side(PickerSide::Target, ("c2".into(), "shop".into()), cx);
        let loaded = LoadedCompare {
            source_kind: DbKind::Mysql,
            target_kind: DbKind::Mysql,
            target_version: Some("8.4.13".into()),
            source: side("bigint"),
            target: side("int"),
        };
        p.apply_loaded(p.read_id, Ok(loaded), cx);
    });
}

/// The boxes of a row can line up while the text in them does not.
#[test]
fn name_and_types_share_one_text_baseline() {
    with_fallback_text(|cx| {
        let (h, _l, page) = open_compare(cx, 1180.);
        show_changed_column(cx, &page);
        for _ in 0..3 {
            frame(cx, h);
        }
        in_window(cx, h, |window, cx| {
            let base = |text: &str| {
                let found = text_named(window, text);
                let t = found.last().unwrap_or_else(|| panic!("{text:?} not shown"));
                painted_baseline(window, t, crate::shell::scale::TX_MONO, true, cx)
            };
            let name = base("amount");
            for ty in ["bigint", "int", "NOT NULL"] {
                assert!(
                    (base(ty) - name).abs() < 0.01,
                    "{ty}: {} vs {name}",
                    base(ty)
                );
            }
        });
    });
}

#[gpui_kit::test]
fn view_mode_is_not_cut_off_in_a_narrow_page(cx: &mut TestAppContext) {
    for width in [820., 760.] {
        let (h, _l, page) = open_compare(cx, width);
        show_changed_column(cx, &page);
        for _ in 0..3 {
            frame(cx, h);
        }
        in_window(cx, h, |w, _| {
            let head = bounds(w, "cmp-table-head");
            let mode = bounds(w, "cmp-view");
            assert!(mode.right() <= head.right(), "{mode:?} leaves {head:?}");
            assert!(bounds(w, "cmp-table-name").size.width >= px(30.));
        });
    }
}
