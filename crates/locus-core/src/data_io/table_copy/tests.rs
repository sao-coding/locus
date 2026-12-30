use super::*;
use crate::connection::driver::DriverHandle;
use crate::connection::store::DbKind;
use db_core::structure::{StructColumn, StructForeignKey, StructIndex, TableStructure};
use db_core::{
    BatchBuilder, Cell, ColumnMeta, DEFAULT_WINDOW, DbError, Driver, Outcome, Param, QueryControl,
    QueryEvent, QueryHandle, QueryOptions, channel,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

fn col(name: &str, type_name: &str, nullable: bool, pk: bool) -> StructColumn {
    StructColumn {
        name: name.into(),
        type_name: type_name.into(),
        nullable,
        default: None,
        primary_key: pk,
        auto_increment: false,
        comment: None,
        extra: None,
    }
}

fn temp_sqlite(tag: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("locus-table-copy-{tag}-{}-{n}", std::process::id(),));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("test.db");
    db_sqlite::create_database(&path).unwrap();
    path
}

fn remove_temp_sqlite(path: &Path) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::remove_dir_all(dir);
    }
}

async fn read_all(d: &dyn Driver, sql: &str) -> Vec<Vec<Option<Vec<u8>>>> {
    let mut h = d.query(sql.to_string(), QueryOptions::default());
    let mut rows = Vec::new();
    while let Some(ev) = h.next().await {
        match ev {
            QueryEvent::Batch(b) => {
                for r in 0..b.rows() {
                    let row = (0..b.columns())
                        .map(|c| match b.cell(r, c) {
                            Cell::Null => None,
                            Cell::Text(s) => Some(s.as_bytes().to_vec()),
                            Cell::Bytes(x) => Some(x.to_vec()),
                        })
                        .collect();
                    rows.push(row);
                }
            }
            QueryEvent::Finished(Outcome::Done { .. }) => return rows,
            QueryEvent::Finished(Outcome::Failed(e)) => panic!("query failed: {sql}: {e:?}"),
            QueryEvent::Finished(Outcome::Cancelled) => panic!("query cancelled: {sql}"),
            _ => {}
        }
    }
    panic!("query stream ended without Finished: {sql}");
}

async fn exec_sql(d: &dyn Driver, sql: &str) {
    let mut h = d.query(sql.to_string(), QueryOptions::default());
    while let Some(ev) = h.next().await {
        match ev {
            QueryEvent::Finished(Outcome::Done { .. }) => return,
            QueryEvent::Finished(Outcome::Failed(e)) => panic!("exec failed: {sql}: {e:?}"),
            QueryEvent::Finished(Outcome::Cancelled) => panic!("exec cancelled: {sql}"),
            _ => {}
        }
    }
    panic!("exec stream ended without Finished: {sql}");
}

async fn exec_params(d: &dyn Driver, sql: &str, params: Vec<Param>) {
    let mut h = d.execute(sql.to_string(), params, QueryOptions::default());
    while let Some(ev) = h.next().await {
        match ev {
            QueryEvent::Finished(Outcome::Done { .. }) => return,
            QueryEvent::Finished(Outcome::Failed(e)) => panic!("exec failed: {sql}: {e:?}"),
            QueryEvent::Finished(Outcome::Cancelled) => panic!("exec cancelled: {sql}"),
            _ => {}
        }
    }
    panic!("exec stream ended without Finished: {sql}");
}

fn cell_text(v: &Option<Vec<u8>>) -> Option<String> {
    v.as_ref().map(|b| String::from_utf8(b.clone()).unwrap())
}

// ---- pure type mapping tests ----

#[test]
fn type_mapping_integers_including_unsigned() {
    use DbKind::*;
    assert_eq!(
        map_type(Mysql, Postgres, "tinyint unsigned").target_sql,
        "smallint"
    );
    assert_eq!(
        map_type(Mysql, Postgres, "smallint unsigned").target_sql,
        "integer"
    );
    assert_eq!(
        map_type(Mysql, Postgres, "int(10) unsigned").target_sql,
        "bigint"
    );
    assert_eq!(
        map_type(Mysql, Postgres, "bigint unsigned").target_sql,
        "numeric(20,0)"
    );
    assert_eq!(
        map_type(Mysql, Oracle, "bigint unsigned").target_sql,
        "NUMBER(20)"
    );
    assert_eq!(
        map_type(Mysql, SqlServer, "bigint unsigned").target_sql,
        "DECIMAL(20,0)"
    );

    let u64_sqlite = map_type(Mysql, Sqlite, "bigint unsigned");
    assert_eq!(u64_sqlite.target_sql, "TEXT");
    assert!(
        u64_sqlite
            .warnings
            .iter()
            .any(|(k, _)| *k == WarningKind::LossyType)
    );

    // SQL Server TINYINT is unsigned 0..255.
    assert_eq!(
        map_type(SqlServer, Mysql, "tinyint").target_sql,
        "TINYINT UNSIGNED"
    );
    assert_eq!(
        map_type(SqlServer, Postgres, "tinyint").target_sql,
        "smallint"
    );
}

#[test]
fn type_mapping_decimals_floats_bools_json_uuid_binary() {
    use DbKind::*;
    assert_eq!(
        map_type(Mysql, Postgres, "decimal(18,4)").target_sql,
        "numeric(18,4)"
    );
    assert_eq!(
        map_type(Postgres, Oracle, "numeric(20,5)").target_sql,
        "NUMBER(20,5)"
    );
    assert_eq!(
        map_type(Postgres, SqlServer, "numeric(12,3)").target_sql,
        "DECIMAL(12,3)"
    );

    // Decimal precision clamping emits lossy warnings.
    let clamp_ora = map_type(Postgres, Oracle, "numeric(50,10)");
    assert_eq!(clamp_ora.target_sql, "NUMBER(38,10)");
    assert!(
        clamp_ora
            .warnings
            .iter()
            .any(|(k, _)| *k == WarningKind::LossyType)
    );

    let clamp_ms = map_type(Mysql, SqlServer, "decimal(65,10)");
    assert_eq!(clamp_ms.target_sql, "DECIMAL(38,10)");
    assert!(
        clamp_ms
            .warnings
            .iter()
            .any(|(k, _)| *k == WarningKind::LossyType)
    );

    let dec_sqlite = map_type(Postgres, Sqlite, "numeric(30,12)");
    assert_eq!(dec_sqlite.target_sql, "TEXT");
    assert!(
        dec_sqlite
            .warnings
            .iter()
            .any(|(k, _)| *k == WarningKind::LossyType)
    );

    // Unconstrained Oracle NUMBER.
    assert_eq!(map_type(Oracle, Postgres, "NUMBER").target_sql, "numeric");
    let ora_num_my = map_type(Oracle, Mysql, "NUMBER");
    assert_eq!(ora_num_my.target_sql, "DECIMAL(65,30)");
    assert!(
        ora_num_my
            .warnings
            .iter()
            .any(|(k, _)| *k == WarningKind::LossyType)
    );

    // Floats.
    assert_eq!(map_type(Postgres, Mysql, "real").target_sql, "FLOAT");
    assert_eq!(
        map_type(Postgres, Oracle, "double precision").target_sql,
        "BINARY_DOUBLE"
    );
    assert_eq!(
        map_type(Oracle, SqlServer, "BINARY_FLOAT").target_sql,
        "REAL"
    );
    assert_eq!(
        map_type(Oracle, Postgres, "BINARY_DOUBLE").target_sql,
        "double precision"
    );

    // Booleans.
    assert_eq!(
        map_type(Mysql, Postgres, "tinyint(1)").target_sql,
        "boolean"
    );
    assert_eq!(
        map_type(Postgres, Mysql, "boolean").target_sql,
        "TINYINT(1)"
    );
    assert_eq!(map_type(Postgres, SqlServer, "boolean").target_sql, "BIT");
    assert_eq!(map_type(SqlServer, Oracle, "bit").target_sql, "NUMBER(1)");
    assert_eq!(map_type(SqlServer, Sqlite, "bit").target_sql, "INTEGER");

    // Text with length.
    assert_eq!(
        map_type(Mysql, Postgres, "varchar(120)").target_sql,
        "varchar(120)"
    );
    assert_eq!(
        map_type(Mysql, SqlServer, "varchar(120)").target_sql,
        "NVARCHAR(120)"
    );
    assert_eq!(
        map_type(Postgres, Oracle, "character varying(80)").target_sql,
        "VARCHAR2(80 CHAR)"
    );
    assert_eq!(
        map_type(SqlServer, Postgres, "nvarchar(max)").target_sql,
        "text"
    );
    assert_eq!(
        map_type(Oracle, Mysql, "VARCHAR2(50 CHAR)").target_sql,
        "VARCHAR(50)"
    );

    // Oracle empty string warning.
    let to_ora = map_type(Postgres, Oracle, "text");
    assert_eq!(to_ora.target_sql, "CLOB");
    assert!(
        to_ora
            .warnings
            .iter()
            .any(|(k, _)| *k == WarningKind::OracleEmptyStringAsNull)
    );

    // Binary.
    assert_eq!(map_type(Mysql, Postgres, "longblob").target_sql, "bytea");
    assert_eq!(map_type(Oracle, Postgres, "RAW(16)").target_sql, "bytea");
    assert_eq!(
        map_type(Postgres, SqlServer, "bytea").target_sql,
        "VARBINARY(MAX)"
    );
    assert_eq!(
        map_type(SqlServer, Oracle, "varbinary(200)").target_sql,
        "RAW(200)"
    );
    assert_eq!(map_type(Postgres, Sqlite, "bytea").target_sql, "BLOB");

    // JSON.
    assert_eq!(map_type(Mysql, Postgres, "json").target_sql, "json");
    assert_eq!(map_type(Postgres, Mysql, "jsonb").target_sql, "JSON");
    let json_ms = map_type(Postgres, SqlServer, "jsonb");
    assert_eq!(json_ms.target_sql, "NVARCHAR(MAX)");
    assert!(
        json_ms
            .warnings
            .iter()
            .any(|(k, _)| *k == WarningKind::LossyType)
    );

    // UUID.
    assert_eq!(
        map_type(Postgres, SqlServer, "uuid").target_sql,
        "UNIQUEIDENTIFIER"
    );
    assert_eq!(
        map_type(SqlServer, Postgres, "uniqueidentifier").target_sql,
        "uuid"
    );
    let uuid_my = map_type(Postgres, Mysql, "uuid");
    assert_eq!(uuid_my.target_sql, "CHAR(36)");
    assert!(
        uuid_my
            .warnings
            .iter()
            .any(|(k, _)| *k == WarningKind::LossyType)
    );
}

