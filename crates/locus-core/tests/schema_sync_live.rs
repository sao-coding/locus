//! Live end-to-end "Compare structure" + sync SQL tests against real servers:
//! - MySQL 8.4 (`MYSQL_TEST_DSN`, or `BENCH_DSN` if MySQL)
//! - MariaDB 11 (`MARIADB_TEST_DSN`, or `BENCH_DSN` if MariaDB)
//! - PostgreSQL 17 (`PG_TEST_PASSWORD`, `PG_TEST_HOST`, `PG_TEST_PORT`, `PG_TEST_USER`,
//!   `PG_TEST_DB`, `PG_TEST_TLS`)
//! - SQL Server 2022 (`MSSQL_TEST_HOST`, `MSSQL_TEST_PORT`, `MSSQL_TEST_USER`, `MSSQL_TEST_PASSWORD`)
//! - Oracle 23 Free (`ORACLE_TEST_HOST`, `ORACLE_TEST_PORT`, `ORACLE_TEST_SERVICE`,
//!   `ORACLE_TEST_USER`, `ORACLE_TEST_PASSWORD`, `ORACLE_TEST_WRITE`)
//!
//! Creates only temporary schemas/databases/users named `locus_cmp_<random>_{s,t}`
//! and always drops them at the end, including when an assertion fails.
//! Tests skip cleanly when the matching environment variables are absent.

#![allow(clippy::print_stdout, clippy::print_stderr, reason = "test output")]

use db_core::{
    Cell, ConnectOptions, DbObjectKind, Driver, Outcome, QueryEvent, QueryOptions, TlsMode,
};
use db_postgres::PgDriver;
use locus_core::connection::driver::DriverHandle;
use locus_core::connection::schema_diff::{self, DiffStatus, SchemaCaps, SchemaSnapshot, TableDef};
use locus_core::connection::store::{DbKind, Tls, parse_dsn};
use locus_core::query::alter_columns::{MysqlCaps, MysqlFlavor};
use locus_core::query::schema_sync;
use locus_core::util::copyfmt::Dialect;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(1);

fn rand_pair(prefix: &str) -> (String, String) {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let pid = std::process::id() as u128;
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed) as u128;
    let hex = format!(
        "{:06x}",
        ((nanos ^ (pid << 16) ^ (seq << 8)) & 0xff_ffff) as u32
    );
    (
        format!("locus_cmp_{prefix}{hex}_s"),
        format!("locus_cmp_{prefix}{hex}_t"),
    )
}

async fn exec_all(d: &dyn Driver, stmts: &[String]) {
    for sql in stmts {
        let mut h = d.query(sql.clone(), QueryOptions::default());
        while let Some(ev) = h.next().await {
            if let QueryEvent::Finished(Outcome::Failed(e)) = ev {
                panic!("SQL failed: {sql}\nerror: {e}");
            }
        }
    }
}

async fn exec_ignore_err(d: &dyn Driver, sql: &str) {
    let mut h = d.query(sql.to_string(), QueryOptions::default());
    while let Some(ev) = h.next().await {
        if let QueryEvent::Finished(Outcome::Failed(e)) = ev {
            eprintln!("(cleanup note) {sql}: {e}");
        }
    }
}

async fn query_rows(d: &dyn Driver, sql: &str) -> Vec<Vec<Option<String>>> {
    let mut h = d.query(sql.to_string(), QueryOptions::default());
    let mut rows = Vec::new();
    while let Some(ev) = h.next().await {
        match ev {
            QueryEvent::Batch(b) => {
                for r in 0..b.rows() {
                    rows.push(
                        (0..b.columns())
                            .map(|c| match b.cell(r, c) {
                                Cell::Null => None,
                                Cell::Text(s) => Some(s.to_string()),
                                Cell::Bytes(x) => Some(String::from_utf8_lossy(x).into_owned()),
                            })
                            .collect(),
                    );
                }
            }
            QueryEvent::Finished(Outcome::Failed(e)) => {
                panic!("SQL failed: {sql}\nerror: {e}");
            }
            _ => {}
        }
    }
    rows
}

async fn read_snapshot(
    d: &dyn Driver,
    schema: &str,
    dialect: Dialect,
    is_mariadb: bool,
) -> SchemaSnapshot {
    let cat = d.catalog().expect("catalog");
    let objs = cat
        .list_objects(schema, DbObjectKind::Table, 500)
        .await
        .expect("list tables");
    let mut tables = Vec::with_capacity(objs.len());
    for o in objs {
        let st = cat
            .structure(schema, &o.name, 500)
            .await
            .unwrap_or_else(|e| panic!("structure({schema}.{}): {e}", o.name));
        tables.push(TableDef {
            name: o.name,
            columns: st.columns,
            indexes: st.indexes,
            foreign_keys: st.foreign_keys,
            checks: st.checks,
            detail_loaded: true,
            fks_loaded: true,
            detail_error: None,
            detail_truncated: false,
        });
    }
    SchemaSnapshot {
        schema: schema.to_string(),
        tables,
        caps: SchemaCaps::default(),
        dialect: Some(dialect),
        is_mariadb,
        truncated: false,
        fk_error: None,
        note: None,
    }
}

