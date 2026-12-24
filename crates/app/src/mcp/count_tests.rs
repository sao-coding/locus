//! The row count in the Production write dialog: a real SQLite file, requests sent the
//! way the server sends them.
use super::*;
use crate::shell::Locus;
use crate::shell::ui_inspect::{assert_clean, assert_left_aligned, bounds, dump_to_file};
use crate::shell::ui_tests::{frame, in_window, locus, sqlite};
use gpui_kit::base::test_support::texts;
use gpui_kit::test::TestWindowExt as _;
use locus_core::connection::db::{Driver as _, Outcome, QueryEvent};
use locus_core::connection::driver::DriverHandle;
use locus_core::connection::guard::WriteInfo;
use locus_core::connection::pool::Pool;
use locus_core::connection::store::Env;
use locus_core::query::types::classify_script;
use rust_i18n::t;
use std::path::{Path, PathBuf};
// `super::*` brings GPUI's `test` macro.
use std::prelude::v1::test;
use std::time::{Duration, Instant};
use tokio::sync::oneshot::{Receiver, error::TryRecvError};

/// Never ends by itself; the count is stopped after 5 s.
const ENDLESS: &str = "DELETE FROM t WHERE id IN (WITH RECURSIVE c(x) AS \
     (SELECT 1 UNION ALL SELECT x + 1 FROM c) SELECT max(x) FROM c)";

struct Setup {
    rt: tokio::runtime::Runtime,
    window: AnyWindowHandle,
    view: Entity<Locus>,
    conn: SavedConnection,
    file: PathBuf,
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
    }
}

fn open_file(rt: &tokio::runtime::Runtime, path: &Path) -> DriverHandle {
    let mut conn = sqlite("p1", "shop", Env::Prod);
    conn.database = Some(path.to_string_lossy().into_owned());
    rt.block_on(DriverHandle::connect(
        rt.handle(),
        &conn,
        String::new(),
        Default::default(),
    ))
    .unwrap()
}

/// A new SQLite file with `rows` rows in `t` (ids from 1).
fn new_file(rt: &tokio::runtime::Runtime, name: &str, rows: u32) -> PathBuf {
    let path = std::env::temp_dir().join(format!("locus-mcp-{name}-{}.db", std::process::id()));
    std::fs::write(&path, b"").unwrap();
    let d = open_file(rt, &path);
    let sql = format!(
        "CREATE TABLE t (id INTEGER, a INTEGER);
         WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < {rows})
         INSERT INTO t SELECT x, 0 FROM c;"
    );
    let mut h = d.query(sql, Default::default());
    rt.block_on(async {
        while let Some(ev) = h.next().await {
            if let QueryEvent::Finished(o) = ev {
                assert!(matches!(o, Outcome::Done { .. }), "{o:?}");
                break;
            }
        }
    });
    path
}

fn setup(cx: &mut TestAppContext, name: &str) -> Setup {
    cx.executor().allow_parking();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let file = new_file(&rt, name, 1200);
    let mut conn = sqlite("p1", "shop", Env::Prod);
    conn.database = Some(file.to_string_lossy().into_owned());
    let (window, view) = locus(cx, 1300., vec![conn.clone()], &["p1"], None);
    view.update(cx, |l, _| l.pool = Pool::new(rt.handle().clone()));
    Setup {
        rt,
        window,
        view,
        conn,
        file,
    }
}

/// What the server does for a Production write: the dialog opens.
fn ask(cx: &mut TestAppContext, s: &Setup, id: u64, sql: &str) -> Receiver<bool> {
    let (reply, rx) = tokio::sync::oneshot::channel();
    let req = ConfirmRequest {
        id,
        conn: s.conn.clone(),
        client: "test-client".into(),
        sql: sql.into(),
        info: WriteInfo::of(&classify_script(sql)).expect("a write"),
        reply,
    };
    let mcp = s.view.read_with(cx, |l, _| l.mcp.clone());
    mcp.update(cx, |m, cx| m.on_msg(Msg::Confirm(req), cx));
    frame(cx, s.window);
    in_window(cx, s.window, |w, _| {
        assert!(w.try_find("mcp-allow").is_some(), "dialog open: {sql}")
    });
    rx
}

fn line(cx: &mut TestAppContext, s: &Setup) -> Option<String> {
    frame(cx, s.window);
    in_window(cx, s.window, |w, _| {
        w.try_find("estimate")?;
        texts(w)
            .into_iter()
            .find(|t| t.path().iter().any(|id| id.to_string() == "estimate"))
            .map(|t| t.text().to_string())
    })
}