#[test]
fn type_mapping_dates_times_and_timezones() {
    use DbKind::*;
    // Oracle DATE carries time!
    assert_eq!(
        map_type(Oracle, Postgres, "DATE").neutral,
        NeutralType::DateTime {
            precision: Some(0),
            with_tz: false
        }
    );
    assert_eq!(
        map_type(Oracle, Postgres, "DATE").target_sql,
        "timestamp(0)"
    );

    // With time zone preserved where supported.
    assert_eq!(
        map_type(Postgres, Oracle, "timestamp(6) with time zone").target_sql,
        "TIMESTAMP(6) WITH TIME ZONE"
    );
    assert_eq!(
        map_type(Postgres, SqlServer, "timestamptz").target_sql,
        "DATETIMEOFFSET"
    );
    assert_eq!(
        map_type(Oracle, Postgres, "TIMESTAMP(6) WITH TIME ZONE").target_sql,
        "timestamptz(6)"
    );
    assert_eq!(
        map_type(SqlServer, Postgres, "datetimeoffset(7)").target_sql,
        "timestamptz(6)"
    );

    // MySQL DATETIME cannot store offset -> warns.
    let tz_my = map_type(Postgres, Mysql, "timestamptz");
    assert_eq!(tz_my.target_sql, "DATETIME");
    assert!(
        tz_my
            .warnings
            .iter()
            .any(|(k, _)| *k == WarningKind::LossyType)
    );

    // Oracle has no standalone TIME -> warns.
    let t_ora = map_type(Postgres, Oracle, "time");
    assert_eq!(t_ora.target_sql, "VARCHAR2(32)");
    assert!(
        t_ora
            .warnings
            .iter()
            .any(|(k, _)| *k == WarningKind::LossyType)
    );

    // Oracle DATE target warns about time component.
    let d_ora = map_type(Postgres, Oracle, "date");
    assert_eq!(d_ora.target_sql, "DATE");
    assert!(
        d_ora
            .warnings
            .iter()
            .any(|(k, _)| *k == WarningKind::LossyType)
    );
}

#[test]
fn unknown_types_always_fallback_to_text_with_warning() {
    for (src, dst, raw) in [
        (DbKind::Mysql, DbKind::Postgres, "geometry"),
        (DbKind::Postgres, DbKind::Mysql, "inet"),
        (DbKind::Postgres, DbKind::SqlServer, "integer[]"),
        (DbKind::Oracle, DbKind::Postgres, "XMLTYPE"),
        (DbKind::SqlServer, DbKind::Postgres, "hierarchyid"),
        (DbKind::Sqlite, DbKind::Postgres, ""),
    ] {
        let m = map_type(src, dst, raw);
        assert!(
            matches!(m.neutral, NeutralType::Unknown { .. }),
            "{src:?} -> {dst:?} {raw:?}: {:?}",
            m.neutral
        );
        assert!(
            m.warnings
                .iter()
                .any(|(k, _)| *k == WarningKind::UnknownTypeFallback),
            "missing UnknownTypeFallback warning for {src:?} {raw:?}"
        );
        assert!(
            matches!(
                m.target_sql.as_str(),
                "text" | "TEXT" | "LONGTEXT" | "CLOB" | "NVARCHAR(MAX)"
            ),
            "unexpected fallback SQL {}",
            m.target_sql
        );
    }
}

#[test]
fn plan_preserves_pk_order_not_null_and_reports_not_copied() {
    let structure = TableStructure {
        columns: vec![
            StructColumn {
                default: Some("nextval('seq')".into()),
                auto_increment: true,
                ..col("id", "bigint", false, true)
            },
            col("tenant", "varchar(40)", false, true),
            col("weird", "inet", true, false),
            col("note", "text", true, false),
        ],
        indexes: vec![
            StructIndex {
                name: "pk".into(),
                columns: vec!["tenant".into(), "id".into()],
                unique: true,
                primary: true,
                kind: "btree".into(),
            },
            StructIndex {
                name: "idx_note".into(),
                columns: vec!["note".into()],
                unique: false,
                primary: false,
                kind: "btree".into(),
            },
        ],
        foreign_keys: vec![StructForeignKey {
            name: "fk_t".into(),
            schema: "public".into(),
            table: "items".into(),
            columns: vec!["tenant".into()],
            ref_schema: "public".into(),
            ref_table: "tenants".into(),
            ref_columns: vec!["id".into()],
            on_delete: "NO ACTION".into(),
            on_update: "NO ACTION".into(),
        }],
        referenced_by: vec![],
        checks: vec![],
        triggers: vec![],
    };

    let spec = TableCopySpec {
        source_engine: DbKind::Postgres,
        source: TableRef::new(Some("public".into()), "items"),
        target_engine: DbKind::Mysql,
        target: TableRef::new(Some("app".into()), "items_copy"),
        mode: CopyMode::CreateNew,
        columns: None,
        where_clause: Some("WHERE id > 10".into()),
    };

    let plan = plan_table_copy(&spec, &structure).unwrap();
    let ddl = plan.create_table_sql.as_ref().unwrap();
    assert!(ddl.contains("CREATE TABLE `app`.`items_copy`"));
    assert!(ddl.contains("`id` BIGINT NOT NULL"));
    assert!(ddl.contains("`tenant` VARCHAR(40) NOT NULL"));
    assert!(ddl.contains("PRIMARY KEY (`tenant`, `id`)"));
    assert!(!ddl.to_ascii_uppercase().contains("DROP "));
    assert!(!ddl.to_ascii_uppercase().contains("TRUNCATE "));
    assert_eq!(
        plan.select_sql,
        "SELECT \"id\", \"tenant\", \"weird\", \"note\" FROM \"public\".\"items\" WHERE id > 10"
    );
    assert!(plan.warnings.iter().any(
        |w| w.kind == WarningKind::UnknownTypeFallback && w.column.as_deref() == Some("weird")
    ));
    assert_eq!(plan.not_copied.len(), 4);
    assert!(plan.not_copied.iter().any(|s| s.contains("defaults (1)")));
    assert!(plan.not_copied.iter().any(|s| s.contains("indexes (1)")));
    assert!(
        plan.not_copied
            .iter()
            .any(|s| s.contains("foreign keys (1)"))
    );
    assert!(plan.not_copied.iter().any(|s| s.contains("identity")));
}