fn all_selectable(dialect: Dialect, cmp: &schema_diff::SchemaCompare) -> HashSet<String> {
    let mut sel = HashSet::new();
    for tb in &cmp.tables {
        match tb.status {
            DiffStatus::OnlySource | DiffStatus::OnlyTarget => {
                if schema_sync::table_selectable(Some(dialect), tb) {
                    sel.insert(tb.name.clone());
                }
            }
            DiffStatus::Changed => {
                for it in &tb.items {
                    if schema_sync::item_selectable(Some(dialect), tb, it) {
                        sel.insert(it.key.clone());
                    }
                }
            }
            DiffStatus::Same => {}
        }
    }
    sel
}

async fn run_two_rounds(
    label: &str,
    d: &DriverHandle,
    kind: DbKind,
    dialect: Dialect,
    mysql_caps: MysqlCaps,
    is_mariadb: bool,
    src_schema: &str,
    tgt_schema: &str,
) {
    let quote = |n: &str| d.quote_identifier(n);

    // Round 1: default selection (safe items only).
    let src = read_snapshot(d, src_schema, dialect, is_mariadb).await;
    let tgt = read_snapshot(d, tgt_schema, dialect, is_mariadb).await;
    let cmp1 = schema_diff::compare_schemas(&src, &tgt);
    let sel1 = schema_sync::default_selection(Some(dialect), &cmp1);
    let plan1 = schema_sync::generate(kind, kind, mysql_caps, &cmp1, &sel1, &quote);
    assert!(
        plan1.can_sync,
        "[{label}] round 1 blocked: {:?}",
        plan1.blocked_reason
    );
    let stmts1: Vec<String> = plan1.statements.iter().map(|s| s.sql.clone()).collect();
    println!(
        "[{label}] round 1 ({} stmts):\n{}",
        stmts1.len(),
        stmts1.join(";\n")
    );
    assert!(
        !stmts1.is_empty(),
        "[{label}] round 1 expected SQL statements"
    );
    exec_all(d, &stmts1).await;

    let src2 = read_snapshot(d, src_schema, dialect, is_mariadb).await;
    let tgt2 = read_snapshot(d, tgt_schema, dialect, is_mariadb).await;
    let cmp2 = schema_diff::compare_schemas(&src2, &tgt2);
    let mut still_default = Vec::new();
    for tb in &cmp2.tables {
        if matches!(tb.status, DiffStatus::OnlySource | DiffStatus::OnlyTarget)
            && sel1.contains(&tb.name)
        {
            still_default.push(tb.name.clone());
        } else if tb.status == DiffStatus::Changed {
            for it in &tb.items {
                if it.is_diff() && sel1.contains(&it.key) {
                    still_default.push(format!("{}: {:?}", it.key, it.status));
                }
            }
        }
    }
    assert!(
        still_default.is_empty(),
        "[{label}] round 1 default-selected diffs still present after sync: {still_default:?}\nfull report:\n{}",
        cmp2.report(src_schema, tgt_schema)
    );

    // Round 2: everything selectable ticked (including drops, narrowing, NOT NULL, unique idx).
    let sel2 = all_selectable(dialect, &cmp2);
    let plan2 = schema_sync::generate(kind, kind, mysql_caps, &cmp2, &sel2, &quote);
    assert!(
        plan2.can_sync,
        "[{label}] round 2 blocked: {:?}",
        plan2.blocked_reason
    );
    let stmts2: Vec<String> = plan2.statements.iter().map(|s| s.sql.clone()).collect();
    println!(
        "[{label}] round 2 ({} stmts):\n{}",
        stmts2.len(),
        stmts2.join(";\n")
    );
    exec_all(d, &stmts2).await;

    let src3 = read_snapshot(d, src_schema, dialect, is_mariadb).await;
    let tgt3 = read_snapshot(d, tgt_schema, dialect, is_mariadb).await;
    let cmp3 = schema_diff::compare_schemas(&src3, &tgt3);
    let mut remaining = Vec::new();
    for tb in &cmp3.tables {
        if matches!(tb.status, DiffStatus::OnlySource | DiffStatus::OnlyTarget)
            && schema_sync::table_selectable(Some(dialect), tb)
        {
            remaining.push(tb.name.clone());
        } else if tb.status == DiffStatus::Changed {
            for it in &tb.items {
                if it.is_diff() && schema_sync::item_selectable(Some(dialect), tb, it) {
                    remaining.push(format!("{} ({:?})", it.key, it.status));
                }
            }
        }
    }
    assert!(
        remaining.is_empty(),
        "[{label}] round 2 selectable diffs still present after sync: {remaining:?}\nfull report:\n{}",
        cmp3.report(src_schema, tgt_schema)
    );
    println!("[{label}] round 1 & round 2 passed cleanly!");
}

// ---------- MySQL / MariaDB ----------

