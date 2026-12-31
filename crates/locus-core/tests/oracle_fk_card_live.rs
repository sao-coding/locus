//! Live foreign-key navigation and linked-row card lookup test against Oracle.
//! Ignored by default and gated by environment:
//! `cargo test -p locus-core --test oracle_fk_card_live -- --ignored --nocapture`
//!
//! Creates only objects prefixed `locus_w_orafk_` / `LOCUS_W_ORAFK_` and drops
//! them afterwards (including on panic). Never prints hosts, users, DSNs or
//! passwords.

#![allow(clippy::print_stdout, clippy::print_stderr, reason = "test output")]

use db_core::complete::Fold;
use db_core::dictionary::{Fetch, Row};
use db_core::locate::oracle_table;
use db_core::sql::single_table_select;
use db_core::{Cell, ConnectOptions, Driver, Outcome, QueryEvent, QueryOptions, TlsMode};
use db_sidecar_client::SidecarDriver;
use locus_core::grid::fknav::{self, KeyPart};
use locus_core::util::copyfmt::{Dialect, Value, is_numeric_type};
use locus_core::util::hexfmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

fn sidecar_exe() -> PathBuf {
    std::env::var_os("SIDECAR_EXE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../sidecar/bin")
                .join(format!("sidecar{}", std::env::consts::EXE_SUFFIX))
        })
}

async fn connect() -> SidecarDriver {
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
    SidecarDriver::spawn_driver(
        &tokio::runtime::Handle::current(),
        sidecar_exe(),
        "oracle",
        opts,
    )
    .await
    .unwrap_or_else(|e| panic!("sidecar did not connect: {:?} {}", e.kind, e.message))
}

async fn exec_ignore_err(d: &SidecarDriver, sql: &str) {
    let mut h = d.query(sql.into(), QueryOptions::default());
    while let Some(ev) = h.next().await {
        if matches!(ev, QueryEvent::Finished(_)) {
            break;
        }
    }
}

async fn exec_ok(d: &SidecarDriver, sql: &str) {
    let mut h = d.query(sql.into(), QueryOptions::default());
    while let Some(ev) = h.next().await {
        if let QueryEvent::Finished(o) = ev {
            assert!(matches!(o, Outcome::Done { .. }), "{sql}: {o:?}");
        }
    }
}

async fn query_one(
    d: &SidecarDriver,
    sql: &str,
) -> Result<(Vec<(String, String)>, Vec<Value>), String> {
    let mut h = d.query(sql.into(), QueryOptions::default());
    let mut cols = Vec::new();
    let mut row = Vec::new();
    while let Some(ev) = h.next().await {
        match ev {
            QueryEvent::Columns(metas) => {
                cols = metas.into_iter().map(|m| (m.name, m.type_name)).collect();
            }
            QueryEvent::Batch(b) => {
                if b.rows() > 0 && row.is_empty() {
                    row = (0..b.columns())
                        .map(|c| match b.cell(0, c) {
                            Cell::Null => Value::Null,
                            Cell::Text(s) => Value::Text(s.to_string()),
                            Cell::Bytes(x) => Value::Hex(
                                hexfmt::prefixed(x, usize::MAX)
                                    .trim_start_matches("0x")
                                    .into(),
                            ),
                        })
                        .collect();
                }
            }
            QueryEvent::Finished(Outcome::Failed(e)) => return Err(format!("{sql}: {e}")),
            QueryEvent::Finished(_) => return Ok((cols, row)),
            _ => {}
        }
    }
    Err(format!("{sql}: stream ended without Finished"))
}