#[test]
fn plan_omits_pk_on_partial_subset_and_lob_pk() {
    let structure = TableStructure {
        columns: vec![
            col("a", "integer", false, true),
            col("b", "integer", false, true),
            col("body", "text", false, false),
        ],
        ..Default::default()
    };
    let spec = TableCopySpec {
        source_engine: DbKind::Postgres,
        source: TableRef::new(None, "t"),
        target_engine: DbKind::Mysql,
        target: TableRef::new(None, "t2"),
        mode: CopyMode::CreateNew,
        columns: Some(vec!["a".into(), "body".into()]),
        where_clause: None,
    };
    let plan = plan_table_copy(&spec, &structure).unwrap();
    assert!(plan.primary_key.is_empty());
    assert!(
        plan.warnings
            .iter()
            .any(|w| w.kind == WarningKind::PrimaryKeyIssue)
    );
    assert!(!plan.create_table_sql.unwrap().contains("PRIMARY KEY"));

    // Unbounded text PK on Oracle gets omitted with a PrimaryKeyIssue warning.
    let lob_struct = TableStructure {
        columns: vec![col("k", "text", false, true)],
        ..Default::default()
    };
    let lob_spec = TableCopySpec {
        source_engine: DbKind::Postgres,
        source: TableRef::new(None, "t"),
        target_engine: DbKind::Oracle,
        target: TableRef::new(Some("HR".into()), "T"),
        mode: CopyMode::CreateNew,
        columns: None,
        where_clause: None,
    };
    let lob_plan = plan_table_copy(&lob_spec, &lob_struct).unwrap();
    assert!(lob_plan.primary_key.is_empty());
    assert!(
        lob_plan
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::PrimaryKeyIssue)
    );
    assert!(
        lob_plan
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::OracleEmptyStringAsNull)
    );
}

#[test]
fn sqlgen_oracle_insert_and_cell_conversions() {
    let cols = vec![
        ("id".into(), NeutralType::BigInt { unsigned: false }),
        ("d".into(), NeutralType::Date),
        (
            "ts".into(),
            NeutralType::DateTime {
                precision: Some(6),
                with_tz: false,
            },
        ),
        (
            "tstz".into(),
            NeutralType::DateTime {
                precision: Some(6),
                with_tz: true,
            },
        ),
    ];
    let sql = sqlgen::insert_sql(DbKind::Oracle, "\"HR\".\"T\"", &cols, 1);
    assert_eq!(
        sql,
        "INSERT ALL INTO \"HR\".\"T\" (\"id\", \"d\", \"ts\", \"tstz\") VALUES (?, TO_DATE(?, 'YYYY-MM-DD'), TO_TIMESTAMP(?, 'YYYY-MM-DD HH24:MI:SS.FF9'), TO_TIMESTAMP_TZ(?, 'YYYY-MM-DD HH24:MI:SS.FF9 TZH:TZM')) SELECT 1 FROM DUAL"
    );

    // Binary valid UTF-8 still emits Param::Bytes!
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Postgres,
            &NeutralType::Binary {
                max_len: None,
                fixed: false
            },
            Cell::Text("hello")
        ),
        Param::Bytes(b"hello".to_vec())
    );
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Postgres,
            &NeutralType::Binary {
                max_len: None,
                fixed: false
            },
            Cell::Bytes(&[0x00, 0xff])
        ),
        Param::Bytes(vec![0x00, 0xff])
    );

    // NULL vs empty string preserved.
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Postgres,
            &NeutralType::Text {
                max_len: None,
                fixed: false
            },
            Cell::Null
        ),
        Param::Null
    );
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Postgres,
            &NeutralType::Text {
                max_len: None,
                fixed: false
            },
            Cell::Text("")
        ),
        Param::Text(String::new())
    );

    // Exact decimal & huge unsigned integer untouched.
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Postgres,
            &NeutralType::Decimal {
                precision: Some(38),
                scale: Some(12)
            },
            Cell::Text("12345678901234567890123456.123456789012")
        ),
        Param::Text("12345678901234567890123456.123456789012".into())
    );
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Postgres,
            &NeutralType::BigInt { unsigned: true },
            Cell::Text("18446744073709551615")
        ),
        Param::Text("18446744073709551615".into())
    );

    // Timestamp normalization does NOT shift time zones.
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Oracle,
            &NeutralType::DateTime {
                precision: Some(6),
                with_tz: true
            },
            Cell::Text("2026-11-15T08:30:01.123456+02:00")
        ),
        Param::Text("2026-11-15 08:30:01.123456 +02:00".into())
    );
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Mysql,
            &NeutralType::DateTime {
                precision: Some(6),
                with_tz: true
            },
            Cell::Text("2026-11-15T08:30:01.123456+02:00")
        ),
        Param::Text("2026-11-15 08:30:01.123456".into())
    );
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::SqlServer,
            &NeutralType::DateTime {
                precision: Some(7),
                with_tz: false
            },
            Cell::Text("2026-11-15T08:30:01.123456789")
        ),
        Param::Text("2026-11-15 08:30:01.1234567".into())
    );
}

// ---- SQLite -> SQLite end-to-end tests ----

#[tokio::test]
async fn sqlite_to_sqlite_end_to_end_round_trip() {
    let src_path = temp_sqlite("src");
    let dst_path = temp_sqlite("dst");
    let src = db_sqlite::SqliteDriver::connect(&src_path, false)
        .await
        .unwrap();
    let dst = db_sqlite::SqliteDriver::connect(&dst_path, false)
        .await
        .unwrap();

    exec_sql(
        &src,
        "CREATE TABLE items (
            id INTEGER NOT NULL PRIMARY KEY,
            big_dec DECIMAL(10,4),
            exact_dec TEXT,
            txt TEXT,
            bin BLOB,
            ts TEXT
        )",
    )
    .await;

    let big_int = i64::MAX.to_string();
    let big_dec = "12345.6789";
    let exact_dec = "12345678901234567890.1234567891";
    let emoji = "日本語 🎉🚀👨‍👩‍👧‍👦 café";
    let raw_bin: Vec<u8> = vec![0x00, 0x01, 0xfe, 0xff, b'Z'];
    let utf8_bin: Vec<u8> = b"plain-bytes".to_vec();
    let ts = "2026-11-15 08:30:01.123456+09:00";

    exec_params(
        &src,
        "INSERT INTO items (id, big_dec, exact_dec, txt, bin, ts) VALUES (?, ?, ?, ?, ?, ?)",
        vec![
            Param::Text("1".into()),
            Param::Text(big_dec.into()),
            Param::Text(exact_dec.into()),
            Param::Text(String::new()), // empty string (must NOT become NULL!)
            Param::Bytes(raw_bin.clone()),
            Param::Text(ts.into()),
        ],
    )
    .await;
    exec_params(
        &src,
        "INSERT INTO items (id, big_dec, exact_dec, txt, bin, ts) VALUES (?, ?, ?, ?, ?, ?)",
        vec![
            Param::Text(big_int.clone()),
            Param::Null,
            Param::Null,
            Param::Text(emoji.into()),
            Param::Bytes(utf8_bin.clone()),
            Param::Null,
        ],
    )
    .await;
    exec_params(
        &src,
        "INSERT INTO items (id, big_dec, exact_dec, txt, bin, ts) VALUES (?, ?, ?, ?, ?, ?)",
        vec![
            Param::Text(i64::MIN.to_string()),
            Param::Text("0.0001".into()),
            Param::Text("0.0000000001".into()),
            Param::Null,
            Param::Bytes(vec![]),
            Param::Text("2020-02-29 23:59:59".into()),
        ],
    )
    .await;

    let spec = TableCopySpec {
        source_engine: DbKind::Sqlite,
        source: TableRef::new(None, "items"),
        target_engine: DbKind::Sqlite,
        target: TableRef::new(None, "items_copy"),
        mode: CopyMode::CreateNew,
        columns: None,
        where_clause: None,
    };
    let plan = inspect_and_plan(&src, &spec).await.unwrap();
    let gated = GatedTarget::after_production_gate(&plan);
    let cancel = new_cancel();
    let mut last_progress = None;
    let rep = copy_table(
        &src,
        &dst,
        &plan,
        &gated,
        &CopyOptions {
            batch_size: 2,
            on_error: OnError::Stop,
            scope: TxScope::PerBatch,
        },
        &cancel,
        |p| last_progress = Some(p),
    )
    .await;

    assert!(rep.ok(), "copy failed: {:?}", rep.fatal);
    assert!(rep.table_created);
    assert_eq!(rep.rows_read, 3);
    assert_eq!(rep.rows_written, 3);
    assert_eq!(rep.rows_committed, 3);
    assert_eq!(last_progress.unwrap().rows_committed, 3);

    let rows = read_all(
        &dst,
        "SELECT id, big_dec, exact_dec, txt, bin, ts FROM items_copy ORDER BY id",
    )
    .await;
    assert_eq!(rows.len(), 3);
    // Row 0: i64::MIN
    assert_eq!(
        cell_text(&rows[0][0]).as_deref(),
        Some(i64::MIN.to_string().as_str())
    );
    assert_eq!(cell_text(&rows[0][1]).as_deref(), Some("0.0001"));
    assert_eq!(cell_text(&rows[0][2]).as_deref(), Some("0.0000000001"));
    assert_eq!(rows[0][3], None);
    assert_eq!(rows[0][4].as_deref(), Some(&[][..]));
    // Row 1: id = 1
    assert_eq!(cell_text(&rows[1][0]).as_deref(), Some("1"));
    assert_eq!(cell_text(&rows[1][1]).as_deref(), Some(big_dec));
    assert_eq!(cell_text(&rows[1][2]).as_deref(), Some(exact_dec));
    assert_eq!(cell_text(&rows[1][3]).as_deref(), Some("")); // empty string kept!
    assert_eq!(rows[1][4].as_deref(), Some(raw_bin.as_slice()));
    assert_eq!(cell_text(&rows[1][5]).as_deref(), Some(ts));
    // Row 2: i64::MAX
    assert_eq!(cell_text(&rows[2][0]).as_deref(), Some(big_int.as_str()));
    assert_eq!(rows[2][1], None);
    assert_eq!(rows[2][2], None);
    assert_eq!(cell_text(&rows[2][3]).as_deref(), Some(emoji));
    assert_eq!(rows[2][4].as_deref(), Some(utf8_bin.as_slice()));
    assert_eq!(rows[2][5], None);

    // Append mode with WHERE and column subset (never truncates existing rows).
    let append_spec = TableCopySpec {
        source_engine: DbKind::Sqlite,
        source: TableRef::new(None, "items"),
        target_engine: DbKind::Sqlite,
        target: TableRef::new(None, "items_copy"),
        mode: CopyMode::Append,
        columns: Some(vec!["id".into(), "txt".into()]),
        where_clause: Some("id = 1".into()),
    };
    let append_plan = inspect_and_plan(&src, &append_spec).await.unwrap();
    let append_gated = GatedTarget::after_production_gate(&append_plan);
    let append_rep = copy_table(
        &src,
        &dst,
        &append_plan,
        &append_gated,
        &CopyOptions {
            batch_size: 10,
            on_error: OnError::Skip,
            scope: TxScope::PerBatch,
        },
        &cancel,
        |_| {},
    )
    .await;
    assert!(append_rep.ok());
    assert_eq!(append_rep.rows_read, 1);
    assert_eq!(append_rep.rows_committed, 0);
    assert_eq!(append_rep.rows_skipped, 1);
    assert_eq!(append_rep.errors.len(), 1);
    // Original 3 rows are untouched!
    assert_eq!(
        read_all(&dst, "SELECT COUNT(*) FROM items_copy").await[0][0],
        Some(b"3".to_vec())
    );

    remove_temp_sqlite(&src_path);
    remove_temp_sqlite(&dst_path);
}

