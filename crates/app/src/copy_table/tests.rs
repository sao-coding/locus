//! The dialog's layout on each screen, and how a table's plan is chosen.
use super::*;
use crate::shell::ui_inspect::{
    assert_clean, assert_left_aligned, assert_right_aligned, assert_v_centers_aligned, bounds,
};
use crate::shell::ui_tests::{frame, in_window, locus, sqlite};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, TestAppContext};
use locus_core::connection::db::{Outcome, QueryEvent, QueryOptions, StructColumn, TableStructure};
use locus_core::connection::store::{DbKind, Env};
use locus_core::data_io::import::RowError;
use locus_core::data_io::table_copy::{TableCopyReport, plan_table_copy};
use std::prelude::v1::test;

fn column(name: &str, ty: &str, pk: bool) -> StructColumn {
    StructColumn {
        name: name.into(),
        type_name: ty.into(),
        nullable: !pk,
        default: None,
        primary_key: pk,
        auto_increment: pk,
        comment: None,
        extra: None,
    }
}

fn ready(table: &str, mode: CopyMode) -> Ready {
    let mut s = TableStructure {
        columns: vec![
            column("id", "bigint unsigned", true),
            column("customer_id", "bigint", false),
            column("status", "enum('new','paid')", false),
            column("paid_at", "timestamp", false),
            column("total", "decimal(12,2)", false),
        ],
        ..Default::default()
    };
    s.columns[2].default = Some("new".into());
    let at = |schema: &str| TableRef::new(Some(schema.into()), table);
    let spec = TableCopySpec {
        source_engine: DbKind::Mysql,
        source: at("shop"),
        target_engine: DbKind::Postgres,
        target: at("public"),
        mode,
        columns: None,
        where_clause: None,
    };
    let plan = plan_table_copy(&spec, &s, (mode == CopyMode::Append).then_some(&s)).unwrap();
    Ready {
        plan,
        rows: Some(100_000),
    }
}

/// The dialog with three planned tables, on a target of environment `env`.
fn dialog(cx: &mut TestAppContext, env: Env) -> (AnyWindowHandle, Entity<CopyTables>) {
    let conns = vec![
        sqlite("a", "shop · staging", Env::Staging),
        sqlite("b", "shop · production", env),
    ];
    let (h, l) = locus(cx, 1300., conns, &["a", "b"], Some("a"));
    let me = in_window(cx, h, |window, cx| {
        l.update(cx, |l, cx| {
            struct Nothing;
            impl locus_core::connection::db::Driver for Nothing {
                fn kind(&self) -> &'static str {
                    "mysql"
                }
                fn quote_identifier(&self, name: &str) -> String {
                    name.into()
                }
                fn query(
                    &self,
                    _: String,
                    _: QueryOptions,
                ) -> locus_core::connection::db::QueryHandle {
                    locus_core::connection::db::finished(Outcome::Done { rows: 0 })
                }
                fn kill_session(&self, _: u64) -> locus_core::connection::db::QueryHandle {
                    locus_core::connection::db::finished(Outcome::Done { rows: 0 })
                }
            }
            let targets: Vec<Target> = l
                .conns
                .iter()
                .map(|c| Target {
                    conn: c.clone(),
                    badge: l.badge_of(c, cx),
                })
                .collect();
            let source = Target {
                conn: l.conns[0].clone(),
                badge: l.badge_of(&l.conns[0], cx),
            };
            let (wb, rt) = (cx.entity().downgrade(), l.pool.rt().clone());
            let src = Arc::new(DriverHandle::from_driver(DbKind::Mysql, Nothing));
            let me = cx.new(|cx| {
                let mut m = CopyTables::new(
                    wb,
                    rt,
                    source,
                    src.clone(),
                    "shop".into(),
                    "orders".into(),
                    targets,
                    window,
                    cx,
                );
                m.search += 1;
                m.tables = ["audit_log", "customers", "order_items", "orders"]
                    .map(String::from)
                    .to_vec();
                m.picked = ["customers", "orders", "order_items"]
                    .map(String::from)
                    .to_vec();
                m.target = Some(1);
                m.tgt = Some(src);
                m.schemas = vec!["public".into(), "sales".into()];
                m.tgt_schema = Some("public".into());
                for (name, mode) in [
                    ("customers", CopyMode::CreateNew),
                    ("orders", CopyMode::CreateNew),
                    ("order_items", CopyMode::Append),
                ] {
                    m.plans
                        .insert(name.into(), Planned::Ready(Box::new(ready(name, mode))));
                }
                m
            });
            l.copying = Some(me.clone());
            show(me.clone(), window, cx);
            me
        })
    });
    settle(cx, h);
    (h, me)
}