async fn connect_mysql_flavor(
    want_flavor: MysqlFlavor,
) -> Option<(Arc<DriverHandle>, String, MysqlFlavor)> {
    let primary_var = match want_flavor {
        MysqlFlavor::MariaDb => "MARIADB_TEST_DSN",
        MysqlFlavor::Mysql => "MYSQL_TEST_DSN",
    };
    let label = match want_flavor {
        MysqlFlavor::MariaDb => "MariaDB",
        MysqlFlavor::Mysql => "MySQL",
    };
    let dsn = if let Ok(v) = std::env::var(primary_var)
        && !v.trim().is_empty()
    {
        v
    } else if let Ok(v) = std::env::var("BENCH_DSN")
        && !v.trim().is_empty()
    {
        v
    } else {
        eprintln!("SKIPPED ({label}): neither {primary_var} nor BENCH_DSN is set");
        return None;
    };
    let (mut c, pw) = parse_dsn(&dsn).expect("valid DSN");
    c.tls = Tls::Disabled;
    let rt = tokio::runtime::Handle::current();
    let d = Arc::new(
        DriverHandle::connect(&rt, &c, pw, Default::default())
            .await
            .expect("connect to MySQL/MariaDB"),
    );
    let rows = query_rows(&*d, "SELECT VERSION()").await;
    let ver = rows
        .first()
        .and_then(|r| r.first())
        .and_then(|c| c.clone())
        .unwrap_or_default();
    let detected = MysqlFlavor::from_version(Some(&ver));
    if detected != want_flavor {
        if std::env::var(primary_var).is_ok_and(|v| !v.trim().is_empty()) {
            panic!("{primary_var} pointed to {ver} ({detected:?}), expected {want_flavor:?}");
        }
        eprintln!("SKIPPED ({label}): BENCH_DSN is {detected:?} ({ver})");
        return None;
    }
    Some((d, ver, detected))
}