#[tokio::test]
async fn sqlite_cancel_and_single_tx_rollback_report_exact_committed_rows() {
    let src_path = temp_sqlite("cancel-src");
    let dst_path = temp_sqlite("cancel-dst");
    let src = db_sqlite::SqliteDriver::connect(&src_path, false)
        .await
        .unwrap();
    let dst = db_sqlite::SqliteDriver::connect(&dst_path, false)
        .await
        .unwrap();

    exec_sql(
        &src,
        "CREATE TABLE nums (id INTEGER NOT NULL PRIMARY KEY, v TEXT)",
    )
    .await;
    for i in 1..=50 {
        exec_params(
            &src,
            "INSERT INTO nums (id, v) VALUES (?, ?)",
            vec![Param::Text(i.to_string()), Param::Text(format!("row-{i}"))],
        )
        .await;
    }

    // PerBatch cancel after first batch commits.
    let spec = TableCopySpec {
        source_engine: DbKind::Sqlite,
        source: TableRef::new(None, "nums"),
        target_engine: DbKind::Sqlite,
        target: TableRef::new(None, "nums_pb"),
        mode: CopyMode::CreateNew,
        columns: None,
        where_clause: None,
    };
    let plan = inspect_and_plan(&src, &spec).await.unwrap();
    let gated = GatedTarget::after_production_gate(&plan);
    let cancel = new_cancel();
    let cancel_cb = cancel.clone();
    // Pre-cancel after the first batch is read by polling progress.
    let rep = copy_table(
        &src,
        &dst,
        &plan,
        &gated,
        &CopyOptions {
            batch_size: 10,
            on_error: OnError::Stop,
            scope: TxScope::PerBatch,
        },
        &cancel,
        move |p| {
            if p.rows_committed >= 10 {
                cancel_cb.cancel();
            }
        },
    )
    .await;
    // Target table must still exist (never dropped).
    let actual: u64 = cell_text(&read_all(&dst, "SELECT COUNT(*) FROM nums_pb").await[0][0])
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(rep.rows_committed, actual);
    assert!(rep.table_created);

    // Single scope error rolls back everything; committed is exactly 0.
    let bad_spec = TableCopySpec {
        source_engine: DbKind::Sqlite,
        source: TableRef::new(None, "nums"),
        target_engine: DbKind::Sqlite,
        target: TableRef::new(None, "nums_single"),
        mode: CopyMode::CreateNew,
        columns: None,
        where_clause: None,
    };
    let bad_plan = inspect_and_plan(&src, &bad_spec).await.unwrap();
    let bad_gated = GatedTarget::after_production_gate(&bad_plan);
    exec_sql(
        &dst,
        "CREATE TABLE nums_single (id INTEGER NOT NULL PRIMARY KEY, v TEXT)",
    )
    .await;
    exec_params(
        &dst,
        "INSERT INTO nums_single (id, v) VALUES (?, ?)",
        vec![Param::Text("25".into()), Param::Text("conflict".into())],
    )
    .await;
    let append_plan = TableCopyPlan {
        mode: CopyMode::Append,
        create_table_sql: None,
        ..bad_plan
    };
    let rep_single = copy_table(
        &src,
        &dst,
        &append_plan,
        &bad_gated,
        &CopyOptions {
            batch_size: 10,
            on_error: OnError::Stop,
            scope: TxScope::Single,
        },
        &new_cancel(),
        |_| {},
    )
    .await;
    assert!(!rep_single.ok());
    assert!(rep_single.rolled_back);
    assert_eq!(rep_single.rows_committed, 0);
    // Pre-existing row 25 is still there (never truncated or dropped!).
    assert_eq!(
        read_all(&dst, "SELECT COUNT(*) FROM nums_single").await[0][0],
        Some(b"1".to_vec())
    );

    remove_temp_sqlite(&src_path);
    remove_temp_sqlite(&dst_path);
}

#[tokio::test]
async fn multi_table_copy_aggregates_totals() {
    let src_path = temp_sqlite("multi-src");
    let dst_path = temp_sqlite("multi-dst");
    let src = db_sqlite::SqliteDriver::connect(&src_path, false)
        .await
        .unwrap();
    let dst = db_sqlite::SqliteDriver::connect(&dst_path, false)
        .await
        .unwrap();

    exec_sql(&src, "CREATE TABLE t1 (id INTEGER PRIMARY KEY, a TEXT)").await;
    exec_sql(&src, "CREATE TABLE t2 (id INTEGER PRIMARY KEY, b TEXT)").await;
    exec_sql(&src, "INSERT INTO t1 VALUES (1, 'x'), (2, 'y')").await;
    exec_sql(&src, "INSERT INTO t2 VALUES (10, 'z')").await;

    let p1 = inspect_and_plan(
        &src,
        &TableCopySpec {
            source_engine: DbKind::Sqlite,
            source: TableRef::new(None, "t1"),
            target_engine: DbKind::Sqlite,
            target: TableRef::new(None, "t1"),
            mode: CopyMode::CreateNew,
            columns: None,
            where_clause: None,
        },
    )
    .await
    .unwrap();
    let p2 = inspect_and_plan(
        &src,
        &TableCopySpec {
            source_engine: DbKind::Sqlite,
            source: TableRef::new(None, "t2"),
            target_engine: DbKind::Sqlite,
            target: TableRef::new(None, "t2"),
            mode: CopyMode::CreateNew,
            columns: None,
            where_clause: None,
        },
    )
    .await
    .unwrap();

    let g1 = GatedTarget::after_production_gate(&p1);
    let g2 = GatedTarget::after_production_gate(&p2);
    let rep = copy_tables(
        &src,
        &dst,
        &[(&p1, g1), (&p2, g2)],
        &CopyOptions::default(),
        &new_cancel(),
        |_, _, _| {},
    )
    .await;

    assert!(rep.ok());
    assert_eq!(rep.tables.len(), 2);
    assert_eq!(rep.total_read, 3);
    assert_eq!(rep.total_committed, 3);

    remove_temp_sqlite(&src_path);
    remove_temp_sqlite(&dst_path);
}