fn settle(cx: &mut TestAppContext, h: AnyWindowHandle) {
    for _ in 0..3 {
        frame(cx, h);
    }
}

#[gpui_kit::test]
fn setup_lines_up(cx: &mut TestAppContext) {
    let (h, me) = dialog(cx, Env::Prod);
    in_window(cx, h, |w, _| {
        assert_clean(w, "tcopy-setup");
        let root = bounds(w, "tcopy");
        let (header, footer) = (bounds(w, "tcopy-header"), bounds(w, "tcopy-footer"));
        let (nav, detail) = (bounds(w, "tcopy-nav"), bounds(w, "tcopy-detail"));
        assert_left_aligned(
            &[
                ("root", root),
                ("header", header),
                ("nav", nav),
                ("footer", footer),
            ],
            0.5,
        );
        assert_right_aligned(
            &[("header", header), ("detail", detail), ("footer", footer)],
            0.5,
        );
        assert_eq!(root.size.height, px(520.));
        assert_eq!(nav.bottom(), footer.top());
        assert_v_centers_aligned(
            &[
                ("source", bounds(w, "tcopy-source")),
                ("target", bounds(w, "tcopy-target")),
                ("schema", bounds(w, "tcopy-schema")),
            ],
            0.5,
        );
        // Every checkbox is level with its table's name.
        for i in 0..4usize {
            let pick = w.find(("tcopy-pick", i)).bounds();
            let name = w.find(("tcopy-show", i)).bounds();
            assert_v_centers_aligned(&[("pick", pick), ("name", name)], 0.5);
        }
        assert_v_centers_aligned(
            &[
                ("on error", bounds(w, "tcopy-on-error")),
                ("cancel", bounds(w, "tcopy-cancel")),
                ("go", bounds(w, "tcopy-go")),
            ],
            0.5,
        );
    });
    // The SQL in place of the columns, then a table that adds rows.
    in_window(cx, h, |w, cx| w.click("tcopy-sql", cx));
    settle(cx, h);
    in_window(cx, h, |w, _| {
        assert_clean(w, "tcopy-sql");
        assert!(!w.find_all("tcopy-sql-text").is_empty());
    });
    in_window(cx, h, |w, cx| w.click(("tcopy-show", 2usize), cx));
    settle(cx, h);
    in_window(cx, h, |w, _| assert_clean(w, "tcopy-append"));
    // Without its checkbox a table is not copied.
    in_window(cx, h, |w, cx| w.click(("tcopy-pick", 1usize), cx));
    settle(cx, h);
    let picked = cx.update(|cx| me.read(cx).picked.clone());
    assert_eq!(picked, ["orders", "order_items"]);
}

#[gpui_kit::test]
fn no_target_yet_cannot_copy(cx: &mut TestAppContext) {
    let (h, me) = dialog(cx, Env::Dev);
    cx.update(|cx| {
        me.update(cx, |m, cx| {
            m.target = None;
            m.tgt = None;
            m.tgt_schema = None;
            m.plans.clear();
            cx.notify();
        })
    });
    settle(cx, h);
    in_window(cx, h, |w, _| assert_clean(w, "tcopy-empty"));
    assert!(cx.update(|cx| me.read(cx).ready().is_none()));
}

