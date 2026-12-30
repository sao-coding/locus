//! Oracle through the sidecar. Ignored by default and gated by environment:
//! `cargo test -p db-sidecar-client --test oracle_live -- --ignored`
//!
//! READ ONLY, except for the killed-session test, which ends only sessions it opened
//! itself: only SELECT statements and data-dictionary reads, every one with a row
//! cap (<= 1000) and filtered by one owner. Nothing is written, no PL/SQL,
//! no admin statements. The password comes from the environment and is never
//! printed.
//!
//! ORACLE_TEST_HOST, ORACLE_TEST_PORT, ORACLE_TEST_SERVICE, ORACLE_TEST_USER,
//! ORACLE_TEST_PASSWORD; optional ORACLE_TEST_TLS = require | require-unverified
//! | disabled (default disabled: plain TCP), ORACLE_TEST_OWNER (default: the
//! user).
mod common;
use common::*;
use db_core::{Cell, ConnectOptions, Driver, ErrorKind, Outcome, QueryEvent, TlsMode};
use db_sidecar_client::SidecarDriver;
use std::time::Duration;

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

async fn oracle() -> SidecarDriver {
    let tls = match std::env::var("ORACLE_TEST_TLS").as_deref() {
        Ok("require") => TlsMode::Require,
        Ok("require-unverified") => TlsMode::RequireUnverified,
        _ => TlsMode::Disabled,
    };
    let opts = ConnectOptions {
        allow_legacy_certs: false,
        program: None,
        windows_auth: false,
        server_spn: None,
        host: env("ORACLE_TEST_HOST"),
        port: env("ORACLE_TEST_PORT").parse().expect("ORACLE_TEST_PORT"),
        user: env("ORACLE_TEST_USER"),
        password: env("ORACLE_TEST_PASSWORD"),
        database: Some(env("ORACLE_TEST_SERVICE")),
        tls,
    };
    let d = SidecarDriver::spawn_driver(
        &tokio::runtime::Handle::current(),
        sidecar_exe(),
        "oracle",
        opts,
    )
    .await
    .unwrap_or_else(|e| panic!("sidecar did not connect: {:?} {}", e.kind, e.message));
    d.set_catalog_row_cap(1000);
    d
}

#[tokio::test]
#[ignore = "needs a live Oracle server (ORACLE_TEST_* environment)"]
async fn oracle_select_catalog_and_cancel() {
    let d = oracle().await;
    println!("server: {:?}", d.ready_info().map(|i| i.server_version));

    // Types and NULL, one row.
    let mut h = d.query(
        "SELECT 1 AS N, 'a' AS S, SYSDATE AS D, HEXTORAW('FF00') AS R, CAST(NULL AS VARCHAR2(1)) AS X FROM DUAL WHERE ROWNUM <= 1".into(),
        opts(),
    );
    let sid = started(&mut h).await;
    assert_ne!(sid, 0);
    let (rows, o) = drain(&mut h).await;
    assert!(matches!(o, Outcome::Done { rows: 1 }) && rows == 1, "{o:?}");

    // Catalog of one owner, capped at 1000 rows per read.
    let owner = std::env::var("ORACLE_TEST_OWNER")
        .unwrap_or_else(|_| env("ORACLE_TEST_USER").to_uppercase());
    let cat = d.catalog().expect("oracle catalog");
    let cur = cat.current_schema().await.unwrap();
    println!("current schema: {cur:?}");
    let schemas = cat.schemas().await.unwrap();
    assert!(!schemas.is_empty());
    let objs = cat.objects(&owner).await.unwrap();
    println!("{owner}: {} tables/views (capped at 1000)", objs.len());
    if let Some(o) = objs.first() {
        let cols = cat.columns(&owner, &o.name).await.unwrap();
        println!(
            "{}.{}: {} columns, e.g. {:?}",
            owner,
            o.name,
            cols.len(),
            cols.first()
        );
        assert!(!cols.is_empty());
    }
    cat.foreign_keys(&owner).await.unwrap();
    assert_eq!(d.quote_identifier("a\"b"), "\"a\"\"b\"");

    // Cancel: a statement that reads no data (DUAL, row cap) with the cancel
    // frame sent right away. Ends cancelled or, if it was faster, done.
    let mut h = d.query("SELECT 1 FROM DUAL WHERE ROWNUM <= 1".into(), opts());
    started(&mut h).await;
    h.cancel();
    let (_, o) = tokio::time::timeout(Duration::from_secs(10), drain(&mut h))
        .await
        .expect("cancel did not end the query");
    assert!(
        matches!(o, Outcome::Cancelled | Outcome::Done { .. }),
        "{o:?}"
    );
    let mut h2 = d.query("SELECT 1 FROM DUAL".into(), opts());
    while let Some(ev) = h2.next().await {
        if matches!(ev, QueryEvent::Finished(_)) {
            break;
        }
    }
    d.shutdown().await;
}