async fn run_mysql_family(want: MysqlFlavor) {
    let Some((d, ver, flavor)) = connect_mysql_flavor(want).await else {
        return;
    };
    let caps = MysqlCaps::from_version(Some(&ver));
    let is_mariadb = flavor == MysqlFlavor::MariaDb;
    let label = if is_mariadb { "MariaDB" } else { "MySQL" };
    let prefix = if is_mariadb { "ma" } else { "my" };
    let (src, tgt) = rand_pair(prefix);
    let q = |n: &str| d.quote_identifier(n);
    let qs = q(&src);
    let qt = q(&tgt);

    println!("[{label}] version={ver}, schemas={src}, {tgt}");
    exec_all(
        &*d,
        &[
            format!("CREATE DATABASE {qs}"),
            format!("CREATE DATABASE {qt}"),
        ],
    )
    .await;

    let d_run = d.clone();
    let src_run = src.clone();
    let tgt_run = tgt.clone();
    let res = tokio::spawn(async move {
        let qs = d_run.quote_identifier(&src_run);
        let qt = d_run.quote_identifier(&tgt_run);
        // Source schema fixtures.
        exec_all(
            &*d_run,
            &[
                format!(
                    "CREATE TABLE {qs}.`ref_t` (
                        `id` INT NOT NULL AUTO_INCREMENT PRIMARY KEY,
                        `code` VARCHAR(20) NOT NULL
                    )"
                ),
                format!(
                    "CREATE TABLE {qs}.`missing_parent` (
                        `id` INT NOT NULL AUTO_INCREMENT PRIMARY KEY,
                        `status` VARCHAR(20) NOT NULL DEFAULT 'pending' COMMENT 'row status',
                        `updated_at` DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
                        `qty` INT NOT NULL DEFAULT 0,
                        CONSTRAINT `ck_mp_qty` CHECK (`qty` >= 0),
                        KEY `idx_mp_status` (`status`),
                        UNIQUE KEY `uq_mp_code_qty` (`status`, `qty`)
                    )"
                ),
                format!(
                    "CREATE TABLE {qs}.`missing_child` (
                        `id` INT NOT NULL AUTO_INCREMENT PRIMARY KEY,
                        `parent_id` INT NOT NULL,
                        `note` VARCHAR(100) NULL COMMENT 'child note',
                        CONSTRAINT `fk_mc_parent` FOREIGN KEY (`parent_id`) REFERENCES {qs}.`missing_parent` (`id`)
                    )"
                ),
                format!(
                    "CREATE TABLE {qs}.`items` (
                        `id` INT NOT NULL PRIMARY KEY,
                        `ref_id` INT NULL,
                        `title` VARCHAR(120) NOT NULL DEFAULT 'untitled' COMMENT 'item title',
                        `code` VARCHAR(30) NOT NULL,
                        `note` VARCHAR(100) NULL COMMENT 'added note',
                        `req_col` VARCHAR(20) NOT NULL,
                        `keep_cmt` VARCHAR(40) NULL,
                        `qty` INT NOT NULL DEFAULT 1,
                        KEY `idx_items_note` (`note`),
                        UNIQUE KEY `uq_items_code` (`code`),
                        CONSTRAINT `fk_items_ref` FOREIGN KEY (`ref_id`) REFERENCES {qs}.`ref_t` (`id`),
                        CONSTRAINT `ck_items_qty` CHECK (`qty` > 0)
                    )"
                ),
            ],
        )
        .await;

        // Target schema fixtures (differs in safe & risky ways + mutually referencing extra tables).
        exec_all(
            &*d_run,
            &[
                format!(
                    "CREATE TABLE {qt}.`ref_t` (
                        `id` INT NOT NULL AUTO_INCREMENT PRIMARY KEY,
                        `code` VARCHAR(20) NOT NULL
                    )"
                ),
                format!(
                    "CREATE TABLE {qt}.`items` (
                        `id` INT NOT NULL PRIMARY KEY,
                        `ref_id` INT NULL,
                        `title` VARCHAR(40) NULL DEFAULT 'old',
                        `code` VARCHAR(80) NOT NULL,
                        `keep_cmt` VARCHAR(40) NULL COMMENT 'target comment kept',
                        `old_col` VARCHAR(50) NULL,
                        `qty` INT NOT NULL DEFAULT 0,
                        KEY `idx_items_old` (`old_col`),
                        CONSTRAINT `ck_items_old` CHECK (`qty` >= 0)
                    )"
                ),
                format!(
                    "CREATE TABLE {qt}.`extra_a` (
                        `id` INT NOT NULL PRIMARY KEY,
                        `b_id` INT NULL
                    )"
                ),
                format!(
                    "CREATE TABLE {qt}.`extra_b` (
                        `id` INT NOT NULL PRIMARY KEY,
                        `a_id` INT NULL
                    )"
                ),
                format!(
                    "ALTER TABLE {qt}.`extra_a` ADD CONSTRAINT `fk_ea_b` FOREIGN KEY (`b_id`) REFERENCES {qt}.`extra_b` (`id`)"
                ),
                format!(
                    "ALTER TABLE {qt}.`extra_b` ADD CONSTRAINT `fk_eb_a` FOREIGN KEY (`a_id`) REFERENCES {qt}.`extra_a` (`id`)"
                ),
            ],
        )
        .await;

        run_two_rounds(
            label,
            &d_run,
            DbKind::Mysql,
            Dialect::Mysql,
            caps,
            is_mariadb,
            &src_run,
            &tgt_run,
        )
        .await;

        // Verify target comment on keep_cmt was preserved.
        let tgt_after = read_snapshot(&*d_run, &tgt_run, Dialect::Mysql, is_mariadb).await;
        let items = tgt_after.tables.iter().find(|t| t.name == "items").unwrap();
        let kc = items.columns.iter().find(|c| c.name == "keep_cmt").unwrap();
        assert_eq!(
            kc.comment.as_deref(),
            Some("target comment kept"),
            "[{label}] keep_cmt comment should be preserved"
        );
    })
    .await;

    exec_ignore_err(&*d, &format!("DROP DATABASE IF EXISTS {qs}")).await;
    exec_ignore_err(&*d, &format!("DROP DATABASE IF EXISTS {qt}")).await;
    let dbs = query_rows(&*d, "SHOW DATABASES").await;
    let names: Vec<String> = dbs
        .into_iter()
        .filter_map(|r| r.into_iter().next().flatten())
        .collect();
    println!("[{label}] databases after cleanup: {names:?}");
    assert!(!names.contains(&src) && !names.contains(&tgt));

    if let Err(e) = res {
        std::panic::resume_unwind(e.into_panic());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mysql_8_schema_sync_live() {
    run_mysql_family(MysqlFlavor::Mysql).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mariadb_11_schema_sync_live() {
    run_mysql_family(MysqlFlavor::MariaDb).await;
}

// ---------- PostgreSQL ----------

async fn connect_pg() -> Option<Arc<DriverHandle>> {
    let Ok(password) = std::env::var("PG_TEST_PASSWORD") else {
        eprintln!("SKIPPED (PostgreSQL): PG_TEST_PASSWORD is not set");
        return None;
    };
    if password.is_empty() {
        eprintln!("SKIPPED (PostgreSQL): PG_TEST_PASSWORD is empty");
        return None;
    }
    let env_or =
        |name: &str, default: &str| std::env::var(name).unwrap_or_else(|_| default.to_string());
    let dbs: Vec<String> = match std::env::var("PG_TEST_DB") {
        Ok(d) => vec![d],
        Err(_) => vec!["blog".into(), "postgres".into()],
    };
    let modes: Vec<TlsMode> = match std::env::var("PG_TEST_TLS").as_deref() {
        Ok("require") => vec![TlsMode::Require],
        Ok("require-unverified") => vec![TlsMode::RequireUnverified],
        Ok("disabled") => vec![TlsMode::Disabled],
        _ => vec![TlsMode::RequireUnverified, TlsMode::Disabled],
    };
    let host = env_or("PG_TEST_HOST", "127.0.0.1");
    let port: u16 = env_or("PG_TEST_PORT", "5434")
        .parse()
        .expect("PG_TEST_PORT");
    let user = env_or("PG_TEST_USER", "blog");
    let mut last = String::new();
    for db in &dbs {
        for tls in &modes {
            let opts = ConnectOptions {
                allow_legacy_certs: false,
                program: None,
                windows_auth: false,
                server_spn: None,
                host: host.clone(),
                port,
                user: user.clone(),
                password: password.clone(),
                database: Some(db.clone()),
                tls: *tls,
            };
            match PgDriver::connect(&tokio::runtime::Handle::current(), opts).await {
                Ok(pg) => return Some(Arc::new(DriverHandle::from_driver(DbKind::Postgres, pg))),
                Err(e) => last = format!("db={db} tls={tls:?}: {}", e.message),
            }
        }
    }
    panic!("cannot connect to PostgreSQL test server: {last}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn postgres_17_schema_sync_live() {
    let Some(d) = connect_pg().await else {
        return;
    };
    let (src, tgt) = rand_pair("pg");
    let qs = d.quote_identifier(&src);
    let qt = d.quote_identifier(&tgt);
    println!("[PostgreSQL] schemas={src}, {tgt}");

    exec_all(
        &*d,
        &[format!("CREATE SCHEMA {qs}"), format!("CREATE SCHEMA {qt}")],
    )
    .await;

    let d_run = d.clone();
    let src_run = src.clone();
    let tgt_run = tgt.clone();
    let res = tokio::spawn(async move {
        let qs = d_run.quote_identifier(&src_run);
        let qt = d_run.quote_identifier(&tgt_run);
        exec_all(
            &*d_run,
            &[
                format!(
                    "CREATE TABLE {qs}.ref_t (id integer GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY, code varchar(20) NOT NULL)"
                ),
                format!(
                    "CREATE TABLE {qs}.missing_parent (
                        id serial PRIMARY KEY,
                        status varchar(20) NOT NULL DEFAULT 'pending',
                        qty integer NOT NULL DEFAULT 0,
                        CONSTRAINT ck_mp_qty CHECK (qty >= 0)
                    )"
                ),
                format!("COMMENT ON COLUMN {qs}.missing_parent.status IS 'row status'"),
                format!("CREATE INDEX idx_mp_status ON {qs}.missing_parent (status)"),
                format!(
                    "CREATE TABLE {qs}.missing_child (
                        id serial PRIMARY KEY,
                        parent_id integer NOT NULL REFERENCES {qs}.missing_parent (id),
                        note varchar(100)
                    )"
                ),
                format!(
                    "CREATE TABLE {qs}.items (
                        id integer PRIMARY KEY,
                        ref_id integer REFERENCES {qs}.ref_t (id),
                        title varchar(120) NOT NULL DEFAULT 'untitled',
                        code varchar(30) NOT NULL,
                        note varchar(100),
                        req_col varchar(20) NOT NULL,
                        keep_cmt varchar(40),
                        qty integer NOT NULL DEFAULT 1,
                        CONSTRAINT ck_items_qty CHECK (qty > 0)
                    )"
                ),
                format!("COMMENT ON COLUMN {qs}.items.title IS 'item title'"),
                format!("COMMENT ON COLUMN {qs}.items.note IS 'added note'"),
                format!("CREATE INDEX idx_items_note ON {qs}.items (note)"),
                format!("CREATE UNIQUE INDEX uq_items_code ON {qs}.items (code)"),
                format!(
                    "CREATE TABLE {qt}.ref_t (id integer GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY, code varchar(20) NOT NULL)"
                ),
                format!(
                    "CREATE TABLE {qt}.items (
                        id integer PRIMARY KEY,
                        ref_id integer,
                        title varchar(40) DEFAULT 'old',
                        code varchar(80) NOT NULL,
                        keep_cmt varchar(40),
                        old_col varchar(50),
                        qty integer NOT NULL DEFAULT 0,
                        CONSTRAINT ck_items_old CHECK (qty >= 0)
                    )"
                ),
                format!("COMMENT ON COLUMN {qt}.items.keep_cmt IS 'target comment kept'"),
                format!("CREATE INDEX idx_items_old ON {qt}.items (old_col)"),
                format!("CREATE TABLE {qt}.extra_a (id integer PRIMARY KEY, b_id integer)"),
                format!("CREATE TABLE {qt}.extra_b (id integer PRIMARY KEY, a_id integer)"),
                format!("ALTER TABLE {qt}.extra_a ADD CONSTRAINT fk_ea_b FOREIGN KEY (b_id) REFERENCES {qt}.extra_b (id)"),
                format!("ALTER TABLE {qt}.extra_b ADD CONSTRAINT fk_eb_a FOREIGN KEY (a_id) REFERENCES {qt}.extra_a (id)"),
            ],
        )
        .await;

        run_two_rounds(
            "PostgreSQL",
            &d_run,
            DbKind::Postgres,
            Dialect::Postgres,
            MysqlCaps::default(),
            false,
            &src_run,
            &tgt_run,
        )
        .await;

        let tgt_after = read_snapshot(&*d_run, &tgt_run, Dialect::Postgres, false).await;
        let items = tgt_after.tables.iter().find(|t| t.name == "items").unwrap();
        let kc = items.columns.iter().find(|c| c.name == "keep_cmt").unwrap();
        assert_eq!(kc.comment.as_deref(), Some("target comment kept"));
    })
    .await;

    exec_ignore_err(&*d, &format!("DROP SCHEMA IF EXISTS {qs} CASCADE")).await;
    exec_ignore_err(&*d, &format!("DROP SCHEMA IF EXISTS {qt} CASCADE")).await;
    let schemas = query_rows(
        &*d,
        "SELECT schema_name FROM information_schema.schemata ORDER BY schema_name",
    )
    .await;
    let names: Vec<String> = schemas
        .into_iter()
        .filter_map(|r| r.into_iter().next().flatten())
        .collect();
    println!("[PostgreSQL] schemas after cleanup: {names:?}");
    assert!(!names.contains(&src) && !names.contains(&tgt));

    if let Err(e) = res {
        std::panic::resume_unwind(e.into_panic());
    }
}