#[gpui_kit::test]
fn progress_and_result_line_up(cx: &mut TestAppContext) {
    let (h, me) = dialog(cx, Env::Dev);
    let count = |n: u64| CopyProgress {
        rows_read: n,
        rows_written: n,
        rows_per_sec: 11_300.,
        ..Default::default()
    };
    cx.update(|cx| {
        me.update(cx, |m, cx| {
            m.run = m.ready().unwrap();
            m.step = Step::Running;
            m.live = Live {
                at: 1,
                counts: vec![count(8_214), count(62_000), count(0)],
            };
            cx.notify();
        })
    });
    settle(cx, h);
    in_window(cx, h, |w, _| {
        assert_clean(w, "tcopy-running");
        let rows: Vec<_> = (0..3usize)
            .map(|i| ("row", w.find(("tcopy-run", i)).bounds()))
            .chain([("bar", bounds(w, "tcopy-bar"))])
            .collect();
        assert_left_aligned(&rows, 0.5);
        assert_right_aligned(&rows, 0.5);
        assert_eq!(
            bounds(w, "tcopy-footer").bottom(),
            bounds(w, "tcopy").bottom()
        );
    });
    cx.update(|cx| {
        me.update(cx, |m, cx| {
            let table = |n: u64, fatal: Option<&str>| TableCopyReport {
                rows_read: n,
                rows_committed: n,
                table_created: true,
                fatal: fatal.map(String::from),
                errors: vec![RowError {
                    line: n + 1,
                    message: "null value".into(),
                }],
                ..Default::default()
            };
            m.step = Step::Done;
            m.report = Some(MultiTableReport {
                tables: vec![
                    table(8_214, None),
                    table(62_000, Some("null value in \"sku\"")),
                ],
                total_committed: 70_214,
                ..Default::default()
            });
            cx.notify();
        })
    });
    settle(cx, h);
    in_window(cx, h, |w, _| {
        assert_clean(w, "tcopy-result");
        assert_v_centers_aligned(
            &[
                ("report", bounds(w, "tcopy-report")),
                ("done", bounds(w, "tcopy-done")),
                ("open", bounds(w, "tcopy-open")),
            ],
            0.5,
        );
    });
}

/// Closing the dialog keeps a running copy, and the menu brings it back.
#[gpui_kit::test]
fn a_running_copy_goes_on_when_closed(cx: &mut TestAppContext) {
    let (h, me) = dialog(cx, Env::Dev);
    cx.update(|cx| {
        me.update(cx, |m, cx| {
            m.run = m.ready().unwrap();
            m.step = Step::Running;
            m.live.counts = vec![CopyProgress::default(); 3];
            cx.notify();
        })
    });
    settle(cx, h);
    in_window(cx, h, |w, cx| w.click("tcopy-background", cx));
    settle(cx, h);
    in_window(cx, h, |w, _| assert!(w.find_all("tcopy").is_empty()));
    assert!(cx.update(|cx| me.read(cx).hidden && !me.read(cx).cancel.is_cancelled()));
    let l = cx.update(|cx| me.read(cx).wb.upgrade().unwrap());
    in_window(cx, h, |window, cx| {
        l.update(cx, |l, cx| {
            l.open_copy_table("a".into(), "shop".into(), "other".into(), window, cx)
        })
    });
    settle(cx, h);
    in_window(cx, h, |w, _| {
        assert_eq!(w.find_all("tcopy-progress").len(), 1)
    });
}

/// A copy that ends with the dialog closed says so.
#[gpui_kit::test]
fn a_hidden_copy_reports_its_end(cx: &mut TestAppContext) {
    let (h, me) = dialog(cx, Env::Dev);
    let host = cx.update(crate::shell::toast::init);
    in_window(cx, h, |window, cx| {
        me.update(cx, |m, cx| {
            m.run = m.ready().unwrap();
            m.step = Step::Running;
            m.closed(cx);
            m.finished(Ok(MultiTableReport::default()), window, cx);
        })
    });
    cx.update(|cx| {
        let title = me.read(cx).result_title();
        assert_eq!(host.read(cx).newest(), Some(title.as_str()));
        assert_ne!(title, t!("tcopy.goes_on"));
    });
}