#[tokio::test]
async fn gated_target_mismatch_is_rejected() {
    let src_path = temp_sqlite("gate-src");
    let dst_path = temp_sqlite("gate-dst");
    let src = db_sqlite::SqliteDriver::connect(&src_path, false)
        .await
        .unwrap();
    let dst = db_sqlite::SqliteDriver::connect(&dst_path, false)
        .await
        .unwrap();
    exec_sql(&src, "CREATE TABLE a (id INTEGER PRIMARY KEY)").await;
    exec_sql(&src, "CREATE TABLE b (id INTEGER PRIMARY KEY)").await;

    let pa = inspect_and_plan(
        &src,
        &TableCopySpec {
            source_engine: DbKind::Sqlite,
            source: TableRef::new(None, "a"),
            target_engine: DbKind::Sqlite,
            target: TableRef::new(None, "a"),
            mode: CopyMode::CreateNew,
            columns: None,
            where_clause: None,
        },
    )
    .await
    .unwrap();
    let pb = inspect_and_plan(
        &src,
        &TableCopySpec {
            source_engine: DbKind::Sqlite,
            source: TableRef::new(None, "b"),
            target_engine: DbKind::Sqlite,
            target: TableRef::new(None, "b"),
            mode: CopyMode::CreateNew,
            columns: None,
            where_clause: None,
        },
    )
    .await
    .unwrap();

    let gate_for_b = GatedTarget::after_production_gate(&pb);
    let rep = copy_table(
        &src,
        &dst,
        &pa,
        &gate_for_b,
        &CopyOptions::default(),
        &new_cancel(),
        |_| {},
    )
    .await;
    assert!(!rep.ok());
    assert!(rep.fatal.unwrap().contains("does not match"));

    remove_temp_sqlite(&src_path);
    remove_temp_sqlite(&dst_path);
}

// ---- Backpressure / bounded memory test ----

struct MockSource {
    total_batches: usize,
    rows_per_batch: usize,
    produced: Arc<AtomicUsize>,
}

struct MockCtl;
impl QueryControl for MockCtl {
    fn cancel(&self) {}
}

impl Driver for MockSource {
    fn kind(&self) -> &'static str {
        "mock-src"
    }
    fn query(&self, _sql: String, _opts: QueryOptions) -> QueryHandle {
        let (sink, handle) = channel(DEFAULT_WINDOW, Arc::new(MockCtl));
        let total = self.total_batches;
        let rpb = self.rows_per_batch;
        let produced = self.produced.clone();
        tokio::spawn(async move {
            let _ = sink
                .send(QueryEvent::Columns(vec![ColumnMeta {
                    name: "id".into(),
                    type_name: "integer".into(),
                    nullable: Some(false),
                    origin: None,
                }]))
                .await;
            let mut n = 0u64;
            for _ in 0..total {
                let mut bb = BatchBuilder::new(1);
                for _ in 0..rpb {
                    n += 1;
                    bb.push(Some(n.to_string().as_bytes()));
                    bb.end_row();
                }
                if sink.send(QueryEvent::Batch(bb.finish())).await.is_err() {
                    return;
                }
                produced.fetch_add(1, Ordering::SeqCst);
            }
            let _ = sink
                .send(QueryEvent::Finished(Outcome::Done { rows: n }))
                .await;
        });
        handle
    }
    fn kill_session(&self, _: u64) -> QueryHandle {
        db_core::finished(Outcome::Done { rows: 0 })
    }
}

struct SlowTarget {
    produced: Arc<AtomicUsize>,
    consumed: Arc<AtomicUsize>,
    max_ahead: Arc<AtomicUsize>,
    delay: Duration,
}

struct SlowSession {
    produced: Arc<AtomicUsize>,
    consumed: Arc<AtomicUsize>,
    max_ahead: Arc<AtomicUsize>,
    delay: Duration,
}

impl Driver for SlowTarget {
    fn kind(&self) -> &'static str {
        "mock-dst"
    }
    fn query(&self, _: String, _: QueryOptions) -> QueryHandle {
        db_core::finished(Outcome::Done { rows: 0 })
    }
    fn kill_session(&self, _: u64) -> QueryHandle {
        db_core::finished(Outcome::Done { rows: 0 })
    }
    fn session(
        &self,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Box<dyn Driver>, DbError>> + Send + '_>,
    > {
        let s = SlowSession {
            produced: self.produced.clone(),
            consumed: self.consumed.clone(),
            max_ahead: self.max_ahead.clone(),
            delay: self.delay,
        };
        Box::pin(async move { Ok(Box::new(s) as Box<dyn Driver>) })
    }
}

impl Driver for SlowSession {
    fn kind(&self) -> &'static str {
        "mock-dst"
    }
    fn query(&self, _: String, _: QueryOptions) -> QueryHandle {
        db_core::finished(Outcome::Done { rows: 0 })
    }
    fn execute(&self, _: String, _: Vec<Param>, _: QueryOptions) -> QueryHandle {
        let (sink, handle) = channel(1, Arc::new(MockCtl));
        let produced = self.produced.clone();
        let consumed = self.consumed.clone();
        let max_ahead = self.max_ahead.clone();
        let delay = self.delay;
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            let c = consumed.fetch_add(1, Ordering::SeqCst) + 1;
            let p = produced.load(Ordering::SeqCst);
            let ahead = p.saturating_sub(c);
            max_ahead.fetch_max(ahead, Ordering::SeqCst);
            let _ = sink.send(QueryEvent::Affected { rows: 1 }).await;
            let _ = sink
                .send(QueryEvent::Finished(Outcome::Done { rows: 0 }))
                .await;
        });
        handle
    }
    fn kill_session(&self, _: u64) -> QueryHandle {
        db_core::finished(Outcome::Done { rows: 0 })
    }
}

#[tokio::test]
async fn slow_target_applies_backpressure_and_bounds_reader_buffer() {
    let produced = Arc::new(AtomicUsize::new(0));
    let consumed = Arc::new(AtomicUsize::new(0));
    let max_ahead = Arc::new(AtomicUsize::new(0));

    let src = MockSource {
        total_batches: 50,
        rows_per_batch: 10,
        produced: produced.clone(),
    };
    let dst = SlowTarget {
        produced: produced.clone(),
        consumed: consumed.clone(),
        max_ahead: max_ahead.clone(),
        delay: Duration::from_millis(5),
    };

    let structure = TableStructure {
        columns: vec![col("id", "integer", false, true)],
        ..Default::default()
    };
    let plan = plan_table_copy(
        &TableCopySpec {
            source_engine: DbKind::Postgres,
            source: TableRef::new(None, "s"),
            target_engine: DbKind::Postgres,
            target: TableRef::new(None, "t"),
            mode: CopyMode::Append,
            columns: None,
            where_clause: None,
        },
        &structure,
    )
    .unwrap();
    let gated = GatedTarget::after_production_gate(&plan);
    let rep = copy_table(
        &src,
        &dst,
        &plan,
        &gated,
        &CopyOptions {
            batch_size: 10,
            on_error: OnError::Stop,
            scope: TxScope::PerBatch,
        },
        &new_cancel(),
        |_| {},
    )
    .await;

    assert!(rep.ok(), "copy failed: {:?}", rep.fatal);
    assert_eq!(rep.rows_committed, 500);
    // Reader may only stay ahead by the bounded channel window (+1 in flight).
    let peak = max_ahead.load(Ordering::SeqCst);
    assert!(
        peak <= DEFAULT_WINDOW + 1,
        "reader buffered {peak} batches ahead (limit {})",
        DEFAULT_WINDOW + 1
    );
}

// ---- Ignored live cross-engine tests ----

fn env_var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.is_empty())
}

async fn connect_mysql_env() -> Option<(DriverHandle, String)> {
    let dsn = env_var("MYSQL_TEST_DSN")?;
    let (mut conn, pw) = crate::connection::store::parse_dsn(&dsn).expect("valid MYSQL_TEST_DSN");
    conn.tls = crate::connection::store::Tls::Disabled;
    let schema = conn.database.clone().unwrap_or_else(|| "locus".into());
    let d = DriverHandle::connect(
        &tokio::runtime::Handle::current(),
        &conn,
        pw,
        Default::default(),
    )
    .await
    .unwrap();
    Some((d, schema))
}

