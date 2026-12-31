//! Starting an import from the wizard.
use super::*;
use crate::shell::ui_tests::{frame, in_window, locus, sqlite};
use gpui_kit::TestAppContext;
use locus_core::connection::db::{Driver, Outcome, QueryHandle, QueryOptions, finished};
use locus_core::connection::store::Env;
use std::prelude::v1::test;

struct Nothing;

impl Driver for Nothing {
    fn kind(&self) -> &'static str {
        "mysql"
    }
    fn quote_identifier(&self, name: &str) -> String {
        name.into()
    }
    fn query(&self, _: String, _: QueryOptions) -> QueryHandle {
        finished(Outcome::Done { rows: 0 })
    }
    fn kill_session(&self, _: u64) -> QueryHandle {
        finished(Outcome::Done { rows: 0 })
    }
}

/// With confirmation off nothing stands between the button and the import.
#[gpui_kit::test]
fn import_starts_at_once_without_confirmation(cx: &mut TestAppContext) {
    let file = std::env::temp_dir().join(format!("locus-import-{}.csv", std::process::id()));
    std::fs::write(&file, "id,name\n1,a\n").unwrap();
    let conns = vec![sqlite("a", "dev", Env::Dev)];
    let (h, l) = locus(cx, 1300., conns, &["a"], Some("a"));
    cx.update(|cx| {
        let mut s = crate::settings::get(cx).clone();
        s.confirm_nonprod_writes = Some(false);
        crate::settings::init(s, cx);
    });
    let wiz = in_window(cx, h, |window, cx| {
        let (rt, conn) = {
            let l = l.read(cx);
            (l.pool.rt().clone(), l.conns[0].clone())
        };
        let driver = Arc::new(DriverHandle::from_driver(DbKind::Mysql, Nothing));
        let wb = l.downgrade();
        let wiz =
            cx.new(|cx| ImportWizard::new(wb, conn, driver, "shop".into(), None, rt, window, cx));
        wiz.update(cx, |w, cx| {
            w.set_file(file.clone(), window, cx);
            assert_eq!(w.problem(cx), None);
            w.request(window, cx);
        });
        wiz
    });
    frame(cx, h);
    assert!(cx.update(|cx| wiz.read(cx).step == Step::Run));
    let _ = std::fs::remove_file(&file);
}