/// With confirmation off nothing stands between the button and the copy.
#[gpui_kit::test]
fn copy_starts_at_once_without_confirmation(cx: &mut TestAppContext) {
    let (h, me) = dialog(cx, Env::Dev);
    cx.update(|cx| {
        let mut s = crate::settings::get(cx).clone();
        s.confirm_nonprod_writes = Some(false);
        crate::settings::init(s, cx);
    });
    in_window(cx, h, |w, cx| w.click("tcopy-go", cx));
    settle(cx, h);
    assert_ne!(cx.update(|cx| me.read(cx).step), Step::Setup);
}

#[test]
fn system_schemas_are_no_targets() {
    assert!(is_system_schema(DbKind::Postgres, "pg_catalog"));
    assert!(is_system_schema(DbKind::SqlServer, "INFORMATION_SCHEMA"));
    assert!(!is_system_schema(DbKind::Postgres, "mysql"));
    assert!(!is_system_schema(DbKind::Oracle, "SYSTEM"));
}

#[test]
fn counts_are_grouped() {
    let all = [0, 999, 1_000, 12_407, 1_234_567].map(text::grouped);
    assert_eq!(all, ["0", "999", "1,000", "12,407", "1,234,567"]);
}

/// A new table, rows added to the one that is there, and a name that is taken.
#[test]
fn the_plan_follows_what_the_target_has() {
    let dir = std::env::temp_dir().join(format!("locus-tcopy-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let open = async |name: &str| {
            let mut c = sqlite(name, name, Env::Dev);
            c.database = Some(dir.join(name).to_string_lossy().into_owned());
            c.read_only = false;
            // Locus never creates a database file.
            std::fs::write(dir.join(name), []).unwrap();
            DriverHandle::connect(rt.handle(), &c, String::new(), Default::default())
                .await
                .unwrap()
        };
        let run = async |d: &DriverHandle, sql: &str| {
            let mut h = d.query(sql.into(), QueryOptions::default());
            while let Some(ev) = h.next().await {
                if let QueryEvent::Finished(o) = ev {
                    assert!(matches!(o, Outcome::Done { .. }), "{sql}: {o:?}");
                }
            }
        };
        let (a, b) = (open("a.db").await, open("b.db").await);
        for t in ["fresh", "there", "taken"] {
            run(
                &a,
                &format!("CREATE TABLE {t} (id INTEGER PRIMARY KEY, n TEXT)"),
            )
            .await;
            run(&a, &format!("INSERT INTO {t} VALUES (1, 'x'), (2, 'y')")).await;
        }
        run(&b, "CREATE TABLE there (id INTEGER PRIMARY KEY, n TEXT)").await;
        run(&b, "CREATE VIEW taken AS SELECT 1 AS id").await;
        let plan = async |t: &str, same: bool| {
            plan_one(&a, "main".into(), &b, "main".into(), t.into(), same).await
        };
        let fresh = plan("fresh", false).await.unwrap();
        assert_eq!(fresh.plan.mode, CopyMode::CreateNew);
        assert_eq!(fresh.rows, Some(2));
        assert!(preview_sql(&[fresh]).contains("CREATE TABLE"));
        let there = plan("there", false).await.unwrap();
        assert_eq!(there.plan.mode, CopyMode::Append);
        assert!(!preview_sql(&[there]).contains("CREATE TABLE"));
        assert!(plan("taken", false).await.is_err());
        assert!(plan("fresh", true).await.is_err());
    });
    drop(rt);
    let _ = std::fs::remove_dir_all(&dir);
}