/// Kills only sessions this test opened from a second connection and checks that
/// Oracle reports `ErrorKind::Connect` and the next query on the driver works.
#[tokio::test]
#[ignore = "needs a live Oracle server (ORACLE_TEST_*) whose user may read V$SESSION and has ALTER SYSTEM"]
async fn oracle_killed_session_reports_connect_and_recovers() {
    let d = oracle().await;
    let killer = oracle().await;

    let serial_of = |sid: u64| {
        let killer = &killer;
        async move {
            let mut h = killer.query(
                format!("SELECT SERIAL# FROM V$SESSION WHERE SID = {sid}"),
                opts(),
            );
            let mut serial = None;
            while let Some(ev) = h.next().await {
                match ev {
                    QueryEvent::Batch(b) if b.rows() > 0 => {
                        if let Cell::Text(t) = b.cell(0, 0) {
                            serial = Some(t.trim().to_string());
                        }
                    }
                    QueryEvent::Finished(Outcome::Done { .. }) => {
                        return serial.expect("no V$SESSION row for own SID");
                    }
                    QueryEvent::Finished(other) => {
                        panic!("cannot read SERIAL# for own SID: {other:?}")
                    }
                    _ => {}
                }
            }
            panic!("SERIAL# query ended without Finished");
        }
    };

    let kill_own = |sid: u64, serial: String| {
        let killer = &killer;
        async move {
            let mut h = killer.query(
                format!("ALTER SYSTEM KILL SESSION '{sid},{serial}' IMMEDIATE"),
                opts(),
            );
            let (_, o) = drain(&mut h).await;
            // ORA-00031 ("session marked for kill") is normal when the target
            // session is busy in a call; it must still stay Kind::Query.
            assert!(
                matches!(&o, Outcome::Done { .. })
                    || matches!(&o, Outcome::Failed(e) if e.kind == ErrorKind::Query && e.code == Some(31)),
                "ALTER SYSTEM KILL SESSION failed for own session {sid}: {o:?}"
            );
        }
    };

    // 1. Idle session killed before its next statement.
    let s = d.session().await.unwrap();
    let sid = s.session_id();
    let serial = serial_of(sid).await;
    kill_own(sid, serial).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let mut h = s.query("SELECT 1 FROM DUAL".into(), opts());
    let (_, o) = drain(&mut h).await;
    println!("oracle idle killed session -> {o:?}");
    assert!(
        matches!(&o, Outcome::Failed(e) if e.kind == ErrorKind::Connect),
        "expected Failed(Connect) after idle kill, got {o:?}"
    );
    drop(s);

    // Next query on the pool driver must work.
    let mut h = d.query("SELECT 1 FROM DUAL".into(), opts());
    let (rows, o) = drain(&mut h).await;
    assert!(matches!(o, Outcome::Done { .. }) && rows == 1, "{o:?}");

    // 2. Session killed while a PL/SQL sleep runs.
    let s2 = d.session().await.unwrap();
    let sid2 = s2.session_id();
    let serial2 = serial_of(sid2).await;
    let mut h2 = s2.query("BEGIN DBMS_SESSION.SLEEP(30); END;".into(), opts());
    started(&mut h2).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    kill_own(sid2, serial2).await;
    let (_, o2) = tokio::time::timeout(Duration::from_secs(15), drain(&mut h2))
        .await
        .expect("killed running Oracle session did not finish in 15 s");
    println!("oracle running killed session -> {o2:?}");
    assert!(
        matches!(&o2, Outcome::Failed(e) if e.kind == ErrorKind::Connect),
        "expected Failed(Connect) after mid-query kill, got {o2:?}"
    );
    drop(s2);

    let mut h = d.query("SELECT 1 FROM DUAL".into(), opts());
    let (rows, o) = drain(&mut h).await;
    assert!(matches!(o, Outcome::Done { .. }) && rows == 1, "{o:?}");

    killer.shutdown().await;
    d.shutdown().await;
}