/// The line once the count is over.
fn counted(cx: &mut TestAppContext, s: &Setup) -> Option<String> {
    let end = Instant::now() + Duration::from_secs(4);
    loop {
        let now = line(cx, s);
        if now.as_deref() != Some(&*t!("prod.estimate_counting")) {
            return now;
        }
        assert!(Instant::now() < end, "still counting");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn click(cx: &mut TestAppContext, s: &Setup, id: &'static str) {
    in_window(cx, s.window, |w, cx| w.click(id, cx));
    frame(cx, s.window);
}

#[gpui_kit::test]
fn a_single_update_or_delete_shows_its_rows(cx: &mut TestAppContext) {
    let s = setup(cx, "single");
    let many = t!("prod.estimate_rows", n = locus_core::util::fmt::count(1200)).into_owned();
    for (i, (sql, want)) in [
        ("UPDATE t SET a = 1 WHERE id = 7", t!("prod.estimate_one")),
        ("DELETE FROM t WHERE id < 0;", t!("prod.estimate_none")),
        ("DELETE FROM t", many.into()),
    ]
    .into_iter()
    .enumerate()
    {
        let mut rx = ask(cx, &s, i as u64, sql);
        assert_eq!(counted(cx, &s).as_deref(), Some(&*want), "{sql}");
        assert_eq!(rx.try_recv(), Err(TryRecvError::Empty), "no answer yet");
        click(cx, &s, "mcp-deny");
        assert_eq!(rx.try_recv(), Ok(false));
    }
}

#[gpui_kit::test]
fn other_writes_show_no_count(cx: &mut TestAppContext) {
    let s = setup(cx, "other");
    for (i, sql) in [
        "INSERT INTO t VALUES (1, 2)",
        "DROP TABLE t",
        "DELETE FROM t WHERE id = 1; DELETE FROM t WHERE id = 2",
        "SELECT 1; DELETE FROM t WHERE id = 1",
        // Not a statement `count_query` rewrites.
        "UPDATE t SET a = 1 FROM t AS u WHERE t.id = u.id",
    ]
    .into_iter()
    .enumerate()
    {
        let _rx = ask(cx, &s, i as u64, sql);
        assert_eq!(line(cx, &s), None, "{sql}");
        assert_eq!(s.rt.metrics().num_alive_tasks(), 0, "nothing runs: {sql}");
        click(cx, &s, "mcp-deny");
    }
    // A count that fails (no such table) leaves no line either.
    let _rx = ask(cx, &s, 99, "DELETE FROM missing");
    assert_eq!(counted(cx, &s), None);
}

/// A tab's `USE` stays on the pool's sessions, the write runs on a new one: a pool that
/// answers from another database must not be asked.
#[gpui_kit::test]
fn the_count_uses_a_connection_of_its_own(cx: &mut TestAppContext) {
    let s = setup(cx, "own");
    let other = new_file(&s.rt, "own-other", 3);
    let pooled = Arc::new(open_file(&s.rt, &other));
    s.view.update(cx, |l, _| {
        *l.pool.slot("p1").try_lock().unwrap() = Some(pooled.clone());
    });
    let _rx = ask(cx, &s, 1, "DELETE FROM t");
    let want = t!("prod.estimate_rows", n = locus_core::util::fmt::count(1200));
    assert_eq!(counted(cx, &s).as_deref(), Some(&*want));
    let _ = std::fs::remove_file(other);
}

#[gpui_kit::test]
fn closing_the_dialog_stops_the_count(cx: &mut TestAppContext) {
    let s = setup(cx, "stop");
    for (id, how) in ["allow", "deny", "escape", "expired"].iter().enumerate() {
        let started = Instant::now();
        let mut rx = ask(cx, &s, id as u64, ENDLESS);
        // Long enough to be inside the query.
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(
            line(cx, &s).as_deref(),
            Some(&*t!("prod.estimate_counting"))
        );
        assert_eq!(s.rt.metrics().num_alive_tasks(), 1, "{how}");
        match *how {
            "allow" => click(cx, &s, "mcp-allow"),
            "deny" => click(cx, &s, "mcp-deny"),
            "escape" => cx.simulate_keystrokes(s.window, "escape"),
            _ => {
                let mcp = s.view.read_with(cx, |l, _| l.mcp.clone());
                let ev = Event::ConfirmExpired { id: id as u64 };
                mcp.update(cx, |m, cx| m.on_msg(Msg::Event(ev), cx));
            }
        }
        frame(cx, s.window);
        let answer = rx.try_recv();
        match *how {
            "allow" => assert_eq!(answer, Ok(true)),
            "deny" => assert_eq!(answer, Ok(false)),
            // The dialog dropped the sender: a Deny.
            _ => assert_eq!(answer, Err(TryRecvError::Closed), "{how}"),
        }
        while s.rt.metrics().num_alive_tasks() > 0 {
            assert!(started.elapsed() < Duration::from_secs(4), "{how}: runs on");
            std::thread::sleep(Duration::from_millis(10));
        }
        in_window(cx, s.window, |w, _| {
            assert!(w.try_find("mcp-allow").is_none(), "{how}: dialog closed")
        });
    }
    // Windows refuses to delete a file that a running query still has open.
    let end = Instant::now() + Duration::from_secs(3);
    while let Err(e) = std::fs::remove_file(&s.file) {
        assert!(Instant::now() < end, "still open: {e}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The line sits between the warnings and the SQL, on their left edge, with the
/// dialog's normal gap on both sides.
#[gpui_kit::test]
fn ui_inspect_mcp_confirm_with_the_count(cx: &mut TestAppContext) {
    let s = setup(cx, "layout");
    let _rx = ask(cx, &s, 1, "DELETE FROM t WHERE id > 5");
    counted(cx, &s).expect("a count");
    for _ in 0..3 {
        frame(cx, s.window);
    }
    in_window(cx, s.window, |w, _| {
        dump_to_file(w, "mcp-confirm-count");
        let (count, sql) = (bounds(w, "estimate"), bounds(w, "sqlp"));
        assert_left_aligned(&[("count", count), ("sql", sql)], 0.5);
        let gap = f32::from(sql.top() - count.bottom());
        assert!((gap - crate::shell::scale::S5).abs() <= 0.5, "gap {gap} px");
        assert!(count.right() <= sql.right() + px(0.5), "{count:?} {sql:?}");
        assert!(bounds(w, "mcp-allow").top() > sql.bottom());
        assert_clean(w, "mcp-confirm-count");
    });
}