fn oracle_fetch(d: Arc<SidecarDriver>) -> Fetch {
    Arc::new(move |s| {
        let d = d.clone();
        Box::pin(async move {
            let mut h = d.execute(s.sql, s.params, QueryOptions::default());
            let mut out: Vec<Row> = Vec::new();
            while let Some(ev) = h.next().await {
                match ev {
                    QueryEvent::Batch(b) => {
                        for r in 0..b.rows() {
                            out.push(
                                (0..b.columns())
                                    .map(|c| match b.cell(r, c) {
                                        Cell::Text(t) => Some(t.to_string()),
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
    })
}

async fn cleanup(d: &SidecarDriver) {
    exec_ignore_err(d, "DROP SYNONYM LOCUS_W_ORAFK_SYN").await;
    exec_ignore_err(d, "DROP TABLE \"locus_w_orafk_child\" PURGE").await;
    exec_ignore_err(d, "DROP TABLE LOCUS_W_ORAFK_PARENT PURGE").await;
}

#[tokio::test]
#[ignore = "needs a live Oracle server (ORACLE_TEST_* environment)"]
async fn oracle_fk_links_card_lookup_and_synonym() {
    let d = Arc::new(connect().await);
    let owner = std::env::var("ORACLE_TEST_OWNER")
        .unwrap_or_else(|_| env("ORACLE_TEST_USER").to_uppercase());

    // Start clean in case an earlier aborted run left test objects behind.
    cleanup(&d).await;

    let setup_res = async {
        exec_ok(
            &d,
            "CREATE TABLE LOCUS_W_ORAFK_PARENT ( \
                 NUM_ID NUMBER(10) NOT NULL, \
                 VC_CODE VARCHAR2(20) NOT NULL, \
                 CH_TAG CHAR(4) NOT NULL, \
                 DT_KEY DATE NOT NULL, \
                 RW_KEY RAW(8) NOT NULL, \
                 LABEL VARCHAR2(40), \
                 CONSTRAINT LOCUS_W_ORAFK_PK_NUM UNIQUE (NUM_ID), \
                 CONSTRAINT LOCUS_W_ORAFK_PK_VC UNIQUE (VC_CODE), \
                 CONSTRAINT LOCUS_W_ORAFK_PK_CH UNIQUE (CH_TAG), \
                 CONSTRAINT LOCUS_W_ORAFK_PK_DT UNIQUE (DT_KEY), \
                 CONSTRAINT LOCUS_W_ORAFK_PK_RW UNIQUE (RW_KEY) \
             )",
        )
        .await;
        exec_ok(
            &d,
            "CREATE TABLE \"locus_w_orafk_child\" ( \
                 ID NUMBER(10) PRIMARY KEY, \
                 NUM_ID NUMBER(10), \
                 VC_CODE VARCHAR2(20), \
                 CH_TAG CHAR(4), \
                 DT_KEY DATE, \
                 RW_KEY RAW(8), \
                 CONSTRAINT LOCUS_W_ORAFK_FK_NUM FOREIGN KEY (NUM_ID) REFERENCES LOCUS_W_ORAFK_PARENT (NUM_ID), \
                 CONSTRAINT LOCUS_W_ORAFK_FK_VC FOREIGN KEY (VC_CODE) REFERENCES LOCUS_W_ORAFK_PARENT (VC_CODE), \
                 CONSTRAINT LOCUS_W_ORAFK_FK_CH FOREIGN KEY (CH_TAG) REFERENCES LOCUS_W_ORAFK_PARENT (CH_TAG), \
                 CONSTRAINT LOCUS_W_ORAFK_FK_DT FOREIGN KEY (DT_KEY) REFERENCES LOCUS_W_ORAFK_PARENT (DT_KEY), \
                 CONSTRAINT LOCUS_W_ORAFK_FK_RW FOREIGN KEY (RW_KEY) REFERENCES LOCUS_W_ORAFK_PARENT (RW_KEY) \
             )",
        )
        .await;
        exec_ok(
            &d,
            "CREATE SYNONYM LOCUS_W_ORAFK_SYN FOR LOCUS_W_ORAFK_PARENT",
        )
        .await;
        exec_ok(
            &d,
            "INSERT INTO LOCUS_W_ORAFK_PARENT VALUES (42, 'O''Reilly', 'AB', TO_DATE('2026-03-15 09:30:45', 'YYYY-MM-DD HH24:MI:SS'), HEXTORAW('0102AABB'), 'ok')",
        )
        .await;
        exec_ok(
            &d,
            "INSERT INTO \"locus_w_orafk_child\" VALUES (1, 42, 'O''Reilly', 'AB', TO_DATE('2026-03-15 09:30:45', 'YYYY-MM-DD HH24:MI:SS'), HEXTORAW('0102AABB'))",
        )
        .await;
    };
    setup_res.await;

    let result: Result<String, String> = async {
        let cat = d.catalog().ok_or("missing oracle catalog")?;
        let child_sql = "SELECT * FROM \"locus_w_orafk_child\"";
        let child_sel = single_table_select(child_sql, Fold::Upper)
            .ok_or("single_table_select failed for quoted lowercase table")?;
        assert_eq!(child_sel.table.table, "locus_w_orafk_child");

        let child_loc = oracle_table(oracle_fetch(d.clone()), "", &child_sel.table.table)
            .await
            .map_err(|e| e.message)?
            .ok_or("oracle_table did not find quoted lowercase child")?;
        assert_eq!(child_loc.name, "locus_w_orafk_child");

        let syn_sel = single_table_select("SELECT * FROM locus_w_orafk_syn", Fold::Upper)
            .ok_or("single_table_select failed for synonym")?;
        let syn_loc = oracle_table(oracle_fetch(d.clone()), "", &syn_sel.table.table)
            .await
            .map_err(|e| e.message)?
            .ok_or("oracle_table did not resolve synonym")?;
        assert_eq!(syn_loc.name, "LOCUS_W_ORAFK_PARENT");

        let t0 = Instant::now();
        let child_fks = cat
            .table_foreign_keys(&child_loc.schema, &child_loc.name)
            .ok_or("Oracle should use table_foreign_keys")?
            .await
            .map_err(|e| e.message)?;
        let per_table_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let t1 = Instant::now();
        let _all_fks = cat
            .foreign_keys(&child_loc.schema)
            .await
            .map_err(|e| e.message)?;
        let whole_schema_ms = t1.elapsed().as_secs_f64() * 1000.0;
        println!(
            "FK timing: table_foreign_keys={per_table_ms:.1}ms ({} fks), foreign_keys={whole_schema_ms:.1}ms ({} fks)",
            child_fks.len(),
            _all_fks.len()
        );
        assert_eq!(child_fks.len(), 5, "expected 5 outgoing FKs: {child_fks:?}");

        let parent_fks = cat
            .table_foreign_keys(&syn_loc.schema, &syn_loc.name)
            .ok_or("Oracle should use table_foreign_keys for parent")?
            .await
            .map_err(|e| e.message)?;
        assert_eq!(parent_fks.len(), 5, "expected 5 incoming FKs: {parent_fks:?}");

        // Query the child row and follow every single FK column to the parent.
        let (cols, row) = query_one(&d, child_sql).await?;
        let col_names: Vec<String> = cols.iter().map(|(n, _)| n.clone()).collect();
        let quote = |s: &str| d.quote_identifier(s);
        let mut type_report = Vec::new();
        for c in 1..cols.len() {
            let links = fknav::outgoing(&child_fks, &child_loc.name, &col_names, c);
            assert_eq!(links.len(), 1, "column {} should have 1 outgoing FK", cols[c].0);
            let l = &links[0];
            let parts = vec![KeyPart {
                column: l.fk.ref_columns[0].clone(),
                value: row[c].clone(),
                numeric: is_numeric_type(&cols[c].1),
                type_name: cols[c].1.clone(),
            }];
            let raw_sql = fknav::select_where(Dialect::Oracle, &quote, &l.fk.ref_schema, &l.fk.ref_table, &parts);
            assert!(!raw_sql.ends_with(';'));
            let card_sql = fknav::first_row_sql(Dialect::Oracle, &raw_sql);
            let (_, parent_row) = query_one(&d, &card_sql).await?;
            assert!(!parent_row.is_empty(), "no parent row for {card_sql}");
            assert_eq!(parent_row[5], Value::Text("ok".into()));
            type_report.push(format!("{} ({})", cols[c].0, cols[c].1));
        }

        // Also follow one incoming FK from parent -> quoted lowercase child.
        let (pcols, prow) = query_one(&d, "SELECT * FROM LOCUS_W_ORAFK_PARENT").await?;
        let pnames: Vec<String> = pcols.iter().map(|(n, _)| n.clone()).collect();
        let inc = fknav::incoming(&parent_fks, &syn_loc.schema, &syn_loc.name, &pnames, 0);
        assert_eq!(inc.len(), 1);
        let inc_parts = vec![KeyPart {
            column: inc[0].fk.columns[0].clone(),
            value: prow[0].clone(),
            numeric: is_numeric_type(&pcols[0].1),
            type_name: pcols[0].1.clone(),
        }];
        let inc_sql = fknav::select_where(Dialect::Oracle, &quote, &syn_loc.schema, &inc[0].fk.table, &inc_parts);
        let (_, child_row) = query_one(&d, &inc_sql).await?;
        assert!(!child_row.is_empty(), "no child row for {inc_sql}");
        assert_eq!(child_row[0], Value::Text("1".into()));

        Ok(format!(
            "owner={owner} ok; verified types: {}",
            type_report.join(", ")
        ))
    }
    .await;

    cleanup(&d).await;
    d.shutdown().await;
    match result {
        Ok(msg) => println!("{msg}"),
        Err(e) => panic!("{e}"),
    }
}
