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

/// First cell of every row as text, notices, and terminal outcome.
async fn collect_oracle(mut h: db_core::QueryHandle) -> (Vec<String>, Vec<String>, Outcome) {
    use db_core::Cell;
    let (mut cells, mut notices) = (Vec::new(), Vec::new());
    loop {
        match tokio::time::timeout(Duration::from_secs(60), h.next())
            .await
            .expect("no event in 60 s")
        {
            Some(QueryEvent::Batch(b)) => {
                for r in 0..b.rows() {
                    cells.push(match b.cell(r, 0) {
                        Cell::Null => "NULL".into(),
                        Cell::Text(t) => t.to_string(),
                        Cell::Bytes(x) => format!("{x:?}"),
                    });
                }
            }
            Some(QueryEvent::Notice { text, .. }) => notices.push(text),
            Some(QueryEvent::Finished(o)) => return (cells, notices, o),
            Some(_) => {}
            None => panic!("stream ended without Finished"),
        }
    }
}

/// Verifies server-side read-only mode on Oracle via `Driver::set_read_only`.
/// Creates only `LOCUS_W_PRODRO_RS` and drops it afterwards.
/// Run with:
/// `cargo test -p db-sidecar-client --test oracle_live oracle_read_only -- --ignored`
#[tokio::test]
#[ignore = "needs a live Oracle server (ORACLE_TEST_* environment) with write access"]
async fn oracle_read_only_blocks_dml_and_keeps_reads() {
    use db_core::{Param, QueryOptions};
    let d = oracle().await;
    let obs = oracle().await;
    let tbl = "LOCUS_W_PRODRO_RS";
    let drop_sql = format!(
        "BEGIN EXECUTE IMMEDIATE 'DROP TABLE {tbl} PURGE'; \
         EXCEPTION WHEN OTHERS THEN IF SQLCODE != -942 THEN RAISE; END IF; END;"
    );
    let (_, _, o) = collect_oracle(d.query(drop_sql.clone(), opts())).await;
    assert!(matches!(o, Outcome::Done { .. }), "pre-drop: {o:?}");
    let (_, _, o) = collect_oracle(d.query(
        format!(
            "CREATE TABLE {tbl} (ID NUMBER PRIMARY KEY, V VARCHAR2(50)); \
             INSERT INTO {tbl} VALUES (1, 'init'); \
             COMMIT"
        ),
        opts(),
    ))
    .await;
    assert!(matches!(o, Outcome::Done { .. }), "setup: {o:?}");

    // Wait past Oracle's 1-second LAST_DDL_TIME granularity so SET TRANSACTION READ ONLY
    // does not raise ORA-01466 on the freshly created table.
    tokio::time::sleep(Duration::from_secs(2)).await;

    let result = async {
        let expect_ora1456 = |label: &str, o: Outcome| {
            assert!(
                matches!(&o, Outcome::Failed(e) if e.code == Some(1456)),
                "{label}: expected ORA-01456, got {o:?}"
            );
        };

        d.set_read_only(true);

        // 1. Pooled DML statements sent straight to the driver are refused.
        for (label, sql) in [
            (
                "pooled INSERT",
                format!("INSERT INTO {tbl} VALUES (2, 'a')"),
            ),
            (
                "pooled UPDATE",
                format!("UPDATE {tbl} SET V = 'x' WHERE ID = 1"),
            ),
            ("pooled DELETE", format!("DELETE FROM {tbl} WHERE ID = 1")),
            (
                "pooled MERGE",
                format!(
                    "MERGE INTO {tbl} t USING (SELECT 1 ID, 'm' V FROM DUAL) s \
                     ON (t.ID = s.ID) WHEN MATCHED THEN UPDATE SET t.V = s.V"
                ),
            ),
        ] {
            let (_, _, o) = collect_oracle(d.query(sql, opts())).await;
            expect_ora1456(label, o);
        }
        // Bound-parameter INSERT via execute() is also refused.
        let (_, _, o) = collect_oracle(d.execute(
            format!("INSERT INTO {tbl} VALUES (?, ?)"),
            vec![Param::Text("3".into()), Param::Text("b".into())],
            opts(),
        ))
        .await;
        expect_ora1456("pooled execute INSERT", o);

        // 2. Ordinary reads, dictionary reads, DBMS_METADATA.GET_DDL, streaming,
        // DBMS_OUTPUT and cancel keep working while read-only is on.
        let (rows, _, o) =
            collect_oracle(d.query(format!("SELECT COUNT(*) FROM {tbl}"), opts())).await;
        assert!(
            matches!(o, Outcome::Done { rows: 1 }) && rows == ["1"],
            "{rows:?} {o:?}"
        );

        let owner = std::env::var("ORACLE_TEST_OWNER")
            .unwrap_or_else(|_| env("ORACLE_TEST_USER").to_uppercase());
        let cat = d.catalog().expect("oracle catalog");
        let objs = cat.objects(&owner).await.expect("catalog objects");
        assert!(objs.iter().any(|x| x.name == tbl));
        let cols = cat.columns(&owner, tbl).await.expect("catalog columns");
        assert_eq!(cols.len(), 2);

        let (ddl_rows, _, o) = collect_oracle(d.query(
            format!("SELECT DBMS_METADATA.GET_DDL('TABLE', '{tbl}') FROM DUAL"),
            opts(),
        ))
        .await;
        assert!(
            matches!(o, Outcome::Done { rows: 1 })
                && ddl_rows.first().is_some_and(|s| s.contains(tbl)),
            "GET_DDL failed under read-only: {o:?}"
        );

        // Streaming across multiple batches.
        let stream_opts = QueryOptions {
            batch_rows: 2,
            ..opts()
        };
        let (rows, _, o) = collect_oracle(d.query(
            "SELECT LEVEL FROM DUAL CONNECT BY LEVEL <= 7".into(),
            stream_opts,
        ))
        .await;
        assert!(
            matches!(o, Outcome::Done { rows: 7 }) && rows.len() == 7,
            "{rows:?} {o:?}"
        );

        // DBMS_OUTPUT works and does not escape read-only.
        let (_, notices, o) =
            collect_oracle(d.query("BEGIN DBMS_OUTPUT.PUT_LINE('ro_rs'); END;".into(), opts()))
                .await;
        assert!(
            matches!(o, Outcome::Done { .. }) && notices == ["ro_rs"],
            "{notices:?} {o:?}"
        );
        let (_, _, o) =
            collect_oracle(d.query(format!("INSERT INTO {tbl} VALUES (4, 'c')"), opts())).await;
        expect_ora1456("pooled INSERT after DBMS_OUTPUT", o);

        // Cancel while read-only ends cleanly and leaves the guard active.
        let mut h = d.query(
            "SELECT LEVEL FROM DUAL CONNECT BY LEVEL <= 1000".into(),
            opts(),
        );
        started(&mut h).await;
        h.cancel();
        let (_, o) = tokio::time::timeout(Duration::from_secs(10), drain(&mut h))
            .await
            .expect("cancel did not finish");
        assert!(
            matches!(o, Outcome::Cancelled | Outcome::Done { .. }),
            "{o:?}"
        );
        let (_, _, o) =
            collect_oracle(d.query(format!("INSERT INTO {tbl} VALUES (5, 'd')"), opts())).await;
        expect_ora1456("pooled INSERT after cancel", o);

        // 3. Pinned session: opened read-only, follows unlock/relock without reconnect,
        // keeps snapshots fresh between statements, and leaves open user transactions intact.
        let s = d.session().await.expect("open pinned session");
        let sid = s.session_id();
        assert_ne!(sid, 0);

        let (_, notices, o) =
            collect_oracle(s.query("BEGIN DBMS_OUTPUT.PUT_LINE('pin_ro'); END;".into(), opts()))
                .await;
        assert!(
            matches!(o, Outcome::Done { .. }) && notices == ["pin_ro"],
            "{notices:?} {o:?}"
        );
        let (_, _, o) =
            collect_oracle(s.query(format!("INSERT INTO {tbl} VALUES (6, 'e')"), opts())).await;
        expect_ora1456("pinned INSERT while locked", o);

        // Snapshot freshness: a row committed by `obs` is visible on the next SELECT.
        let (_, _, o) = collect_oracle(obs.query(
            format!("INSERT INTO {tbl} VALUES (10, 'obs'); COMMIT"),
            opts(),
        ))
        .await;
        assert!(matches!(o, Outcome::Done { .. }), "{o:?}");
        let (rows, _, o) =
            collect_oracle(s.query(format!("SELECT COUNT(*) FROM {tbl}"), opts())).await;
        assert!(
            matches!(o, Outcome::Done { rows: 1 }) && rows == ["2"],
            "stale snapshot: {rows:?} {o:?}"
        );

        // Open read-only user tx survives unlock; next tx writes normally.
        let (_, _, o) = collect_oracle(s.query("START TRANSACTION".into(), opts())).await;
        assert!(matches!(o, Outcome::Done { .. }), "{o:?}");
        let (_, _, o) =
            collect_oracle(s.query(format!("SELECT COUNT(*) FROM {tbl}"), opts())).await;
        assert!(matches!(o, Outcome::Done { .. }), "{o:?}");
        d.set_read_only(false);
        let (_, _, o) = collect_oracle(s.query(
            format!("INSERT INTO {tbl} VALUES (11, 'old_ro_tx')"),
            opts(),
        ))
        .await;
        expect_ora1456("unlock must not affect open RO user tx", o);
        let (_, _, o) = collect_oracle(s.query("ROLLBACK".into(), opts())).await;
        assert!(matches!(o, Outcome::Done { .. }), "{o:?}");
        let (_, _, o) =
            collect_oracle(s.query(format!("INSERT INTO {tbl} VALUES (12, 'unlocked')"), opts()))
                .await;
        assert!(
            matches!(o, Outcome::Done { .. }),
            "pinned write after unlock: {o:?}"
        );
        let (rows, _, _) = collect_oracle(s.query(
            "SELECT SYS_CONTEXT('USERENV', 'SID') FROM DUAL".into(),
            opts(),
        ))
        .await;
        assert_eq!(
            rows,
            [sid.to_string()],
            "pinned session reconnected on unlock"
        );

        // Open read-write user tx survives relock without commit or rollback.
        let (_, _, o) = collect_oracle(s.query("START TRANSACTION".into(), opts())).await;
        assert!(matches!(o, Outcome::Done { .. }), "{o:?}");
        let (_, _, o) =
            collect_oracle(s.query(format!("INSERT INTO {tbl} VALUES (13, 'dirty')"), opts()))
                .await;
        assert!(matches!(o, Outcome::Done { .. }), "{o:?}");
        d.set_read_only(true);
        let (obs_rows, _, _) =
            collect_oracle(obs.query(format!("SELECT COUNT(*) FROM {tbl}"), opts())).await;
        assert_eq!(obs_rows, ["3"], "relock silently committed open user tx");
        let (pin_rows, _, _) =
            collect_oracle(s.query(format!("SELECT COUNT(*) FROM {tbl}"), opts())).await;
        assert_eq!(pin_rows, ["4"], "relock silently rolled back open user tx");
        let (_, _, o) = collect_oracle(s.query("ROLLBACK".into(), opts())).await;
        assert!(matches!(o, Outcome::Done { .. }), "{o:?}");
        let (_, _, o) =
            collect_oracle(s.query(format!("INSERT INTO {tbl} VALUES (14, 'relocked')"), opts()))
                .await;
        expect_ora1456("pinned INSERT after relock", o);

        // Pooled write works again once turned off.
        d.set_read_only(false);
        let (_, _, o) =
            collect_oracle(d.query(format!("INSERT INTO {tbl} VALUES (15, 'pool_rw')"), opts()))
                .await;
        assert!(
            matches!(o, Outcome::Done { .. }),
            "pooled write after unlock: {o:?}"
        );
        drop(s);
    };

    let outcome = tokio::time::timeout(Duration::from_secs(60), result).await;
    d.set_read_only(false);
    let (_, _, drop_o) = collect_oracle(obs.query(drop_sql, opts())).await;
    let (left, _, _) = collect_oracle(obs.query(
        format!("SELECT COUNT(*) FROM ALL_OBJECTS WHERE OBJECT_NAME = '{tbl}'"),
        opts(),
    ))
    .await;
    d.shutdown().await;
    obs.shutdown().await;
    assert!(matches!(drop_o, Outcome::Done { .. }), "drop: {drop_o:?}");
    assert_eq!(left, ["0"], "{tbl} left behind in ALL_OBJECTS");
    outcome.expect("test timed out");
}