async fn connect_pg_env() -> Option<(DriverHandle, String)> {
    let host = env_var("PG_TEST_HOST")?;
    let port: u16 = env_var("PG_TEST_PORT")?.parse().ok()?;
    let user = env_var("PG_TEST_USER")?;
    let pass = env_var("PG_TEST_PASSWORD").unwrap_or_default();
    let db = env_var("PG_TEST_DB").or_else(|| env_var("PG_TEST_DATABASE"))?;
    let tls = match env_var("PG_TEST_TLS").as_deref() {
        Some("require") => db_core::TlsMode::Require,
        Some("require-unverified") => db_core::TlsMode::RequireUnverified,
        Some("disabled") => db_core::TlsMode::Disabled,
        _ => db_core::TlsMode::Disabled,
    };
    let d = db_postgres::PgDriver::connect(
        &tokio::runtime::Handle::current(),
        db_core::ConnectOptions {
            host,
            port,
            user,
            password: pass,
            database: Some(db),
            tls,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let schema = d
        .catalog()
        .unwrap()
        .current_schema()
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| "public".into());
    Some((DriverHandle::from_driver(DbKind::Postgres, d), schema))
}

async fn connect_oracle_env() -> Option<DriverHandle> {
    let host = env_var("ORACLE_TEST_HOST")?;
    let port: u16 = env_var("ORACLE_TEST_PORT")?.parse().ok()?;
    let user = env_var("ORACLE_TEST_USER")?;
    let pass = env_var("ORACLE_TEST_PASSWORD").unwrap_or_default();
    let svc = env_var("ORACLE_TEST_SERVICE")?;
    let exe = crate::connection::driver::sidecar_exe().unwrap();
    let d = db_sidecar_client::SidecarDriver::spawn_driver(
        &tokio::runtime::Handle::current(),
        exe,
        "oracle",
        db_core::ConnectOptions {
            host,
            port,
            user,
            password: pass,
            database: Some(svc),
            tls: db_core::TlsMode::Disabled,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    Some(DriverHandle::from_driver(DbKind::Oracle, d))
}

async fn connect_mssql_env() -> Option<DriverHandle> {
    let host = env_var("MSSQL_TEST_HOST")?;
    let port: u16 = env_var("MSSQL_TEST_PORT")?.parse().ok()?;
    let user = env_var("MSSQL_TEST_USER")?;
    let pass = env_var("MSSQL_TEST_PASSWORD").unwrap_or_default();
    let db = env_var("MSSQL_TEST_DATABASE")
        .or_else(|| env_var("MSSQL_TEST_DB"))
        .unwrap_or_else(|| "master".into());
    let tls = match env_var("MSSQL_TEST_TLS").as_deref() {
        Some("require") => db_core::TlsMode::Require,
        Some("disabled") => db_core::TlsMode::Disabled,
        _ => db_core::TlsMode::RequireUnverified,
    };
    let exe = crate::connection::driver::sidecar_exe().unwrap();
    let d = db_sidecar_client::SidecarDriver::spawn_driver(
        &tokio::runtime::Handle::current(),
        exe,
        "mssql",
        db_core::ConnectOptions {
            host,
            port,
            user,
            password: pass,
            database: Some(db),
            tls,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    Some(DriverHandle::from_driver(DbKind::SqlServer, d))
}

#[tokio::test]
#[ignore = "needs live MySQL and PostgreSQL servers"]
async fn live_mysql_to_postgres() {
    let (Some((mysql, my_db)), Some((pg, pg_schema))) =
        (connect_mysql_env().await, connect_pg_env().await)
    else {
        return;
    };
    let tbl = "locus_w_tablecopy_my_pg";
    let _ = mysql
        .query(
            format!("DROP TABLE IF EXISTS `{my_db}`.`{tbl}`"),
            Default::default(),
        )
        .next()
        .await;
    let _ = pg
        .query(
            format!("DROP TABLE IF EXISTS \"{pg_schema}\".\"{tbl}\""),
            Default::default(),
        )
        .next()
        .await;

    exec_sql(
        &mysql,
        &format!(
            "CREATE TABLE `{my_db}`.`{tbl}` (
                id INT UNSIGNED NOT NULL PRIMARY KEY,
                u64_col BIGINT UNSIGNED,
                dec_col DECIMAL(30,8),
                flag TINYINT(1),
                txt VARCHAR(100),
                bin_col VARBINARY(32),
                js JSON,
                dt DATETIME(6)
            ) CHARACTER SET utf8mb4"
        ),
    )
    .await;
    exec_params(
        &mysql,
        &format!("INSERT INTO `{my_db}`.`{tbl}` VALUES (?, ?, ?, ?, ?, ?, ?, ?)"),
        vec![
            Param::Text("1".into()),
            Param::Text("18446744073709551615".into()),
            Param::Text("1234567890123456789012.87654321".into()),
            Param::Text("1".into()),
            Param::Text("hello 🎉 日本語".into()),
            Param::Bytes(vec![0x00, 0x01, 0xfe, 0xff]),
            Param::Text("{\"k\":1}".into()),
            Param::Text("2026-11-15 08:30:01.123456".into()),
        ],
    )
    .await;
    exec_params(
        &mysql,
        &format!("INSERT INTO `{my_db}`.`{tbl}` VALUES (?, ?, ?, ?, ?, ?, ?, ?)"),
        vec![
            Param::Text("2".into()),
            Param::Null,
            Param::Null,
            Param::Text("0".into()),
            Param::Text(String::new()),
            Param::Bytes(b"utf8-bin".to_vec()),
            Param::Null,
            Param::Null,
        ],
    )
    .await;

    let plan = inspect_and_plan(
        &mysql,
        &TableCopySpec {
            source_engine: DbKind::Mysql,
            source: TableRef::new(Some(my_db.clone()), tbl),
            target_engine: DbKind::Postgres,
            target: TableRef::new(Some(pg_schema.clone()), tbl),
            mode: CopyMode::CreateNew,
            columns: None,
            where_clause: None,
        },
    )
    .await
    .unwrap();
    let gated = GatedTarget::after_production_gate(&plan);
    let rep = copy_table(
        &mysql,
        &pg,
        &plan,
        &gated,
        &CopyOptions::default(),
        &new_cancel(),
        |_| {},
    )
    .await;
    assert!(rep.ok(), "mysql->pg failed: {:?}", rep.fatal);
    assert_eq!(rep.rows_committed, 2);

    let rows = read_all(
        &pg,
        &format!(
            "SELECT id, u64_col, dec_col, flag, txt, bin_col, js, dt FROM \"{pg_schema}\".\"{tbl}\" ORDER BY id"
        ),
    )
    .await;
    assert_eq!(rows.len(), 2);
    assert_eq!(
        cell_text(&rows[0][1]).as_deref(),
        Some("18446744073709551615")
    );
    assert_eq!(
        cell_text(&rows[0][2]).as_deref(),
        Some("1234567890123456789012.87654321")
    );
    assert_eq!(cell_text(&rows[0][3]).as_deref(), Some("t"));
    assert_eq!(cell_text(&rows[0][4]).as_deref(), Some("hello 🎉 日本語"));
    assert_eq!(rows[0][5].as_deref(), Some(&[0x00, 0x01, 0xfe, 0xff][..]));
    assert_eq!(cell_text(&rows[0][6]).as_deref(), Some("{\"k\": 1}"));
    assert_eq!(
        cell_text(&rows[0][7]).as_deref(),
        Some("2026-11-15 08:30:01.123456")
    );
    assert_eq!(rows[1][1], None);
    assert_eq!(cell_text(&rows[1][4]).as_deref(), Some(""));
    assert_eq!(rows[1][5].as_deref(), Some(&b"utf8-bin"[..]));

    exec_sql(&mysql, &format!("DROP TABLE IF EXISTS `{my_db}`.`{tbl}`")).await;
    exec_sql(
        &pg,
        &format!("DROP TABLE IF EXISTS \"{pg_schema}\".\"{tbl}\""),
    )
    .await;
}

#[tokio::test]
#[ignore = "needs live PostgreSQL and MySQL servers"]
async fn live_postgres_to_mysql() {
    let (Some((pg, pg_schema)), Some((mysql, my_db))) =
        (connect_pg_env().await, connect_mysql_env().await)
    else {
        return;
    };
    let tbl = "locus_w_tablecopy_pg_my";
    let _ = pg
        .query(
            format!("DROP TABLE IF EXISTS \"{pg_schema}\".\"{tbl}\""),
            Default::default(),
        )
        .next()
        .await;
    let _ = mysql
        .query(
            format!("DROP TABLE IF EXISTS `{my_db}`.`{tbl}`"),
            Default::default(),
        )
        .next()
        .await;

    exec_sql(
        &pg,
        &format!(
            "CREATE TABLE \"{pg_schema}\".\"{tbl}\" (
                id bigint NOT NULL PRIMARY KEY,
                dec_col numeric(28,6),
                flag boolean,
                txt text,
                bin_col bytea,
                uid uuid,
                js jsonb,
                ts timestamp(6) without time zone
            )"
        ),
    )
    .await;
    exec_params(
        &pg,
        &format!("INSERT INTO \"{pg_schema}\".\"{tbl}\" VALUES (?, ?, ?, ?, ?, ?, ?, ?)"),
        vec![
            Param::Text("9007199254740993".into()),
            Param::Text("-98765432109876543210.123456".into()),
            Param::Text("true".into()),
            Param::Text("café 🚀".into()),
            Param::Bytes(vec![0x00, 0x7f, 0x80, 0xff]),
            Param::Text("550e8400-e29b-41d4-a716-446655440000".into()),
            Param::Text("{\"a\":[1,2]}".into()),
            Param::Text("2026-07-04 12:34:56.654321".into()),
        ],
    )
    .await;
    exec_params(
        &pg,
        &format!("INSERT INTO \"{pg_schema}\".\"{tbl}\" VALUES (?, ?, ?, ?, ?, ?, ?, ?)"),
        vec![
            Param::Text("2".into()),
            Param::Null,
            Param::Text("false".into()),
            Param::Text(String::new()),
            Param::Bytes(vec![]),
            Param::Null,
            Param::Null,
            Param::Null,
        ],
    )
    .await;

    let plan = inspect_and_plan(
        &pg,
        &TableCopySpec {
            source_engine: DbKind::Postgres,
            source: TableRef::new(Some(pg_schema.clone()), tbl),
            target_engine: DbKind::Mysql,
            target: TableRef::new(Some(my_db.clone()), tbl),
            mode: CopyMode::CreateNew,
            columns: None,
            where_clause: None,
        },
    )
    .await
    .unwrap();
    let gated = GatedTarget::after_production_gate(&plan);
    let rep = copy_table(
        &pg,
        &mysql,
        &plan,
        &gated,
        &CopyOptions::default(),
        &new_cancel(),
        |_| {},
    )
    .await;
    assert!(rep.ok(), "pg->mysql failed: {:?}", rep.fatal);
    assert_eq!(rep.rows_committed, 2);

    let rows = read_all(
        &mysql,
        &format!(
            "SELECT id, dec_col, flag, txt, bin_col, uid, js, ts FROM `{my_db}`.`{tbl}` ORDER BY id"
        ),
    )
    .await;
    assert_eq!(rows.len(), 2);
    assert_eq!(cell_text(&rows[0][0]).as_deref(), Some("2"));
    assert_eq!(rows[0][1], None);
    assert_eq!(cell_text(&rows[0][3]).as_deref(), Some(""));
    assert_eq!(rows[0][4].as_deref(), Some(&[][..]));
    assert_eq!(cell_text(&rows[1][0]).as_deref(), Some("9007199254740993"));
    assert_eq!(
        cell_text(&rows[1][1]).as_deref(),
        Some("-98765432109876543210.123456")
    );
    assert_eq!(cell_text(&rows[1][2]).as_deref(), Some("1"));
    assert_eq!(cell_text(&rows[1][3]).as_deref(), Some("café 🚀"));
    assert_eq!(rows[1][4].as_deref(), Some(&[0x00, 0x7f, 0x80, 0xff][..]));
    assert_eq!(
        cell_text(&rows[1][5]).as_deref(),
        Some("550e8400-e29b-41d4-a716-446655440000")
    );
    assert_eq!(
        cell_text(&rows[1][7]).as_deref(),
        Some("2026-07-04 12:34:56.654321")
    );

    exec_sql(
        &pg,
        &format!("DROP TABLE IF EXISTS \"{pg_schema}\".\"{tbl}\""),
    )
    .await;
    exec_sql(&mysql, &format!("DROP TABLE IF EXISTS `{my_db}`.`{tbl}`")).await;
}

#[tokio::test]
#[ignore = "needs live Oracle and PostgreSQL servers"]
async fn live_oracle_to_postgres() {
    let (Some(ora), Some((pg, pg_schema))) = (connect_oracle_env().await, connect_pg_env().await)
    else {
        return;
    };
    let schema = env_var("ORACLE_TEST_USER").unwrap().to_ascii_uppercase();
    let tbl = "LOCUS_W_TABLECOPY_ORA_PG";
    let pg_tbl = "locus_w_tablecopy_ora_pg";
    let _ = ora
        .query(
            format!("BEGIN EXECUTE IMMEDIATE 'DROP TABLE \"{schema}\".\"{tbl}\"'; EXCEPTION WHEN OTHERS THEN NULL; END;"),
            Default::default(),
        )
        .next()
        .await;
    let _ = pg
        .query(
            format!("DROP TABLE IF EXISTS \"{pg_schema}\".\"{pg_tbl}\""),
            Default::default(),
        )
        .next()
        .await;

    exec_sql(
        &ora,
        &format!(
            "CREATE TABLE \"{schema}\".\"{tbl}\" (
                ID NUMBER(19) NOT NULL PRIMARY KEY,
                DEC_COL NUMBER(24,6),
                TXT VARCHAR2(100 CHAR),
                BIN_COL RAW(16),
                DT DATE,
                TSTZ TIMESTAMP(6) WITH TIME ZONE
            )"
        ),
    )
    .await;
    exec_params(
        &ora,
        &format!(
            "INSERT INTO \"{schema}\".\"{tbl}\" VALUES (?, ?, ?, ?, TO_DATE(?, 'YYYY-MM-DD HH24:MI:SS'), TO_TIMESTAMP_TZ(?, 'YYYY-MM-DD HH24:MI:SS.FF6 TZH:TZM'))"
        ),
        vec![
            Param::Text("1".into()),
            Param::Text("12345678901234567.123456".into()),
            Param::Text("oracle 🎉".into()),
            Param::Bytes(vec![0xde, 0xad, 0x00, 0xbe, 0xef]),
            Param::Text("2026-03-10 14:15:16".into()),
            Param::Text("2026-03-10 14:15:16.123456 +02:00".into()),
        ],
    )
    .await;

    let plan = inspect_and_plan(
        &ora,
        &TableCopySpec {
            source_engine: DbKind::Oracle,
            source: TableRef::new(Some(schema.clone()), tbl),
            target_engine: DbKind::Postgres,
            target: TableRef::new(Some(pg_schema.clone()), pg_tbl),
            mode: CopyMode::CreateNew,
            columns: None,
            where_clause: None,
        },
    )
    .await
    .unwrap();
    let gated = GatedTarget::after_production_gate(&plan);
    let rep = copy_table(
        &ora,
        &pg,
        &plan,
        &gated,
        &CopyOptions::default(),
        &new_cancel(),
        |_| {},
    )
    .await;
    assert!(rep.ok(), "oracle->pg failed: {:?}", rep.fatal);
    assert_eq!(rep.rows_committed, 1);

    let rows = read_all(
        &pg,
        &format!(
            "SELECT \"ID\", \"DEC_COL\", \"TXT\", \"BIN_COL\", \"DT\", \"TSTZ\" AT TIME ZONE 'UTC' FROM \"{pg_schema}\".\"{pg_tbl}\""
        ),
    )
    .await;
    assert_eq!(rows.len(), 1);
    assert_eq!(cell_text(&rows[0][0]).as_deref(), Some("1"));
    assert_eq!(
        cell_text(&rows[0][1]).as_deref(),
        Some("12345678901234567.123456")
    );
    assert_eq!(cell_text(&rows[0][2]).as_deref(), Some("oracle 🎉"));
    assert_eq!(
        rows[0][3].as_deref(),
        Some(&[0xde, 0xad, 0x00, 0xbe, 0xef][..])
    );
    assert_eq!(
        cell_text(&rows[0][4]).as_deref(),
        Some("2026-03-10 14:15:16")
    );
    // 2026-03-10 14:15:16.123456 +02:00 == 2026-03-10 12:15:16.123456 UTC.
    assert!(
        cell_text(&rows[0][5])
            .unwrap()
            .starts_with("2026-03-10 12:15:16.123456"),
        "got {:?}",
        cell_text(&rows[0][5])
    );

    exec_sql(&ora, &format!("DROP TABLE \"{schema}\".\"{tbl}\"")).await;
    exec_sql(
        &pg,
        &format!("DROP TABLE IF EXISTS \"{pg_schema}\".\"{pg_tbl}\""),
    )
    .await;
}

#[tokio::test]
#[ignore = "needs live SQL Server and PostgreSQL servers"]
async fn live_sqlserver_to_postgres() {
    let (Some(ms), Some((pg, pg_schema))) = (connect_mssql_env().await, connect_pg_env().await)
    else {
        return;
    };
    let tbl = "locus_w_tablecopy_ms_pg";
    let _ = ms
        .query(
            format!("DROP TABLE IF EXISTS \"dbo\".\"{tbl}\""),
            Default::default(),
        )
        .next()
        .await;
    let _ = pg
        .query(
            format!("DROP TABLE IF EXISTS \"{pg_schema}\".\"{tbl}\""),
            Default::default(),
        )
        .next()
        .await;

    exec_sql(
        &ms,
        &format!(
            "CREATE TABLE \"dbo\".\"{tbl}\" (
                id BIGINT NOT NULL PRIMARY KEY,
                ti TINYINT,
                dec_col DECIMAL(24,6),
                flag BIT,
                txt NVARCHAR(100),
                bin_col VARBINARY(32),
                uid UNIQUEIDENTIFIER,
                dt DATETIME2(6)
            )"
        ),
    )
    .await;
    exec_params(
        &ms,
        &format!("INSERT INTO \"dbo\".\"{tbl}\" VALUES (?, ?, ?, ?, ?, ?, ?, ?)"),
        vec![
            Param::Text("1".into()),
            Param::Text("250".into()),
            Param::Text("9876543210123456.654321".into()),
            Param::Text("1".into()),
            Param::Text("mssql 🚀 日本語".into()),
            Param::Bytes(vec![0x00, 0xaa, 0x55, 0xff]),
            Param::Text("550E8400-E29B-41D4-A716-446655440000".into()),
            Param::Text("2026-08-20 09:10:11.123456".into()),
        ],
    )
    .await;
    exec_params(
        &ms,
        &format!("INSERT INTO \"dbo\".\"{tbl}\" VALUES (?, ?, ?, ?, ?, ?, ?, ?)"),
        vec![
            Param::Text("2".into()),
            Param::Null,
            Param::Null,
            Param::Text("0".into()),
            Param::Text(String::new()),
            Param::Bytes(vec![]),
            Param::Null,
            Param::Null,
        ],
    )
    .await;

    let plan = inspect_and_plan(
        &ms,
        &TableCopySpec {
            source_engine: DbKind::SqlServer,
            source: TableRef::new(Some("dbo".into()), tbl),
            target_engine: DbKind::Postgres,
            target: TableRef::new(Some(pg_schema.clone()), tbl),
            mode: CopyMode::CreateNew,
            columns: None,
            where_clause: None,
        },
    )
    .await
    .unwrap();
    let gated = GatedTarget::after_production_gate(&plan);
    let rep = copy_table(
        &ms,
        &pg,
        &plan,
        &gated,
        &CopyOptions::default(),
        &new_cancel(),
        |_| {},
    )
    .await;
    assert!(rep.ok(), "mssql->pg failed: {:?}", rep.fatal);
    assert_eq!(rep.rows_committed, 2);

    let rows = read_all(
        &pg,
        &format!(
            "SELECT id, ti, dec_col, flag, txt, bin_col, uid, dt FROM \"{pg_schema}\".\"{tbl}\" ORDER BY id"
        ),
    )
    .await;
    assert_eq!(rows.len(), 2);
    assert_eq!(cell_text(&rows[0][1]).as_deref(), Some("250"));
    assert_eq!(
        cell_text(&rows[0][2]).as_deref(),
        Some("9876543210123456.654321")
    );
    assert_eq!(cell_text(&rows[0][3]).as_deref(), Some("t"));
    assert_eq!(cell_text(&rows[0][4]).as_deref(), Some("mssql 🚀 日本語"));
    assert_eq!(rows[0][5].as_deref(), Some(&[0x00, 0xaa, 0x55, 0xff][..]));
    assert_eq!(
        cell_text(&rows[0][6]).as_deref(),
        Some("550e8400-e29b-41d4-a716-446655440000")
    );
    assert_eq!(
        cell_text(&rows[0][7]).as_deref(),
        Some("2026-08-20 09:10:11.123456")
    );
    assert_eq!(cell_text(&rows[1][4]).as_deref(), Some(""));
    assert_eq!(rows[1][5].as_deref(), Some(&[][..]));

    exec_sql(&ms, &format!("DROP TABLE IF EXISTS \"dbo\".\"{tbl}\"")).await;
    exec_sql(
        &pg,
        &format!("DROP TABLE IF EXISTS \"{pg_schema}\".\"{tbl}\""),
    )
    .await;
}

#[tokio::test]
#[ignore = "needs live MySQL and PostgreSQL servers (100k row benchmark)"]
async fn live_bench_100k_mysql_to_postgres() {
    let (Some((mysql, my_db)), Some((pg, pg_schema))) =
        (connect_mysql_env().await, connect_pg_env().await)
    else {
        return;
    };
    let tbl = "locus_w_tablecopy_bench100k";
    let _ = mysql
        .query(
            format!("DROP TABLE IF EXISTS `{my_db}`.`{tbl}`"),
            Default::default(),
        )
        .next()
        .await;
    let _ = pg
        .query(
            format!("DROP TABLE IF EXISTS \"{pg_schema}\".\"{tbl}\""),
            Default::default(),
        )
        .next()
        .await;

    exec_sql(
        &mysql,
        &format!(
            "CREATE TABLE `{my_db}`.`{tbl}` (
                id INT NOT NULL PRIMARY KEY,
                name VARCHAR(64) NOT NULL,
                amount DECIMAL(14,2) NOT NULL,
                active TINYINT(1) NOT NULL,
                created_at DATETIME NOT NULL
            ) CHARACTER SET utf8mb4"
        ),
    )
    .await;

    // Seed 100,000 rows in batches of 2000.
    let total = 100_000usize;
    let seed_batch = 2_000usize;
    let session = mysql.session().await.unwrap();
    exec_sql(&*session, "START TRANSACTION").await;
    let placeholders = vec!["(?, ?, ?, ?, ?)"; seed_batch].join(", ");
    let insert_sql = format!("INSERT INTO `{my_db}`.`{tbl}` VALUES {placeholders}");
    for base in (0..total).step_by(seed_batch) {
        let mut params = Vec::with_capacity(seed_batch * 5);
        for i in base..(base + seed_batch) {
            params.push(Param::Text((i + 1).to_string()));
            params.push(Param::Text(format!("item-{i}")));
            params.push(Param::Text(format!("{}.{:02}", i % 10000, i % 100)));
            params.push(Param::Text(if i % 2 == 0 { "1" } else { "0" }.into()));
            params.push(Param::Text("2026-05-01 12:00:00".into()));
        }
        exec_params(&*session, &insert_sql, params).await;
    }
    exec_sql(&*session, "COMMIT").await;
    drop(session);

    let plan = inspect_and_plan(
        &mysql,
        &TableCopySpec {
            source_engine: DbKind::Mysql,
            source: TableRef::new(Some(my_db.clone()), tbl),
            target_engine: DbKind::Postgres,
            target: TableRef::new(Some(pg_schema.clone()), tbl),
            mode: CopyMode::CreateNew,
            columns: None,
            where_clause: None,
        },
    )
    .await
    .unwrap();
    let gated = GatedTarget::after_production_gate(&plan);

    let t0 = Instant::now();
    let rep = copy_table(
        &mysql,
        &pg,
        &plan,
        &gated,
        &CopyOptions {
            batch_size: 1000,
            on_error: OnError::Stop,
            scope: TxScope::PerBatch,
        },
        &new_cancel(),
        |_| {},
    )
    .await;
    let elapsed = t0.elapsed();

    assert!(rep.ok(), "100k copy failed: {:?}", rep.fatal);
    assert_eq!(rep.rows_read, total as u64);
    assert_eq!(rep.rows_committed, total as u64);

    let count = cell_text(
        &read_all(
            &pg,
            &format!("SELECT COUNT(*) FROM \"{pg_schema}\".\"{tbl}\""),
        )
        .await[0][0],
    )
    .unwrap();
    assert_eq!(count, "100000");
    println!(
        "BENCH 100k mysql->postgres: {:.3}s ({:.0} rows/s)",
        elapsed.as_secs_f64(),
        total as f64 / elapsed.as_secs_f64()
    );

    exec_sql(&mysql, &format!("DROP TABLE IF EXISTS `{my_db}`.`{tbl}`")).await;
    exec_sql(
        &pg,
        &format!("DROP TABLE IF EXISTS \"{pg_schema}\".\"{tbl}\""),
    )
    .await;
}