// ---------- SQL Server ----------

async fn connect_mssql(database: &str) -> Option<Arc<DriverHandle>> {
    let host = std::env::var("MSSQL_TEST_HOST").ok()?;
    let user = std::env::var("MSSQL_TEST_USER").ok()?;
    let password = std::env::var("MSSQL_TEST_PASSWORD").ok()?;
    let port = std::env::var("MSSQL_TEST_PORT").ok();
    let (mut c, _) = parse_dsn("mysql://u:p@h:1/d").expect("a DSN");
    c.kind = DbKind::SqlServer;
    c.host = host;
    c.port = port.and_then(|p| p.parse().ok()).unwrap_or(1433);
    c.user = user;
    c.database = Some(database.into());
    c.tls = Tls::Unverified;
    let rt = tokio::runtime::Handle::current();
    let d = DriverHandle::connect(&rt, &c, password, Default::default())
        .await
        .expect("connect to SQL Server");
    Some(Arc::new(d))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sql_server_2022_schema_sync_live() {
    let Some(master) = connect_mssql("master").await else {
        eprintln!("SKIPPED (SQL Server): MSSQL_TEST_* is not set");
        return;
    };
    let (db_name, _) = rand_pair("ms");
    let db_name = db_name.trim_end_matches("_s").to_string();
    let qdb = master.quote_identifier(&db_name);
    let src = format!("{db_name}_s");
    let tgt = format!("{db_name}_t");
    println!("[SQL Server] db={db_name}, schemas={src}, {tgt}");

    exec_all(&*master, &[format!("CREATE DATABASE {qdb}")]).await;

    let d_res = connect_mssql(&db_name).await;
    let run_res = match d_res {
        None => Ok(()),
        Some(d) => {
            let src_run = src.clone();
            let tgt_run = tgt.clone();
            tokio::spawn(async move {
                let qs = d.quote_identifier(&src_run);
                let qt = d.quote_identifier(&tgt_run);
                exec_all(
                    &*d,
                    &[
                        format!("CREATE SCHEMA {qs}"),
                        format!("CREATE SCHEMA {qt}"),
                        format!(
                            "CREATE TABLE {qs}.[ref_t] (
                                [id] int IDENTITY(1,1) PRIMARY KEY,
                                [code] varchar(20) NOT NULL
                            )"
                        ),
                        format!(
                            "CREATE TABLE {qs}.[missing_parent] (
                                [id] int IDENTITY(1,1) PRIMARY KEY,
                                [status] varchar(20) NOT NULL DEFAULT 'pending',
                                [qty] int NOT NULL DEFAULT 0,
                                CONSTRAINT [ck_mp_qty] CHECK ([qty] >= 0)
                            )"
                        ),
                        format!(
                            "CREATE NONCLUSTERED INDEX [idx_mp_status] ON {qs}.[missing_parent] ([status])"
                        ),
                        format!(
                            "EXEC sp_addextendedproperty N'MS_Description', N'row status', N'SCHEMA', N'{src_run}', N'TABLE', N'missing_parent', N'COLUMN', N'status'"
                        ),
                        format!(
                            "CREATE TABLE {qs}.[missing_child] (
                                [id] int IDENTITY(1,1) PRIMARY KEY,
                                [parent_id] int NOT NULL CONSTRAINT [fk_mc_parent] REFERENCES {qs}.[missing_parent] ([id]),
                                [note] varchar(100) NULL
                            )"
                        ),
                        format!(
                            "CREATE TABLE {qs}.[items] (
                                [id] int PRIMARY KEY,
                                [ref_id] int NULL CONSTRAINT [fk_items_ref] REFERENCES {qs}.[ref_t] ([id]),
                                [title] varchar(120) NOT NULL DEFAULT 'untitled',
                                [code] varchar(30) NOT NULL,
                                [note] varchar(100) NULL,
                                [req_col] varchar(20) NOT NULL,
                                [keep_cmt] varchar(40) NULL,
                                [qty] int NOT NULL DEFAULT 1,
                                CONSTRAINT [ck_items_qty] CHECK ([qty] > 0)
                            )"
                        ),
                        format!(
                            "CREATE NONCLUSTERED INDEX [idx_items_note] ON {qs}.[items] ([note])"
                        ),
                        format!(
                            "CREATE UNIQUE NONCLUSTERED INDEX [uq_items_code] ON {qs}.[items] ([code])"
                        ),
                        format!(
                            "CREATE TABLE {qt}.[ref_t] (
                                [id] int IDENTITY(1,1) PRIMARY KEY,
                                [code] varchar(20) NOT NULL
                            )"
                        ),
                        format!(
                            "CREATE TABLE {qt}.[items] (
                                [id] int PRIMARY KEY,
                                [ref_id] int NULL,
                                [title] varchar(40) NULL DEFAULT 'old',
                                [code] varchar(80) NOT NULL,
                                [keep_cmt] varchar(40) NULL,
                                [old_col] varchar(50) NULL,
                                [qty] int NOT NULL DEFAULT 0,
                                CONSTRAINT [ck_items_old] CHECK ([qty] >= 0)
                            )"
                        ),
                        format!(
                            "EXEC sp_addextendedproperty N'MS_Description', N'target comment kept', N'SCHEMA', N'{tgt_run}', N'TABLE', N'items', N'COLUMN', N'keep_cmt'"
                        ),
                        format!(
                            "CREATE NONCLUSTERED INDEX [idx_items_old] ON {qt}.[items] ([old_col])"
                        ),
                        format!("CREATE TABLE {qt}.[extra_a] ([id] int PRIMARY KEY, [b_id] int NULL)"),
                        format!("CREATE TABLE {qt}.[extra_b] ([id] int PRIMARY KEY, [a_id] int NULL)"),
                        format!("ALTER TABLE {qt}.[extra_a] ADD CONSTRAINT [fk_ea_b] FOREIGN KEY ([b_id]) REFERENCES {qt}.[extra_b] ([id])"),
                        format!("ALTER TABLE {qt}.[extra_b] ADD CONSTRAINT [fk_eb_a] FOREIGN KEY ([a_id]) REFERENCES {qt}.[extra_a] ([id])"),
                    ],
                )
                .await;

                run_two_rounds(
                    "SQL Server",
                    &d,
                    DbKind::SqlServer,
                    Dialect::SqlServer,
                    MysqlCaps::default(),
                    false,
                    &src_run,
                    &tgt_run,
                )
                .await;

                let tgt_after = read_snapshot(&*d, &tgt_run, Dialect::SqlServer, false).await;
                let items = tgt_after.tables.iter().find(|t| t.name == "items").unwrap();
                let kc = items.columns.iter().find(|c| c.name == "keep_cmt").unwrap();
                assert_eq!(kc.comment.as_deref(), Some("target comment kept"));
            })
            .await
        }
    };

    exec_ignore_err(
        &*master,
        &format!("ALTER DATABASE {qdb} SET SINGLE_USER WITH ROLLBACK IMMEDIATE"),
    )
    .await;
    exec_ignore_err(&*master, &format!("DROP DATABASE IF EXISTS {qdb}")).await;
    let dbs = query_rows(&*master, "SELECT name FROM sys.databases ORDER BY name").await;
    let names: Vec<String> = dbs
        .into_iter()
        .filter_map(|r| r.into_iter().next().flatten())
        .collect();
    println!("[SQL Server] databases after cleanup: {names:?}");
    assert!(!names.contains(&db_name));

    if let Err(e) = run_res {
        std::panic::resume_unwind(e.into_panic());
    }
}

