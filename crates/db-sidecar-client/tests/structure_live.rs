//! Table structure on Oracle through the sidecar. Ignored by default:
//! `cargo test -p db-sidecar-client --test structure_live -- --ignored`
//! READ ONLY: dictionary SELECT statements, each capped; picks one small table of the
//! connected user. Only with ORACLE_TEST_WRITE=1 it makes and drops its own,
//! `WB_TEST_STRUCT`. Same ORACLE_TEST_* environment as `oracle_live.rs`.
mod common;
use common::*;
use db_core::{ConnectOptions, DbObjectKind, Driver, Outcome, QueryEvent, TlsMode};
use db_sidecar_client::SidecarDriver;

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

async fn connect() -> SidecarDriver {
    let options = ConnectOptions {
        allow_legacy_certs: false,
        program: None,
        windows_auth: false,
        server_spn: None,
        host: env("ORACLE_TEST_HOST"),
        port: env("ORACLE_TEST_PORT").parse().expect("ORACLE_TEST_PORT"),
        user: env("ORACLE_TEST_USER"),
        password: env("ORACLE_TEST_PASSWORD"),
        database: Some(env("ORACLE_TEST_SERVICE")),
        tls: TlsMode::Disabled,
    };
    SidecarDriver::spawn_driver(
        &tokio::runtime::Handle::current(),
        sidecar_exe(),
        "oracle",
        options,
    )
    .await
    .unwrap_or_else(|e| panic!("sidecar did not connect: {:?} {}", e.kind, e.message))
}

#[tokio::test]
#[ignore = "needs a live Oracle server (ORACLE_TEST_* environment)"]
async fn structure_of_a_user_table() {
    let d = connect().await;
    let owner = std::env::var("ORACLE_TEST_OWNER")
        .unwrap_or_else(|_| env("ORACLE_TEST_USER").to_uppercase());
    let c = d.catalog().unwrap();
    let own = std::env::var("ORACLE_TEST_WRITE").is_ok_and(|v| v == "1");
    let t = if own {
        run(
            &d,
            "CREATE TABLE WB_TEST_STRUCT (A NUMBER PRIMARY KEY, B VARCHAR2(9) CHECK (B > 'a'))",
        )
        .await;
        "WB_TEST_STRUCT".to_string()
    } else {
        let tables = c
            .list_objects(&owner, DbObjectKind::Table, 5)
            .await
            .unwrap();
        tables.first().expect("no table in the schema").name.clone()
    };
    let s = c.structure(&owner, &t, 200).await;
    let ddl = c.ddl(&owner, DbObjectKind::Table, &t).await;
    if own {
        run(&d, "DROP TABLE WB_TEST_STRUCT PURGE").await;
    }
    let s = s.unwrap();
    assert!(!s.columns.is_empty(), "{t}");
    assert!(s.columns.iter().all(|c| !c.type_name.is_empty()));
    println!(
        "{t}: {} columns, {} indexes, {} fks, {} referenced by, {} checks, {} triggers",
        s.columns.len(),
        s.indexes.len(),
        s.foreign_keys.len(),
        s.referenced_by.len(),
        s.checks.len(),
        s.triggers.len()
    );
    assert!(ddl.is_ok(), "{ddl:?}");
    if own {
        assert_eq!((s.columns.len(), s.indexes.len()), (2, 1));
    }
}

async fn run(d: &SidecarDriver, sql: &str) {
    let mut h = d.query(sql.into(), opts());
    while let Some(ev) = h.next().await {
        if let QueryEvent::Finished(o) = ev {
            assert!(matches!(o, Outcome::Done { .. }), "{sql}: {o:?}");
        }
    }
}

/// `ORACLE_TEST_SYNONYM` = `schema.name` of a synonym of a table, in any case.
#[tokio::test]
#[ignore = "needs a live Oracle server (ORACLE_TEST_* environment)"]
async fn structure_behind_a_synonym() {
    let written = env("ORACLE_TEST_SYNONYM");
    let (schema, name) = written.split_once('.').expect("schema.name");
    let d = std::sync::Arc::new(connect().await);
    let run = d.clone();
    let fetch: db_core::dictionary::Fetch = std::sync::Arc::new(move |s| {
        let d = run.clone();
        Box::pin(async move {
            let mut h = d.execute(s.sql, s.params, opts());
            let mut out = Vec::new();
            while let Some(ev) = h.next().await {
                match ev {
                    QueryEvent::Batch(b) => {
                        for r in 0..b.rows() {
                            out.push(
                                (0..b.columns())
                                    .map(|c| match b.cell(r, c) {
                                        db_core::Cell::Text(t) => Some(t.to_string()),
                                        _ => None,
                                    })
                                    .collect(),
                            );
                        }
                    }
                    QueryEvent::Finished(Outcome::Failed(e)) => return Err(e),
                    _ => {}
                }
            }
            Ok(out)
        })
    });
    let o = db_core::locate::oracle_table(fetch, schema, name)
        .await
        .unwrap()
        .expect("not found");
    let c = d.catalog().unwrap();
    let s = c.structure(&o.schema, &o.name, 200).await.unwrap();
    let ddl = c.ddl(&o.schema, o.kind, &o.name).await.unwrap();
    println!(
        "{written} -> {}.{}: {} columns, {} indexes, DDL {} bytes",
        o.schema,
        o.name,
        s.columns.len(),
        s.indexes.len(),
        ddl.len()
    );
    assert!(!s.columns.is_empty() && ddl.contains(&o.name));
}