// ---------- Oracle ----------

async fn connect_oracle() -> Option<Arc<DriverHandle>> {
    let host = std::env::var("ORACLE_TEST_HOST").ok()?;
    let port: u16 = std::env::var("ORACLE_TEST_PORT").ok()?.parse().ok()?;
    let service = std::env::var("ORACLE_TEST_SERVICE").unwrap_or_else(|_| "FREEPDB1".into());
    let user = std::env::var("ORACLE_TEST_USER").ok()?;
    let password = std::env::var("ORACLE_TEST_PASSWORD").ok()?;
    let (mut c, _) = parse_dsn("mysql://u:p@h:1/d").expect("a DSN");
    c.kind = DbKind::Oracle;
    c.host = host;
    c.port = port;
    c.user = user;
    c.database = Some(service);
    c.tls = Tls::Disabled;
    let rt = tokio::runtime::Handle::current();
    let d = DriverHandle::connect(&rt, &c, password, Default::default())
        .await
        .expect("connect to Oracle");
    Some(Arc::new(d))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn oracle_23_schema_sync_live() {
    let Some(d) = connect_oracle().await else {
        eprintln!("SKIPPED (Oracle): ORACLE_TEST_* is not set");
        return;
    };
    if std::env::var("ORACLE_TEST_WRITE").as_deref() != Ok("1") {
        eprintln!("SKIPPED (Oracle): ORACLE_TEST_WRITE != 1");
        return;
    }
    let (src_low, tgt_low) = rand_pair("or");
    let src = src_low.to_uppercase();
    let tgt = tgt_low.to_uppercase();
    let qs = d.quote_identifier(&src);
    let qt = d.quote_identifier(&tgt);
    println!("[Oracle] users/schemas={src}, {tgt}");

    // Try creating two temporary NO AUTHENTICATION users (schemas).
    let mut h = d.query(
        format!("CREATE USER {qs} NO AUTHENTICATION QUOTA UNLIMITED ON USERS"),
        QueryOptions::default(),
    );
    let mut create_err = None;
    while let Some(ev) = h.next().await {
        if let QueryEvent::Finished(Outcome::Failed(e)) = ev {
            create_err = Some(e.to_string());
        }
    }
    if let Some(err) = create_err {
        eprintln!("SKIPPED (Oracle): account cannot CREATE USER ({err})");
        return;
    }
    exec_all(
        &*d,
        &[format!(
            "CREATE USER {qt} NO AUTHENTICATION QUOTA UNLIMITED ON USERS"
        )],
    )
    .await;

    let d_run = d.clone();
    let src_run = src.clone();
    let tgt_run = tgt.clone();
    let res = tokio::spawn(async move {
        let qs = d_run.quote_identifier(&src_run);
        let qt = d_run.quote_identifier(&tgt_run);
        exec_all(
            &*d_run,
            &[
                format!("CREATE TABLE {qs}.\"ref_t\" (\"id\" NUMBER(10) PRIMARY KEY, \"code\" VARCHAR2(20) NOT NULL)"),
                format!(
                    "CREATE TABLE {qs}.\"missing_parent\" (
                        \"id\" NUMBER(10) PRIMARY KEY,
                        \"status\" VARCHAR2(20) DEFAULT 'pending' NOT NULL,
                        \"qty\" NUMBER(10) DEFAULT 0 NOT NULL,
                        CONSTRAINT \"ck_mp_qty\" CHECK (\"qty\" >= 0)
                    )"
                ),
                format!("COMMENT ON COLUMN {qs}.\"missing_parent\".\"status\" IS 'row status'"),
                format!("CREATE INDEX {qs}.\"idx_mp_status\" ON {qs}.\"missing_parent\" (\"status\")"),
                format!(
                    "CREATE TABLE {qs}.\"missing_child\" (
                        \"id\" NUMBER(10) PRIMARY KEY,
                        \"parent_id\" NUMBER(10) NOT NULL,
                        \"note\" VARCHAR2(100),
                        CONSTRAINT \"fk_mc_parent\" FOREIGN KEY (\"parent_id\") REFERENCES {qs}.\"missing_parent\" (\"id\")
                    )"
                ),
                format!(
                    "CREATE TABLE {qs}.\"items\" (
                        \"id\" NUMBER(10) PRIMARY KEY,
                        \"ref_id\" NUMBER(10),
                        \"title\" VARCHAR2(120) DEFAULT 'untitled' NOT NULL,
                        \"code\" VARCHAR2(30) NOT NULL,
                        \"note\" VARCHAR2(100),
                        \"req_col\" VARCHAR2(20) NOT NULL,
                        \"keep_cmt\" VARCHAR2(40),
                        \"qty\" NUMBER(10) DEFAULT 1 NOT NULL,
                        CONSTRAINT \"fk_items_ref\" FOREIGN KEY (\"ref_id\") REFERENCES {qs}.\"ref_t\" (\"id\"),
                        CONSTRAINT \"ck_items_qty\" CHECK (\"qty\" > 0)
                    )"
                ),
                format!("CREATE INDEX {qs}.\"idx_items_note\" ON {qs}.\"items\" (\"note\")"),
                format!("CREATE UNIQUE INDEX {qs}.\"uq_items_code\" ON {qs}.\"items\" (\"code\")"),
                format!("CREATE TABLE {qt}.\"ref_t\" (\"id\" NUMBER(10) PRIMARY KEY, \"code\" VARCHAR2(20) NOT NULL)"),
                format!(
                    "CREATE TABLE {qt}.\"items\" (
                        \"id\" NUMBER(10) PRIMARY KEY,
                        \"ref_id\" NUMBER(10),
                        \"title\" VARCHAR2(40) DEFAULT 'old',
                        \"code\" VARCHAR2(80) NOT NULL,
                        \"keep_cmt\" VARCHAR2(40),
                        \"old_col\" VARCHAR2(50),
                        \"qty\" NUMBER(10) DEFAULT 0 NOT NULL,
                        CONSTRAINT \"ck_items_old\" CHECK (\"qty\" >= 0)
                    )"
                ),
                format!("COMMENT ON COLUMN {qt}.\"items\".\"keep_cmt\" IS 'target comment kept'"),
                format!("CREATE INDEX {qt}.\"idx_items_old\" ON {qt}.\"items\" (\"old_col\")"),
                format!("CREATE TABLE {qt}.\"extra_a\" (\"id\" NUMBER(10) PRIMARY KEY, \"b_id\" NUMBER(10))"),
                format!("CREATE TABLE {qt}.\"extra_b\" (\"id\" NUMBER(10) PRIMARY KEY, \"a_id\" NUMBER(10))"),
                format!("ALTER TABLE {qt}.\"extra_a\" ADD CONSTRAINT \"fk_ea_b\" FOREIGN KEY (\"b_id\") REFERENCES {qt}.\"extra_b\" (\"id\")"),
                format!("ALTER TABLE {qt}.\"extra_b\" ADD CONSTRAINT \"fk_eb_a\" FOREIGN KEY (\"a_id\") REFERENCES {qt}.\"extra_a\" (\"id\")"),
            ],
        )
        .await;

        run_two_rounds(
            "Oracle",
            &d_run,
            DbKind::Oracle,
            Dialect::Oracle,
            MysqlCaps::default(),
            false,
            &src_run,
            &tgt_run,
        )
        .await;
    })
    .await;

    exec_ignore_err(&*d, &format!("DROP USER {qs} CASCADE")).await;
    exec_ignore_err(&*d, &format!("DROP USER {qt} CASCADE")).await;
    let users = query_rows(
        &*d,
        "SELECT username FROM all_users WHERE username LIKE 'LOCUS_CMP_%' ORDER BY username",
    )
    .await;
    let names: Vec<String> = users
        .into_iter()
        .filter_map(|r| r.into_iter().next().flatten())
        .collect();
    println!("[Oracle] LOCUS_CMP_% users after cleanup: {names:?}");
    assert!(names.is_empty(), "leftover Oracle users: {names:?}");

    if let Err(e) = res {
        std::panic::resume_unwind(e.into_panic());
    }
}
