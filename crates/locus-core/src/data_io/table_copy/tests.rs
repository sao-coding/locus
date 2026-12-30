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
            .any(|(_, d)| *d == WarningDetail::SqliteBigIntUnsignedAsText)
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

    let clamp_ora = map_type(Postgres, Oracle, "numeric(50,10)");
    assert_eq!(clamp_ora.target_sql, "NUMBER");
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
            .any(|(_, d)| *d == WarningDetail::SqliteDecimalAsText)
    );

    assert_eq!(map_type(Oracle, Postgres, "NUMBER").target_sql, "numeric");
    let ora_num_my = map_type(Oracle, Mysql, "NUMBER");
    assert_eq!(ora_num_my.target_sql, "DECIMAL(65,30)");
    assert!(
        ora_num_my
            .warnings
            .iter()
            .any(|(_, d)| matches!(d, WarningDetail::UnconstrainedDecimal { .. }))
    );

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

    assert_eq!(
        map_type(Mysql, Postgres, "varchar(120)").target_sql,
        "varchar(120)"
    );
    assert_eq!(map_type(Mysql, Postgres, "text").target_sql, "text");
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

    let to_ora = map_type(Postgres, Oracle, "text");
    assert_eq!(to_ora.target_sql, "CLOB");
    assert!(
        to_ora
            .warnings
            .iter()
            .any(|(k, _)| *k == WarningKind::OracleEmptyStringAsNull)
    );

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

    assert_eq!(map_type(Mysql, Postgres, "json").target_sql, "json");
    assert_eq!(map_type(Postgres, Mysql, "jsonb").target_sql, "JSON");
    let json_ms = map_type(Postgres, SqlServer, "jsonb");
    assert_eq!(json_ms.target_sql, "NVARCHAR(MAX)");
    assert!(
        json_ms
            .warnings
            .iter()
            .any(|(_, d)| *d == WarningDetail::SqlServerJsonAsNvarcharMax)
    );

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
            .any(|(_, d)| matches!(d, WarningDetail::UuidAsText { .. }))
    );
}

#[test]
fn type_mapping_dates_times_and_timezones() {
    use DbKind::*;
    // Oracle DATE carries time.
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

    // MySQL TIMESTAMP renders in session time zone without offset -> warns and sets with_tz = false.
    let my_ts = map_type(Mysql, Postgres, "timestamp(6)");
    assert_eq!(
        my_ts.neutral,
        NeutralType::DateTime {
            precision: Some(6),
            with_tz: false
        }
    );
    assert!(
        my_ts
            .warnings
            .iter()
            .any(|(_, d)| *d == WarningDetail::MysqlTimestampSessionTz)
    );

    // With time zone preserved where supported.
    assert_eq!(
        map_type(Postgres, Oracle, "timestamp(6) with time zone").target_sql,
        "TIMESTAMP(6) WITH TIME ZONE"
    );
    assert_eq!(
        map_type(Postgres, SqlServer, "timestamptz").target_sql,
        "DATETIMEOFFSET(6)"
    );
    assert_eq!(
        map_type(Oracle, Postgres, "TIMESTAMP(6) WITH TIME ZONE").target_sql,
        "timestamptz(6)"
    );
    assert_eq!(
        map_type(SqlServer, Postgres, "datetimeoffset(7)").target_sql,
        "timestamptz(6)"
    );

    // MySQL DATETIME cannot store offset -> emits DATETIME(6) (preserving PG microseconds) and warns UTC.
    let tz_my = map_type(Postgres, Mysql, "timestamptz");
    assert_eq!(tz_my.target_sql, "DATETIME(6)");
    assert!(tz_my.warnings.iter().any(|(_, d)| *d
        == WarningDetail::DateTimeTzConvertedToUtc {
            engine: DbKind::Mysql
        }));
    assert!(tz_my.warnings[0].1.to_string().contains("UTC"));

    // Verify real default fractional-second precisions per engine.
    assert_eq!(
        map_type(Postgres, Postgres, "timestamp").neutral,
        NeutralType::DateTime {
            precision: Some(6),
            with_tz: false
        }
    );
    assert_eq!(
        map_type(Postgres, Postgres, "time").neutral,
        NeutralType::Time {
            precision: Some(6),
            with_tz: false
        }
    );
    assert_eq!(
        map_type(Oracle, Postgres, "TIMESTAMP").neutral,
        NeutralType::DateTime {
            precision: Some(6),
            with_tz: false
        }
    );
    assert_eq!(
        map_type(SqlServer, Postgres, "datetime2").neutral,
        NeutralType::DateTime {
            precision: Some(7),
            with_tz: false
        }
    );
    assert_eq!(
        map_type(SqlServer, Postgres, "datetimeoffset").neutral,
        NeutralType::DateTime {
            precision: Some(7),
            with_tz: true
        }
    );
    assert_eq!(
        map_type(SqlServer, Postgres, "time").neutral,
        NeutralType::Time {
            precision: Some(7),
            with_tz: false
        }
    );
    assert_eq!(
        map_type(SqlServer, Postgres, "datetime").neutral,
        NeutralType::DateTime {
            precision: Some(3),
            with_tz: false
        }
    );
    assert_eq!(
        map_type(SqlServer, Postgres, "smalldatetime").neutral,
        NeutralType::DateTime {
            precision: Some(0),
            with_tz: false
        }
    );
    assert_eq!(
        map_type(Mysql, Postgres, "DATETIME").neutral,
        NeutralType::DateTime {
            precision: Some(0),
            with_tz: false
        }
    );
    assert_eq!(
        map_type(Mysql, Postgres, "TIME").neutral,
        NeutralType::Time {
            precision: Some(0),
            with_tz: false
        }
    );

    // SQL Server datetime2 (7) -> PG timestamp (6) emits truncation warning.
    let ss_pg = map_type(SqlServer, Postgres, "datetime2");
    assert_eq!(ss_pg.target_sql, "timestamp(6)");
    assert!(ss_pg.warnings.iter().any(|(_, d)| matches!(
        d,
        WarningDetail::DateTimePrecisionClamped { from: 7, to: 6, .. }
    ) && d.to_string().contains("truncated")));

    // TIME WITH TIME ZONE into target without offset -> warns, does not shift, preserves microseconds.
    let ttz_my = map_type(Postgres, Mysql, "timetz");
    assert_eq!(ttz_my.target_sql, "TIME(6)");
    assert!(ttz_my.warnings.iter().any(|(_, d)| *d
        == WarningDetail::TimeTzOffsetDropped {
            engine: DbKind::Mysql
        }));

    // Oracle has no standalone TIME -> warns.
    let t_ora = map_type(Postgres, Oracle, "time");
    assert_eq!(t_ora.target_sql, "VARCHAR2(32)");
    assert!(
        t_ora
            .warnings
            .iter()
            .any(|(_, d)| *d == WarningDetail::OracleNoStandaloneTime)
    );

    // Oracle DATE target warns about time component.
    let d_ora = map_type(Postgres, Oracle, "date");
    assert_eq!(d_ora.target_sql, "DATE");
    assert!(
        d_ora
            .warnings
            .iter()
            .any(|(_, d)| *d == WarningDetail::OracleDateIncludesTime)
    );
}

#[test]
fn utc_conversion_exact_rollovers_and_invalid_offsets() {
    let tz_ty = NeutralType::DateTime {
        precision: Some(6),
        with_tz: true,
    };
    let naive_ty = NeutralType::DateTime {
        precision: Some(6),
        with_tz: false,
    };

    // Mixed offsets to MySQL DATETIME must produce distinct UTC instants.
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Mysql,
            &tz_ty,
            &tz_ty,
            Cell::Text("2026-07-04 12:00:00+08:00")
        )
        .unwrap(),
        Param::Text("2026-07-04 04:00:00".into())
    );
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Mysql,
            &tz_ty,
            &tz_ty,
            Cell::Text("2026-07-04 12:00:00+00:00")
        )
        .unwrap(),
        Param::Text("2026-07-04 12:00:00".into())
    );
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Mysql,
            &tz_ty,
            &tz_ty,
            Cell::Text("2026-07-04 12:00:00-05:00")
        )
        .unwrap(),
        Param::Text("2026-07-04 17:00:00".into())
    );

    // Leap year and non-leap year backward rollovers with fraction kept.
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Mysql,
            &tz_ty,
            &naive_ty,
            Cell::Text("2024-03-01T01:00:00.123456+03:00")
        )
        .unwrap(),
        Param::Text("2024-02-29 22:00:00.123456".into())
    );
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Mysql,
            &tz_ty,
            &naive_ty,
            Cell::Text("2023-03-01T01:00:00.123456+03:00")
        )
        .unwrap(),
        Param::Text("2023-02-28 22:00:00.123456".into())
    );

    // Year rollovers both directions.
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Mysql,
            &tz_ty,
            &naive_ty,
            Cell::Text("2026-01-01 00:30:00.654321+02")
        )
        .unwrap(),
        Param::Text("2025-12-31 22:30:00.654321".into())
    );
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Mysql,
            &tz_ty,
            &naive_ty,
            Cell::Text("2025-12-31 23:30:00.987654-0230")
        )
        .unwrap(),
        Param::Text("2026-01-01 02:00:00.987654".into())
    );

    // Z offset accepted.
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Mysql,
            &tz_ty,
            &naive_ty,
            Cell::Text("2026-05-01T09:15:30.5Z")
        )
        .unwrap(),
        Param::Text("2026-05-01 09:15:30.5".into())
    );

    // Appending timestamptz into naive PostgreSQL timestamp also converts to UTC.
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Postgres,
            &tz_ty,
            &naive_ty,
            Cell::Text("2026-07-04 12:00:00+08")
        )
        .unwrap(),
        Param::Text("2026-07-04 04:00:00".into())
    );

    // Unparseable or missing offset MUST return Err.
    assert!(
        sqlgen::cell_to_param(
            DbKind::Mysql,
            &tz_ty,
            &naive_ty,
            Cell::Text("2026-07-04 12:00:00+25:00")
        )
        .is_err()
    );
    assert!(
        sqlgen::cell_to_param(
            DbKind::Mysql,
            &tz_ty,
            &naive_ty,
            Cell::Text("2026-07-04 12:00:00+12:99")
        )
        .is_err()
    );
    assert!(
        sqlgen::cell_to_param(
            DbKind::Mysql,
            &tz_ty,
            &naive_ty,
            Cell::Text("2026-07-04 12:00:00+bad")
        )
        .is_err()
    );
    assert!(
        sqlgen::cell_to_param(
            DbKind::Mysql,
            &tz_ty,
            &naive_ty,
            Cell::Text("2026-07-04 12:00:00")
        )
        .is_err()
    );

    // Naive timestamp WITHOUT time zone is NEVER shifted.
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Mysql,
            &naive_ty,
            &naive_ty,
            Cell::Text("2026-07-04 12:00:00.123456")
        )
        .unwrap(),
        Param::Text("2026-07-04 12:00:00.123456".into())
    );

    // TIME WITH TIME ZONE is NOT shifted.
    let timetz = NeutralType::Time {
        precision: Some(6),
        with_tz: true,
    };
    let time_naive = NeutralType::Time {
        precision: Some(6),
        with_tz: false,
    };
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Mysql,
            &timetz,
            &time_naive,
            Cell::Text("12:00:00+08:00")
        )
        .unwrap(),
        Param::Text("12:00:00".into())
    );

    // Sub-minute offset (e.g. PostgreSQL historical LMT) converts to UTC with +00:00.
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Postgres,
            &tz_ty,
            &tz_ty,
            Cell::Text("1890-01-01 00:00:00+08:05:43")
        )
        .unwrap(),
        Param::Text("1889-12-31 15:54:17+00:00".into())
    );
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Mysql,
            &tz_ty,
            &naive_ty,
            Cell::Text("1890-01-01 00:00:00+08:05:43")
        )
        .unwrap(),
        Param::Text("1889-12-31 15:54:17".into())
    );

    // infinity, -infinity, and BC dates return row errors (never altered).
    for bad in [
        "infinity",
        "-infinity",
        "0044-03-15 00:00:00 BC",
        "0044-03-15 00:00:00+00:05 BC",
    ] {
        assert!(
            sqlgen::cell_to_param(DbKind::Postgres, &tz_ty, &tz_ty, Cell::Text(bad)).is_err(),
            "expected Err for {bad}"
        );
    }
    assert!(
        sqlgen::cell_to_param(
            DbKind::Postgres,
            &NeutralType::Date,
            &NeutralType::Date,
            Cell::Text("0044-03-15 BC")
        )
        .is_err()
    );

    // Naive timestamp appended into with_tz target gets deterministic +00:00.
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Postgres,
            &naive_ty,
            &tz_ty,
            Cell::Text("2026-07-04 12:00:00.123456")
        )
        .unwrap(),
        Param::Text("2026-07-04 12:00:00.123456+00:00".into())
    );
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Oracle,
            &naive_ty,
            &tz_ty,
            Cell::Text("2026-07-04 12:00:00.123456")
        )
        .unwrap(),
        Param::Text("2026-07-04 12:00:00.123456 +00:00".into())
    );

    // Truncation (never rounding) is identical across targets.
    let ts0 = NeutralType::DateTime {
        precision: Some(0),
        with_tz: false,
    };
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Postgres,
            &NeutralType::DateTime {
                precision: Some(9),
                with_tz: false
            },
            &naive_ty,
            Cell::Text("2026-07-04 12:00:00.123456999")
        )
        .unwrap(),
        Param::Text("2026-07-04 12:00:00.123456".into())
    );
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Mysql,
            &naive_ty,
            &ts0,
            Cell::Text("2026-07-04 12:00:00.999999")
        )
        .unwrap(),
        Param::Text("2026-07-04 12:00:00".into())
    );

    // Append narrowing warns on default-precision drop and naive->tz assumption.
    let src_naive_6 = TableStructure {
        columns: vec![col("ts", "timestamp", true, false)],
        ..Default::default()
    };
    let tgt_tz = TableStructure {
        columns: vec![col("ts", "timestamptz", true, false)],
        ..Default::default()
    };
    let p_naive_tz = plan_table_copy(
        &TableCopySpec {
            source_engine: DbKind::Postgres,
            source: TableRef::new(None, "s"),
            target_engine: DbKind::Postgres,
            target: TableRef::new(None, "t"),
            mode: CopyMode::Append,
            columns: None,
            where_clause: None,
        },
        &src_naive_6,
        Some(&tgt_tz),
    )
    .unwrap();
    assert!(p_naive_tz.warnings.iter().any(|w| w.detail
        == WarningDetail::DateTimeNaiveAssumedUtc {
            engine: DbKind::Postgres
        }));

    let tgt_my_0 = TableStructure {
        columns: vec![col("ts", "DATETIME", true, false)],
        ..Default::default()
    };
    let p_prec = plan_table_copy(
        &TableCopySpec {
            source_engine: DbKind::Postgres,
            source: TableRef::new(None, "s"),
            target_engine: DbKind::Mysql,
            target: TableRef::new(None, "t"),
            mode: CopyMode::Append,
            columns: None,
            where_clause: None,
        },
        &src_naive_6,
        Some(&tgt_my_0),
    )
    .unwrap();
    assert!(p_prec.warnings.iter().any(|w| matches!(
        w.detail,
        WarningDetail::AppendNarrowing {
            reason: NarrowingReason::FractionalPrecision,
            ..
        }
    ) && w.to_string().contains("truncated")));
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
fn case_folding_for_oracle_and_postgres_create_mode() {
    // PG -> Oracle folds ordinary lowercase identifiers to UPPERCASE, keeps quoted ones.
    assert_eq!(
        fold_ident_for_target(DbKind::Postgres, DbKind::Oracle, "user_id"),
        "USER_ID"
    );
    assert_eq!(
        fold_ident_for_target(DbKind::Postgres, DbKind::Oracle, "MixedCase"),
        "MixedCase"
    );
    assert_eq!(
        fold_ident_for_target(DbKind::Postgres, DbKind::Oracle, "first name"),
        "first name"
    );

    // Oracle -> PG folds ordinary uppercase identifiers to lowercase, keeps quoted ones.
    assert_eq!(
        fold_ident_for_target(DbKind::Oracle, DbKind::Postgres, "USER_ID"),
        "user_id"
    );
    assert_eq!(
        fold_ident_for_target(DbKind::Oracle, DbKind::Postgres, "MixedCase"),
        "MixedCase"
    );
    assert_eq!(
        fold_ident_for_target(DbKind::Oracle, DbKind::Postgres, "COL$1"),
        "col$1"
    );

    // Full plan reflects folded target names and PK.
    let s = TableStructure {
        columns: vec![
            col("ID", "NUMBER(19)", false, true),
            col("USER_NAME", "VARCHAR2(50 CHAR)", true, false),
            col("MixedCol", "VARCHAR2(20 CHAR)", true, false),
        ],
        ..Default::default()
    };
    let plan = plan_table_copy(
        &TableCopySpec {
            source_engine: DbKind::Oracle,
            source: TableRef::new(Some("HR".into()), "USERS"),
            target_engine: DbKind::Postgres,
            target: TableRef::new(Some("public".into()), "USERS"),
            mode: CopyMode::CreateNew,
            columns: None,
            where_clause: None,
        },
        &s,
        None,
    )
    .unwrap();
    assert_eq!(plan.target.table, "users");
    assert_eq!(plan.columns[0].target_name, "id");
    assert_eq!(plan.columns[1].target_name, "user_name");
    assert_eq!(plan.columns[2].target_name, "MixedCol");
    assert_eq!(plan.primary_key, vec!["id".to_string()]);
    let ddl = plan.create_table_sql.unwrap();
    assert!(ddl.contains("CREATE TABLE \"public\".\"users\""));
    assert!(ddl.contains("\"id\" numeric(19,0) NOT NULL"));
    assert!(ddl.contains("PRIMARY KEY (\"id\")"));

    // Collision after folding is an error.
    let collide = TableStructure {
        columns: vec![
            col("id", "integer", false, true),
            col("ID", "integer", true, false),
        ],
        ..Default::default()
    };
    let err = plan_table_copy(
        &TableCopySpec {
            source_engine: DbKind::Mysql,
            source: TableRef::new(None, "t"),
            target_engine: DbKind::Oracle,
            target: TableRef::new(None, "t"),
            mode: CopyMode::CreateNew,
            columns: None,
            where_clause: None,
        },
        &collide,
        None,
    )
    .unwrap_err();
    assert!(err.contains("collision"), "{err}");
}

#[test]
fn whole_numbers_warn_only_when_the_target_number_has_too_few_digits() {
    let warns = |src: &str, dst: &str| {
        let (s, d) = (map_type(DbKind::Mysql, DbKind::Postgres, src), dst);
        let to = map_type(DbKind::Postgres, DbKind::Postgres, d);
        !super::types::narrowing_warnings(src, d, DbKind::Postgres, &s.neutral, &to.neutral)
            .is_empty()
    };
    assert!(!warns("bigint unsigned", "numeric(20,0)"));
    assert!(warns("bigint unsigned", "numeric(19,0)"));
    assert!(!warns("int", "numeric(12,2)"));
    assert!(warns("int", "numeric(11,2)"));
}

#[test]
fn append_mode_matches_target_checks_narrowing_not_null_and_generated() {
    let src = TableStructure {
        columns: vec![
            col("id", "bigint", false, true),
            col("note", "varchar(200)", true, false),
            col("ts", "timestamptz", true, false),
            col("missing", "text", true, false),
        ],
        ..Default::default()
    };
    let tgt = TableStructure {
        columns: vec![
            StructColumn {
                auto_increment: true,
                ..col("ID", "integer", false, true)
            },
            col("note", "varchar(50)", true, false),
            col("ts", "timestamp", true, false),
            col("required_col", "text", false, false),
            StructColumn {
                extra: Some("VIRTUAL GENERATED".into()),
                ..col("gen_col", "text", true, false)
            },
        ],
        ..Default::default()
    };

    // Missing target_structure is rejected.
    assert!(
        plan_table_copy(
            &TableCopySpec {
                source_engine: DbKind::Postgres,
                source: TableRef::new(None, "s"),
                target_engine: DbKind::Postgres,
                target: TableRef::new(None, "t"),
                mode: CopyMode::Append,
                columns: None,
                where_clause: None,
            },
            &src,
            None,
        )
        .is_err()
    );

    // Unmapped source column is rejected unless excluded.
    let err = plan_table_copy(
        &TableCopySpec {
            source_engine: DbKind::Postgres,
            source: TableRef::new(None, "s"),
            target_engine: DbKind::Postgres,
            target: TableRef::new(None, "t"),
            mode: CopyMode::Append,
            columns: None,
            where_clause: None,
        },
        &src,
        Some(&tgt),
    )
    .unwrap_err();
    assert!(err.contains("missing"), "{err}");

    // Excluding "missing" succeeds and emits narrowing, generated, UTC, and NOT NULL warnings.
    let plan = plan_table_copy(
        &TableCopySpec {
            source_engine: DbKind::Postgres,
            source: TableRef::new(None, "s"),
            target_engine: DbKind::Postgres,
            target: TableRef::new(None, "t"),
            mode: CopyMode::Append,
            columns: Some(vec!["id".into(), "note".into(), "ts".into()]),
            where_clause: None,
        },
        &src,
        Some(&tgt),
    )
    .unwrap();
    assert_eq!(plan.columns[0].target_name, "ID");
    assert_eq!(plan.columns[0].target_type, "integer");
    assert!(plan.warnings.iter().any(|w| matches!(
        w.detail,
        WarningDetail::AppendNarrowing {
            reason: NarrowingReason::IntegerRange,
            ..
        }
    )));
    assert!(plan.warnings.iter().any(|w| matches!(
        w.detail,
        WarningDetail::AppendNarrowing {
            reason: NarrowingReason::TextLength,
            ..
        }
    )));
    assert!(
        plan.warnings
            .iter()
            .any(|w| matches!(w.detail, WarningDetail::DateTimeTzConvertedToUtc { .. }))
    );
    assert!(plan.warnings.iter().any(|w| matches!(
        w.detail,
        WarningDetail::AppendTargetGenerated {
            is_identity: true,
            ..
        }
    )));
    assert!(plan.warnings.iter().any(|w| {
        w.column.as_deref() == Some("required_col")
            && w.detail == WarningDetail::AppendTargetNotNullUnmapped
    }));

    // Ambiguous case-insensitive target match is an error.
    let ambig_tgt = TableStructure {
        columns: vec![
            col("id", "integer", false, true),
            col("ID", "integer", false, false),
        ],
        ..Default::default()
    };
    let ambig_src = TableStructure {
        columns: vec![col("Id", "integer", false, true)],
        ..Default::default()
    };
    let err = plan_table_copy(
        &TableCopySpec {
            source_engine: DbKind::Mysql,
            source: TableRef::new(None, "s"),
            target_engine: DbKind::Postgres,
            target: TableRef::new(None, "t"),
            mode: CopyMode::Append,
            columns: None,
            where_clause: None,
        },
        &ambig_src,
        Some(&ambig_tgt),
    )
    .unwrap_err();
    assert!(err.contains("multiple columns"), "{err}");
}

#[test]
fn structure_cap_truncation_is_detected() {
    let ok = TableStructure {
        columns: vec![col("id", "integer", false, true)],
        ..Default::default()
    };
    assert!(check_structure_not_truncated("t", &ok, 2).is_ok());

    let cut_cols = TableStructure {
        columns: vec![
            col("a", "integer", false, true),
            col("b", "integer", true, false),
        ],
        ..Default::default()
    };
    assert!(
        check_structure_not_truncated("t", &cut_cols, 2)
            .unwrap_err()
            .contains("columns")
    );

    let cut_idx = TableStructure {
        columns: vec![col("a", "integer", false, true)],
        indexes: vec![StructIndex {
            name: "i".into(),
            columns: vec!["a".into(), "b".into()],
            unique: false,
            primary: false,
            kind: String::new(),
        }],
        ..Default::default()
    };
    assert!(
        check_structure_not_truncated("t", &cut_idx, 2)
            .unwrap_err()
            .contains("index key columns")
    );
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

    let plan = plan_table_copy(&spec, &structure, None).unwrap();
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
    assert!(plan.warnings.iter().any(|w| {
        w.kind == WarningKind::UnknownTypeFallback && w.column.as_deref() == Some("weird")
    }));
    assert_eq!(
        plan.not_copied,
        vec![
            NotCopiedItem {
                kind: NotCopiedKind::Defaults,
                count: 1
            },
            NotCopiedItem {
                kind: NotCopiedKind::NonPrimaryIndexes,
                count: 1
            },
            NotCopiedItem {
                kind: NotCopiedKind::ForeignKeys,
                count: 1
            },
            NotCopiedItem {
                kind: NotCopiedKind::Identity,
                count: 1
            },
        ]
    );
    assert!(plan.not_copied[0].to_string().contains("defaults (1)"));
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
    let plan = plan_table_copy(&spec, &structure, None).unwrap();
    assert!(plan.primary_key.is_empty());
    assert!(
        plan.warnings
            .iter()
            .any(|w| w.detail == WarningDetail::PrimaryKeyOmittedSubset)
    );
    assert!(!plan.create_table_sql.unwrap().contains("PRIMARY KEY"));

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
    let lob_plan = plan_table_copy(&lob_spec, &lob_struct, None).unwrap();
    assert!(lob_plan.primary_key.is_empty());
    assert!(
        lob_plan
            .warnings
            .iter()
            .any(|w| matches!(w.detail, WarningDetail::PrimaryKeyLobUnsupported { .. }))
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

    let bin = NeutralType::Binary {
        max_len: None,
        fixed: false,
    };
    assert_eq!(
        sqlgen::cell_to_param(DbKind::Postgres, &bin, &bin, Cell::Text("hello")).unwrap(),
        Param::Bytes(b"hello".to_vec())
    );
    assert_eq!(
        sqlgen::cell_to_param(DbKind::Postgres, &bin, &bin, Cell::Bytes(&[0x00, 0xff])).unwrap(),
        Param::Bytes(vec![0x00, 0xff])
    );

    let txt = NeutralType::Text {
        max_len: None,
        fixed: false,
    };
    assert_eq!(
        sqlgen::cell_to_param(DbKind::Postgres, &txt, &txt, Cell::Null).unwrap(),
        Param::Null
    );
    assert_eq!(
        sqlgen::cell_to_param(DbKind::Postgres, &txt, &txt, Cell::Text("")).unwrap(),
        Param::Text(String::new())
    );

    let dec = NeutralType::Decimal {
        precision: Some(38),
        scale: Some(12),
    };
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Postgres,
            &dec,
            &dec,
            Cell::Text("12345678901234567890123456.123456789012")
        )
        .unwrap(),
        Param::Text("12345678901234567890123456.123456789012".into())
    );
    let u64t = NeutralType::BigInt { unsigned: true };
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Postgres,
            &u64t,
            &u64t,
            Cell::Text("18446744073709551615")
        )
        .unwrap(),
        Param::Text("18446744073709551615".into())
    );

    let tstz = NeutralType::DateTime {
        precision: Some(6),
        with_tz: true,
    };
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::Oracle,
            &tstz,
            &tstz,
            Cell::Text("2026-11-15T08:30:01.123456+02:00")
        )
        .unwrap(),
        Param::Text("2026-11-15 08:30:01.123456 +02:00".into())
    );
    let ts7 = NeutralType::DateTime {
        precision: Some(7),
        with_tz: false,
    };
    assert_eq!(
        sqlgen::cell_to_param(
            DbKind::SqlServer,
            &ts7,
            &ts7,
            Cell::Text("2026-11-15T08:30:01.123456789")
        )
        .unwrap(),
        Param::Text("2026-11-15 08:30:01.1234567".into())
    );
}

// ---- SQLite -> SQLite end-to-end tests ----

#[tokio::test]
async fn sqlite_same_file_is_rejected_before_creating_target() {
    let path = temp_sqlite("same-file");
    let src = db_sqlite::SqliteDriver::connect(&path, false)
        .await
        .unwrap();
    let dst = db_sqlite::SqliteDriver::connect(&path, false)
        .await
        .unwrap();
    exec_sql(&src, "CREATE TABLE orig (id INTEGER PRIMARY KEY, v TEXT)").await;
    exec_sql(&src, "INSERT INTO orig VALUES (1, 'a'), (2, 'b')").await;

    let spec = TableCopySpec {
        source_engine: DbKind::Sqlite,
        source: TableRef::new(None, "orig"),
        target_engine: DbKind::Sqlite,
        target: TableRef::new(None, "copy_same"),
        mode: CopyMode::CreateNew,
        columns: None,
        where_clause: None,
    };
    let plan = inspect_and_plan(&src, None, &spec).await.unwrap();
    let gated = GatedTarget::after_production_gate(&plan);
    let rep = copy_table(
        &src,
        &dst,
        &plan,
        &gated,
        &CopyOptions::default(),
        &new_cancel(),
        |_| {},
    )
    .await;
    assert!(!rep.ok());
    assert!(!rep.table_created);
    assert!(rep.fatal.unwrap().contains("same SQLite file"));
    let tables = read_all(
        &src,
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'copy_same'",
    )
    .await;
    assert!(tables.is_empty(), "target table must not be created");
    remove_temp_sqlite(&path);
}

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
            Param::Text(String::new()),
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
    let plan = inspect_and_plan(&src, None, &spec).await.unwrap();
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
    assert_eq!(
        cell_text(&rows[0][0]).as_deref(),
        Some(i64::MIN.to_string().as_str())
    );
    assert_eq!(cell_text(&rows[0][1]).as_deref(), Some("0.0001"));
    assert_eq!(cell_text(&rows[0][2]).as_deref(), Some("0.0000000001"));
    assert_eq!(rows[0][3], None);
    assert_eq!(rows[0][4].as_deref(), Some(&[][..]));
    assert_eq!(cell_text(&rows[1][0]).as_deref(), Some("1"));
    assert_eq!(cell_text(&rows[1][1]).as_deref(), Some(big_dec));
    assert_eq!(cell_text(&rows[1][2]).as_deref(), Some(exact_dec));
    assert_eq!(cell_text(&rows[1][3]).as_deref(), Some(""));
    assert_eq!(rows[1][4].as_deref(), Some(raw_bin.as_slice()));
    assert_eq!(cell_text(&rows[1][5]).as_deref(), Some(ts));
    assert_eq!(cell_text(&rows[2][0]).as_deref(), Some(big_int.as_str()));
    assert_eq!(rows[2][1], None);
    assert_eq!(rows[2][2], None);
    assert_eq!(cell_text(&rows[2][3]).as_deref(), Some(emoji));
    assert_eq!(rows[2][4].as_deref(), Some(utf8_bin.as_slice()));
    assert_eq!(rows[2][5], None);

    // Append mode now inspects target structure.
    let append_spec = TableCopySpec {
        source_engine: DbKind::Sqlite,
        source: TableRef::new(None, "items"),
        target_engine: DbKind::Sqlite,
        target: TableRef::new(None, "items_copy"),
        mode: CopyMode::Append,
        columns: Some(vec!["id".into(), "txt".into()]),
        where_clause: Some("id = 1".into()),
    };
    let append_plan = inspect_and_plan(&src, Some(&dst), &append_spec)
        .await
        .unwrap();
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

    let spec = TableCopySpec {
        source_engine: DbKind::Sqlite,
        source: TableRef::new(None, "nums"),
        target_engine: DbKind::Sqlite,
        target: TableRef::new(None, "nums_pb"),
        mode: CopyMode::CreateNew,
        columns: None,
        where_clause: None,
    };
    let plan = inspect_and_plan(&src, None, &spec).await.unwrap();
    let gated = GatedTarget::after_production_gate(&plan);
    let cancel = new_cancel();
    let cancel_cb = cancel.clone();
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
    let actual: u64 = cell_text(&read_all(&dst, "SELECT COUNT(*) FROM nums_pb").await[0][0])
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(rep.rows_committed, actual);
    assert!(rep.table_created);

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
    let append_plan = inspect_and_plan(
        &src,
        Some(&dst),
        &TableCopySpec {
            source_engine: DbKind::Sqlite,
            source: TableRef::new(None, "nums"),
            target_engine: DbKind::Sqlite,
            target: TableRef::new(None, "nums_single"),
            mode: CopyMode::Append,
            columns: None,
            where_clause: None,
        },
    )
    .await
    .unwrap();
    let append_gated = GatedTarget::after_production_gate(&append_plan);
    let rep_single = copy_table(
        &src,
        &dst,
        &append_plan,
        &append_gated,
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
    assert_eq!(
        read_all(&dst, "SELECT COUNT(*) FROM nums_single").await[0][0],
        Some(b"1".to_vec())
    );

    remove_temp_sqlite(&src_path);
    remove_temp_sqlite(&dst_path);
}

#[tokio::test]
async fn cancel_reports_cancelled_even_when_driver_ends_with_failed() {
    struct FailOnCancelSource {
        cancel: Arc<Cancel>,
    }
    impl Driver for FailOnCancelSource {
        fn kind(&self) -> &'static str {
            "fail-on-cancel"
        }
        fn query(&self, _sql: String, _opts: QueryOptions) -> QueryHandle {
            let (sink, handle) = channel(2, Arc::new(MockCtl));
            let cancel = self.cancel.clone();
            tokio::spawn(async move {
                let _ = sink
                    .send(QueryEvent::Columns(vec![ColumnMeta {
                        name: "id".into(),
                        type_name: "integer".into(),
                        nullable: Some(false),
                        origin: None,
                    }]))
                    .await;
                cancel.cancel();
                let _ = sink
                    .send(QueryEvent::Finished(Outcome::Failed(DbError::new(
                        db_core::ErrorKind::Query,
                        "ORA-01013: user requested cancel of current operation",
                    ))))
                    .await;
            });
            handle
        }
        fn kill_session(&self, _: u64) -> QueryHandle {
            db_core::finished(Outcome::Done { rows: 0 })
        }
    }

    let cancel = new_cancel();
    let src = FailOnCancelSource {
        cancel: cancel.clone(),
    };
    let dst = SlowTarget {
        produced: Arc::new(AtomicUsize::new(0)),
        consumed: Arc::new(AtomicUsize::new(0)),
        max_ahead: Arc::new(AtomicUsize::new(0)),
        delay: Duration::ZERO,
    };
    let s = TableStructure {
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
        &s,
        Some(&s),
    )
    .unwrap();
    let gated = GatedTarget::after_production_gate(&plan);
    let rep = copy_table(
        &src,
        &dst,
        &plan,
        &gated,
        &CopyOptions::default(),
        &cancel,
        |_| {},
    )
    .await;
    assert!(rep.cancelled);
    assert!(
        rep.fatal.is_none(),
        "expected no fatal, got {:?}",
        rep.fatal
    );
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
        None,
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
        None,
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
        None,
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
        None,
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
        Some(&structure),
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
    exec_sql(&mysql, &format!("DROP TABLE IF EXISTS `{my_db}`.`{tbl}`")).await;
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
        None,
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
    exec_sql(&mysql, &format!("DROP TABLE IF EXISTS `{my_db}`.`{tbl}`")).await;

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
                ts timestamp(6) without time zone,
                tstz timestamptz(6)
            )"
        ),
    )
    .await;
    exec_params(
        &pg,
        &format!("INSERT INTO \"{pg_schema}\".\"{tbl}\" VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)"),
        vec![
            Param::Text("9007199254740993".into()),
            Param::Text("-98765432109876543210.123456".into()),
            Param::Text("true".into()),
            Param::Text("café 🚀".into()),
            Param::Bytes(vec![0x00, 0x7f, 0x80, 0xff]),
            Param::Text("550e8400-e29b-41d4-a716-446655440000".into()),
            Param::Text("{\"a\":[1,2]}".into()),
            Param::Text("2026-07-04 12:34:56.654321".into()),
            // 12:00+08:00 == 04:00:00 UTC.
            Param::Text("2026-07-04 12:00:00.123456+08:00".into()),
        ],
    )
    .await;
    exec_params(
        &pg,
        &format!("INSERT INTO \"{pg_schema}\".\"{tbl}\" VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)"),
        vec![
            Param::Text("2".into()),
            Param::Null,
            Param::Text("false".into()),
            Param::Text(String::new()),
            Param::Bytes(vec![]),
            Param::Null,
            Param::Null,
            Param::Null,
            // 12:00-05:00 == 17:00:00 UTC.
            Param::Text("2026-07-04 12:00:00.654321-05:00".into()),
        ],
    )
    .await;

    let plan = inspect_and_plan(
        &pg,
        None,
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
    assert!(plan.warnings.iter().any(|w| {
        w.column.as_deref() == Some("tstz")
            && w.detail
                == WarningDetail::DateTimeTzConvertedToUtc {
                    engine: DbKind::Mysql,
                }
    }));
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
            "SELECT id, dec_col, flag, txt, bin_col, uid, js, ts, tstz FROM `{my_db}`.`{tbl}` ORDER BY id"
        ),
    )
    .await;
    assert_eq!(rows.len(), 2);
    assert_eq!(cell_text(&rows[0][0]).as_deref(), Some("2"));
    assert_eq!(rows[0][1], None);
    assert_eq!(cell_text(&rows[0][3]).as_deref(), Some(""));
    assert_eq!(rows[0][4].as_deref(), Some(&[][..]));
    assert_eq!(
        cell_text(&rows[0][8]).as_deref(),
        Some("2026-07-04 17:00:00.654321")
    );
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
    assert_eq!(
        cell_text(&rows[1][8]).as_deref(),
        Some("2026-07-04 04:00:00.123456")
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
    exec_sql(&ora, &format!("BEGIN EXECUTE IMMEDIATE 'DROP TABLE \"{schema}\".\"{tbl}\"'; EXCEPTION WHEN OTHERS THEN NULL; END;")).await;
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
            // 14:15:16 +02:00 == 12:15:16 UTC.
            Param::Text("2026-03-10 14:15:16.123456 +02:00".into()),
        ],
    )
    .await;
    exec_params(
        &ora,
        &format!(
            "INSERT INTO \"{schema}\".\"{tbl}\" VALUES (?, ?, ?, ?, TO_DATE(?, 'YYYY-MM-DD HH24:MI:SS'), TO_TIMESTAMP_TZ(?, 'YYYY-MM-DD HH24:MI:SS.FF6 TZH:TZM'))"
        ),
        vec![
            Param::Text("2".into()),
            Param::Text("0.000001".into()),
            Param::Text("offset2".into()),
            Param::Bytes(vec![0x01, 0x02]),
            Param::Text("2026-03-10 08:00:00".into()),
            // 14:15:16 -05:30 == 19:45:16 UTC.
            Param::Text("2026-03-10 14:15:16.654321 -05:30".into()),
        ],
    )
    .await;

    let plan = inspect_and_plan(
        &ora,
        None,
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
    // Oracle uppercase column names fold to lowercase unquoted PG names.
    assert_eq!(plan.columns[0].target_name, "id");
    assert_eq!(plan.columns[5].target_name, "tstz");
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
    assert_eq!(rep.rows_committed, 2);

    // Query WITHOUT quotes to prove case folding worked!
    let rows = read_all(
        &pg,
        &format!(
            "SELECT id, dec_col, txt, bin_col, dt, tstz AT TIME ZONE 'UTC' FROM \"{pg_schema}\".\"{pg_tbl}\" ORDER BY id"
        ),
    )
    .await;
    assert_eq!(rows.len(), 2);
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
    assert!(
        cell_text(&rows[0][5])
            .unwrap()
            .starts_with("2026-03-10 12:15:16.123456"),
        "got {:?}",
        cell_text(&rows[0][5])
    );
    assert_eq!(cell_text(&rows[1][0]).as_deref(), Some("2"));
    assert!(
        cell_text(&rows[1][5])
            .unwrap()
            .starts_with("2026-03-10 19:45:16.654321"),
        "got {:?}",
        cell_text(&rows[1][5])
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
    exec_sql(&ms, &format!("DROP TABLE IF EXISTS \"dbo\".\"{tbl}\"")).await;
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
        None,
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
    exec_sql(&mysql, &format!("DROP TABLE IF EXISTS `{my_db}`.`{tbl}`")).await;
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
        None,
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

// ---- MySQL FLOAT source ----

#[test]
fn mysql_float_is_read_with_every_digit() {
    let cols = [
        ("f".to_string(), NeutralType::Float32),
        ("d".to_string(), NeutralType::Float64),
    ];
    assert_eq!(
        sqlgen::select_sql(DbKind::Mysql, Some("s"), "t", &cols, None),
        "SELECT (`f` + 0E0) AS `f`, `d` FROM `s`.`t`"
    );
    assert_eq!(
        sqlgen::select_sql(DbKind::Postgres, Some("s"), "t", &cols, None),
        "SELECT \"f\", \"d\" FROM \"s\".\"t\""
    );
}

// ---- Systematic extreme-value live tests (each source -> MySQL AND PostgreSQL) ----

fn has_column_warning(plan: &TableCopyPlan, col_name: &str) -> bool {
    plan.warnings.iter().any(|w| {
        w.column
            .as_deref()
            .is_some_and(|c| c.eq_ignore_ascii_case(col_name))
    })
}

fn values_equal(ty: &NeutralType, src: &Option<Vec<u8>>, dst: &Option<Vec<u8>>) -> bool {
    match (src, dst) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            if a == b {
                return true;
            }
            match ty {
                NeutralType::Binary { .. } => false,
                NeutralType::Bool => {
                    let norm = |x: &[u8]| match std::str::from_utf8(x)
                        .ok()?
                        .trim()
                        .to_ascii_lowercase()
                        .as_str()
                    {
                        "1" | "t" | "true" => Some(true),
                        "0" | "f" | "false" => Some(false),
                        _ => None,
                    };
                    norm(a).is_some() && norm(a) == norm(b)
                }
                NeutralType::Float32 => {
                    let sa = std::str::from_utf8(a)
                        .ok()
                        .and_then(|s| s.parse::<f32>().ok());
                    let sb = std::str::from_utf8(b)
                        .ok()
                        .and_then(|s| s.parse::<f32>().ok());
                    matches!((sa, sb), (Some(x), Some(y)) if x.to_bits() == y.to_bits())
                }
                NeutralType::Float64 => {
                    let sa = std::str::from_utf8(a)
                        .ok()
                        .and_then(|s| s.parse::<f64>().ok());
                    let sb = std::str::from_utf8(b)
                        .ok()
                        .and_then(|s| s.parse::<f64>().ok());
                    matches!((sa, sb), (Some(x), Some(y)) if x.to_bits() == y.to_bits())
                }
                NeutralType::Uuid => {
                    let (Ok(sa), Ok(sb)) = (std::str::from_utf8(a), std::str::from_utf8(b)) else {
                        return false;
                    };
                    sa.eq_ignore_ascii_case(sb)
                }
                NeutralType::Json => {
                    let (Ok(sa), Ok(sb)) = (std::str::from_utf8(a), std::str::from_utf8(b)) else {
                        return false;
                    };
                    serde_json::from_str::<serde_json::Value>(sa).ok()
                        == serde_json::from_str::<serde_json::Value>(sb).ok()
                }
                NeutralType::DateTime { with_tz: true, .. } => {
                    // Compare exact UTC instants with fractional digits verbatim.
                    let utc_key = |x: &[u8]| -> Option<String> {
                        let s = std::str::from_utf8(x).ok()?;
                        let tz_ty = NeutralType::DateTime {
                            precision: Some(9),
                            with_tz: true,
                        };
                        let naive_ty = NeutralType::DateTime {
                            precision: Some(9),
                            with_tz: false,
                        };
                        match sqlgen::cell_to_param(
                            DbKind::Sqlite,
                            &tz_ty,
                            &naive_ty,
                            Cell::Text(s),
                        )
                        .ok()?
                        {
                            Param::Text(u) => {
                                let (base, frac) = u.split_once('.').unwrap_or((&u, ""));
                                let frac = frac.trim_end_matches('0');
                                Some(if frac.is_empty() {
                                    base.to_string()
                                } else {
                                    format!("{base}.{frac}")
                                })
                            }
                            _ => None,
                        }
                    };
                    utc_key(a).is_some() && utc_key(a) == utc_key(b)
                }
                NeutralType::DateTime { .. } | NeutralType::Time { .. } => {
                    // Normalize T vs space and trailing fractional zeros only.
                    let norm_dt = |x: &[u8]| -> Option<String> {
                        let s = std::str::from_utf8(x).ok()?.trim().replace('T', " ");
                        let (base, frac_and_tz) = s.split_once('.').unwrap_or((&s, ""));
                        if frac_and_tz.is_empty() {
                            return Some(base.to_string());
                        }
                        let end = frac_and_tz
                            .find(|c: char| !c.is_ascii_digit())
                            .unwrap_or(frac_and_tz.len());
                        let frac = frac_and_tz[..end].trim_end_matches('0');
                        let tz = &frac_and_tz[end..];
                        let tz = match tz {
                            "+00" | "+00:00" | "Z" => "",
                            other => other,
                        };
                        if frac.is_empty() {
                            Some(format!("{base}{tz}"))
                        } else {
                            Some(format!("{base}.{frac}{tz}"))
                        }
                    };
                    norm_dt(a) == norm_dt(b)
                }
                NeutralType::Decimal { .. } => {
                    // Exact string equality after normalizing trailing zeros after decimal point only.
                    let norm_dec = |x: &[u8]| -> Option<String> {
                        let s = std::str::from_utf8(x).ok()?.trim();
                        if let Some((i, f)) = s.split_once('.') {
                            let f = f.trim_end_matches('0');
                            if f.is_empty() {
                                Some(i.to_string())
                            } else {
                                Some(format!("{i}.{f}"))
                            }
                        } else {
                            Some(s.to_string())
                        }
                    };
                    norm_dec(a) == norm_dec(b)
                }
                _ => false,
            }
        }
        _ => false,
    }
}

async fn verify_extreme_copy(
    label: &str,
    src: &DriverHandle,
    src_engine: DbKind,
    src_schema: &str,
    src_table: &str,
    dst: &DriverHandle,
    dst_engine: DbKind,
    dst_schema: &str,
    dst_table: &str,
    pk_col_src: &str,
) {
    let plan = inspect_and_plan(
        src,
        None,
        &TableCopySpec {
            source_engine: src_engine,
            source: TableRef::new(Some(src_schema.to_string()), src_table),
            target_engine: dst_engine,
            target: TableRef::new(Some(dst_schema.to_string()), dst_table),
            mode: CopyMode::CreateNew,
            columns: None,
            where_clause: None,
        },
    )
    .await
    .unwrap_or_else(|e| panic!("{label}: plan failed: {e:?}"));
    // The plan may fold the name (Oracle: upper case).
    let dst_table = plan.target.table.as_str();
    let drop_dst = match dst_engine {
        DbKind::Mysql => format!("DROP TABLE IF EXISTS `{dst_schema}`.`{dst_table}`"),
        DbKind::Oracle => format!(
            "BEGIN EXECUTE IMMEDIATE 'DROP TABLE \"{dst_schema}\".\"{dst_table}\" PURGE'; \
             EXCEPTION WHEN OTHERS THEN IF SQLCODE != -942 THEN RAISE; END IF; END;"
        ),
        _ => format!("DROP TABLE IF EXISTS \"{dst_schema}\".\"{dst_table}\""),
    };
    exec_sql(dst, &drop_dst).await;
    let gated = GatedTarget::after_production_gate(&plan);
    let rep = copy_table(
        src,
        dst,
        &plan,
        &gated,
        &CopyOptions::default(),
        &new_cancel(),
        |_| {},
    )
    .await;
    assert!(
        rep.ok(),
        "{label}: copy failed: {:?}\nDDL:\n{}\nwarnings: {:?}",
        rep.fatal,
        plan.create_table_sql.as_deref().unwrap_or(""),
        plan.warnings
    );

    let src_select = format!(
        "{} ORDER BY {}",
        plan.select_sql,
        crate::data_io::import::sqlgen::quote_ident(src_engine, pk_col_src)
    );
    let dst_pk = plan
        .columns
        .iter()
        .find(|c| c.source_name == pk_col_src)
        .unwrap()
        .target_name
        .clone();
    let dst_cols: Vec<_> = plan
        .columns
        .iter()
        .map(|c| (c.target_name.clone(), c.target_neutral.clone()))
        .collect();
    let dst_select = format!(
        "{} ORDER BY {}",
        sqlgen::select_sql(
            dst_engine,
            Some(&plan.target.schema.clone().unwrap_or_default()),
            &plan.target.table,
            &dst_cols,
            None,
        ),
        crate::data_io::import::sqlgen::quote_ident(dst_engine, &dst_pk)
    );

    let src_rows = read_all(src, &src_select).await;
    let dst_rows = read_all(dst, &dst_select).await;
    assert_eq!(
        src_rows.len(),
        dst_rows.len(),
        "{label}: row count mismatch"
    );

    let mut unwarned = Vec::new();
    let mut warned_diffs = Vec::new();
    for (r_idx, (sr, dr)) in src_rows.iter().zip(dst_rows.iter()).enumerate() {
        for (c_idx, cp) in plan.columns.iter().enumerate() {
            if !values_equal(&cp.source_neutral, &sr[c_idx], &dr[c_idx]) {
                let fmt = |v: &Option<Vec<u8>>| match v {
                    None => "NULL".to_string(),
                    Some(b) => match std::str::from_utf8(b) {
                        Ok(s) => format!("{s:?}"),
                        Err(_) => format!("hex({})", hex::encode(b)),
                    },
                };
                let msg = format!(
                    "row {r_idx} col '{}' ({} -> {}): src={} dst={}",
                    cp.source_name,
                    cp.source_type,
                    cp.target_type,
                    fmt(&sr[c_idx]),
                    fmt(&dr[c_idx])
                );
                if has_column_warning(&plan, &cp.source_name) {
                    warned_diffs.push(msg);
                } else {
                    unwarned.push(msg);
                }
            }
        }
    }
    for d in &warned_diffs {
        println!("[WARNED DIFF] {label}: {d}");
    }
    exec_sql(dst, &drop_dst).await;
    assert!(
        unwarned.is_empty(),
        "{label}: unwarned differences found:\n{}",
        unwarned.join("\n")
    );
}

/// Copies the same source into Oracle and SQL Server, whichever is configured.
async fn verify_extreme_into_sidecar_engines(
    label: &str,
    src: &DriverHandle,
    src_engine: DbKind,
    src_schema: &str,
    src_table: &str,
    pk_col_src: &str,
) {
    if let Some(ora) = connect_oracle_env().await {
        let schema = env_var("ORACLE_TEST_USER").unwrap().to_ascii_uppercase();
        verify_extreme_copy(
            &format!("extreme {label}->oracle"),
            src,
            src_engine,
            src_schema,
            src_table,
            &ora,
            DbKind::Oracle,
            &schema,
            &format!("{src_table}_to_ora"),
            pk_col_src,
        )
        .await;
    }
    if let Some(ms) = connect_mssql_env().await {
        if src_engine == DbKind::Mysql {
            // DECIMAL(65,30) becomes DECIMAL(38,30): only 8 digits fit before the point,
            // and a longer value is refused, not changed.
            let t = format!("`{src_schema}`.`{src_table}`");
            exec_sql(
                src,
                &format!("UPDATE {t} SET dec_max = MOD(dec_max, 100000000)"),
            )
            .await;
        }
        verify_extreme_copy(
            &format!("extreme {label}->sqlserver"),
            src,
            src_engine,
            src_schema,
            src_table,
            &ms,
            DbKind::SqlServer,
            "dbo",
            &format!("{src_table}_to_ms"),
            pk_col_src,
        )
        .await;
    }
}

#[tokio::test]
#[ignore = "needs live MySQL and PostgreSQL servers"]
async fn live_extreme_mysql() {
    let (Some((mysql, my_db)), Some((pg, pg_schema))) =
        (connect_mysql_env().await, connect_pg_env().await)
    else {
        return;
    };
    let tbl = "locus_w_tablecopy_ext_my";
    exec_sql(&mysql, &format!("DROP TABLE IF EXISTS `{my_db}`.`{tbl}`")).await;
    exec_sql(
        &mysql,
        &format!(
            "CREATE TABLE `{my_db}`.`{tbl}` (
                id INT NOT NULL PRIMARY KEY,
                ti_s TINYINT,
                ti_u TINYINT UNSIGNED,
                si_s SMALLINT,
                si_u SMALLINT UNSIGNED,
                i_u INT UNSIGNED,
                bi_s BIGINT,
                bi_u BIGINT UNSIGNED,
                dec_max DECIMAL(65,30),
                f32_col FLOAT,
                f64_col DOUBLE,
                b_col TINYINT(1),
                txt_col VARCHAR(255),
                bin_col VARBINARY(256),
                d_col DATE,
                t_col TIME(6),
                dt_col DATETIME(6),
                js_col JSON
            ) CHARACTER SET utf8mb4"
        ),
    )
    .await;
    let all_bytes: Vec<u8> = (0u8..=255u8).collect();
    exec_params(
        &mysql,
        &format!("INSERT INTO `{my_db}`.`{tbl}` VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"),
        vec![
            Param::Text("1".into()),
            Param::Text("-128".into()),
            Param::Text("255".into()),
            Param::Text("-32768".into()),
            Param::Text("65535".into()),
            Param::Text("4294967295".into()),
            Param::Text("-9223372036854775808".into()),
            Param::Text("18446744073709551615".into()),
            Param::Text(
                "12345678901234567890123456789012345.123456789012345678901234567890".into(),
            ),
            Param::Text("1.234567".into()),
            Param::Text("1.2345678901234567e10".into()),
            Param::Text("1".into()),
            Param::Text("🚀🎉日本語café".into()),
            Param::Bytes(all_bytes),
            Param::Text("2026-12-31".into()),
            Param::Text("23:59:59.123456".into()),
            Param::Text("2026-12-31 23:59:59.654321".into()),
            Param::Text("{\"emoji\":\"🚀\",\"n\":1}".into()),
        ],
    )
    .await;
    exec_params(
        &mysql,
        &format!("INSERT INTO `{my_db}`.`{tbl}` VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"),
        vec![
            Param::Text("2".into()),
            Param::Text("127".into()),
            Param::Text("0".into()),
            Param::Text("32767".into()),
            Param::Text("0".into()),
            Param::Text("0".into()),
            Param::Text("9223372036854775807".into()),
            Param::Text("0".into()),
            Param::Text(
                "-99999999999999999999999999999999999.999999999999999999999999999999".into(),
            ),
            Param::Null,
            Param::Text("0.12345678901234566".into()),
            Param::Text("0".into()),
            Param::Text(String::new()),
            Param::Bytes(vec![]),
            Param::Null,
            Param::Null,
            Param::Null,
            Param::Null,
        ],
    )
    .await;

    verify_extreme_copy(
        "extreme mysql->mysql",
        &mysql,
        DbKind::Mysql,
        &my_db,
        tbl,
        &mysql,
        DbKind::Mysql,
        &my_db,
        "locus_w_tablecopy_ext_my_to_my",
        "id",
    )
    .await;
    verify_extreme_copy(
        "extreme mysql->postgres",
        &mysql,
        DbKind::Mysql,
        &my_db,
        tbl,
        &pg,
        DbKind::Postgres,
        &pg_schema,
        "locus_w_tablecopy_ext_my_to_pg",
        "id",
    )
    .await;
    verify_extreme_into_sidecar_engines("mysql", &mysql, DbKind::Mysql, &my_db, tbl, "id").await;
    exec_sql(&mysql, &format!("DROP TABLE IF EXISTS `{my_db}`.`{tbl}`")).await;
}

#[tokio::test]
#[ignore = "needs live PostgreSQL and MySQL servers"]
async fn live_extreme_postgres() {
    let (Some((pg, pg_schema)), Some((mysql, my_db))) =
        (connect_pg_env().await, connect_mysql_env().await)
    else {
        return;
    };
    let tbl = "locus_w_tablecopy_ext_pg";
    exec_sql(
        &pg,
        &format!("DROP TABLE IF EXISTS \"{pg_schema}\".\"{tbl}\""),
    )
    .await;
    exec_sql(
        &pg,
        &format!(
            "CREATE TABLE \"{pg_schema}\".\"{tbl}\" (
                id integer NOT NULL PRIMARY KEY,
                si smallint,
                bi bigint,
                dec_max numeric(38,10),
                f32_col real,
                f64_col double precision,
                b_col boolean,
                txt_col varchar(255),
                bin_col bytea,
                d_col date,
                t_col time,
                ts_col timestamp,
                tstz_col timestamptz,
                js_col json,
                uid_col uuid
            )"
        ),
    )
    .await;
    let all_bytes: Vec<u8> = (0u8..=255u8).collect();
    exec_params(
        &pg,
        &format!("INSERT INTO \"{pg_schema}\".\"{tbl}\" VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"),
        vec![
            Param::Text("1".into()),
            Param::Text("-32768".into()),
            Param::Text("-9223372036854775808".into()),
            Param::Text("1234567890123456789012345678.1234567891".into()),
            Param::Text("1.234567".into()),
            Param::Text("1.2345678901234567e10".into()),
            Param::Text("true".into()),
            Param::Text("🚀🎉日本語café".into()),
            Param::Bytes(all_bytes),
            Param::Text("2026-12-31".into()),
            Param::Text("23:59:59.123456".into()),
            Param::Text("2026-12-31 23:59:59.654321".into()),
            Param::Text("2026-07-04 12:00:00.123456+08:00".into()),
            Param::Text("{\"emoji\":\"🚀\",\"n\":1}".into()),
            Param::Text("550e8400-e29b-41d4-a716-446655440000".into()),
        ],
    )
    .await;
    exec_params(
        &pg,
        &format!("INSERT INTO \"{pg_schema}\".\"{tbl}\" VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"),
        vec![
            Param::Text("2".into()),
            Param::Text("32767".into()),
            Param::Text("9223372036854775807".into()),
            Param::Text("-9999999999999999999999999999.9999999999".into()),
            Param::Null,
            Param::Text("0.12345678901234566".into()),
            Param::Text("false".into()),
            Param::Text(String::new()),
            Param::Bytes(vec![]),
            Param::Null,
            Param::Null,
            Param::Null,
            Param::Text("2026-07-04 12:00:00.654321-05:00".into()),
            Param::Null,
            Param::Null,
        ],
    )
    .await;

    verify_extreme_copy(
        "extreme postgres->postgres",
        &pg,
        DbKind::Postgres,
        &pg_schema,
        tbl,
        &pg,
        DbKind::Postgres,
        &pg_schema,
        "locus_w_tablecopy_ext_pg_to_pg",
        "id",
    )
    .await;
    verify_extreme_copy(
        "extreme postgres->mysql",
        &pg,
        DbKind::Postgres,
        &pg_schema,
        tbl,
        &mysql,
        DbKind::Mysql,
        &my_db,
        "locus_w_tablecopy_ext_pg_to_my",
        "id",
    )
    .await;
    verify_extreme_into_sidecar_engines("postgres", &pg, DbKind::Postgres, &pg_schema, tbl, "id")
        .await;
    exec_sql(
        &pg,
        &format!("DROP TABLE IF EXISTS \"{pg_schema}\".\"{tbl}\""),
    )
    .await;
}

#[tokio::test]
#[ignore = "needs live Oracle, MySQL, and PostgreSQL servers"]
async fn live_extreme_oracle() {
    let (Some(ora), Some((mysql, my_db)), Some((pg, pg_schema))) = (
        connect_oracle_env().await,
        connect_mysql_env().await,
        connect_pg_env().await,
    ) else {
        return;
    };
    let schema = env_var("ORACLE_TEST_USER").unwrap().to_ascii_uppercase();
    let tbl = "LOCUS_W_TABLECOPY_EXT_ORA";
    exec_sql(&ora, &format!("BEGIN EXECUTE IMMEDIATE 'DROP TABLE \"{schema}\".\"{tbl}\"'; EXCEPTION WHEN OTHERS THEN NULL; END;")).await;
    exec_sql(
        &ora,
        &format!(
            "CREATE TABLE \"{schema}\".\"{tbl}\" (
                ID NUMBER(19) NOT NULL PRIMARY KEY,
                DEC_MAX NUMBER(38,10),
                F32_COL BINARY_FLOAT,
                F64_COL BINARY_DOUBLE,
                TXT_COL VARCHAR2(255 CHAR),
                BIN_COL RAW(256),
                D_COL DATE,
                TS9_COL TIMESTAMP(9),
                TSTZ_COL TIMESTAMP(6) WITH TIME ZONE
            )"
        ),
    )
    .await;
    let all_bytes: Vec<u8> = (0u8..=255u8).collect();
    exec_params(
        &ora,
        &format!(
            "INSERT INTO \"{schema}\".\"{tbl}\" VALUES (?,?,?,?,?,?,TO_DATE(?,'YYYY-MM-DD HH24:MI:SS'),TO_TIMESTAMP(?,'YYYY-MM-DD HH24:MI:SS.FF9'),TO_TIMESTAMP_TZ(?,'YYYY-MM-DD HH24:MI:SS.FF6 TZH:TZM'))"
        ),
        vec![
            Param::Text("1".into()),
            Param::Text("1234567890123456789012345678.1234567891".into()),
            Param::Text("1.234567".into()),
            Param::Text("1.2345678901234567e10".into()),
            Param::Text("🚀🎉日本語café".into()),
            Param::Bytes(all_bytes),
            Param::Text("2026-12-31 23:59:59".into()),
            Param::Text("2026-12-31 23:59:59.123456789".into()),
            Param::Text("2026-07-04 12:00:00.123456 +08:00".into()),
        ],
    )
    .await;
    exec_params(
        &ora,
        &format!("INSERT INTO \"{schema}\".\"{tbl}\" VALUES (?,?,?,?,?,?,?,?,?)"),
        vec![
            Param::Text("2".into()),
            Param::Null,
            Param::Null,
            Param::Null,
            Param::Null,
            Param::Null,
            Param::Null,
            Param::Null,
            Param::Null,
        ],
    )
    .await;

    verify_extreme_copy(
        "extreme oracle->mysql",
        &ora,
        DbKind::Oracle,
        &schema,
        tbl,
        &mysql,
        DbKind::Mysql,
        &my_db,
        "locus_w_tablecopy_ext_ora_to_my",
        "ID",
    )
    .await;
    verify_extreme_copy(
        "extreme oracle->postgres",
        &ora,
        DbKind::Oracle,
        &schema,
        tbl,
        &pg,
        DbKind::Postgres,
        &pg_schema,
        "locus_w_tablecopy_ext_ora_to_pg",
        "ID",
    )
    .await;
    verify_extreme_into_sidecar_engines("oracle", &ora, DbKind::Oracle, &schema, tbl, "ID").await;
    exec_sql(&ora, &format!("DROP TABLE \"{schema}\".\"{tbl}\"")).await;
}

#[tokio::test]
#[ignore = "needs live SQL Server, MySQL, and PostgreSQL servers"]
async fn live_extreme_sqlserver() {
    let (Some(ms), Some((mysql, my_db)), Some((pg, pg_schema))) = (
        connect_mssql_env().await,
        connect_mysql_env().await,
        connect_pg_env().await,
    ) else {
        return;
    };
    let tbl = "locus_w_tablecopy_ext_ms";
    exec_sql(&ms, &format!("DROP TABLE IF EXISTS \"dbo\".\"{tbl}\"")).await;
    exec_sql(
        &ms,
        &format!(
            "CREATE TABLE \"dbo\".\"{tbl}\" (
                id BIGINT NOT NULL PRIMARY KEY,
                ti TINYINT,
                si SMALLINT,
                i_col INT,
                dec_max DECIMAL(38,10),
                f32_col REAL,
                f64_col FLOAT,
                b_col BIT,
                txt_col NVARCHAR(255),
                bin_col VARBINARY(256),
                d_col DATE,
                t_col TIME,
                dt_col DATETIME,
                dt2_col DATETIME2,
                dto_col DATETIMEOFFSET,
                uid_col UNIQUEIDENTIFIER
            )"
        ),
    )
    .await;
    let all_bytes: Vec<u8> = (0u8..=255u8).collect();
    exec_params(
        &ms,
        &format!("INSERT INTO \"dbo\".\"{tbl}\" VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"),
        vec![
            Param::Text("1".into()),
            Param::Text("255".into()),
            Param::Text("-32768".into()),
            Param::Text("-2147483648".into()),
            Param::Text("1234567890123456789012345678.1234567891".into()),
            Param::Text("1.234567".into()),
            Param::Text("1.2345678901234567e10".into()),
            Param::Text("1".into()),
            Param::Text("🚀🎉日本語café".into()),
            Param::Bytes(all_bytes),
            Param::Text("2026-12-31".into()),
            Param::Text("23:59:59.1234567".into()),
            Param::Text("2026-12-31 23:59:59.123".into()),
            Param::Text("2026-12-31 23:59:59.1234567".into()),
            Param::Text("2026-07-04 12:00:00.1234567+08:00".into()),
            Param::Text("550E8400-E29B-41D4-A716-446655440000".into()),
        ],
    )
    .await;
    exec_params(
        &ms,
        &format!("INSERT INTO \"dbo\".\"{tbl}\" VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"),
        vec![
            Param::Text("2".into()),
            Param::Text("0".into()),
            Param::Text("32767".into()),
            Param::Text("2147483647".into()),
            Param::Null,
            Param::Null,
            Param::Text("0.12345678901234566".into()),
            Param::Text("0".into()),
            Param::Text(String::new()),
            Param::Bytes(vec![]),
            Param::Null,
            Param::Null,
            Param::Null,
            Param::Null,
            Param::Null,
            Param::Null,
        ],
    )
    .await;

    verify_extreme_copy(
        "extreme sqlserver->mysql",
        &ms,
        DbKind::SqlServer,
        "dbo",
        tbl,
        &mysql,
        DbKind::Mysql,
        &my_db,
        "locus_w_tablecopy_ext_ms_to_my",
        "id",
    )
    .await;
    verify_extreme_copy(
        "extreme sqlserver->postgres",
        &ms,
        DbKind::SqlServer,
        "dbo",
        tbl,
        &pg,
        DbKind::Postgres,
        &pg_schema,
        "locus_w_tablecopy_ext_ms_to_pg",
        "id",
    )
    .await;
    verify_extreme_into_sidecar_engines("sqlserver", &ms, DbKind::SqlServer, "dbo", tbl, "id")
        .await;
    exec_sql(&ms, &format!("DROP TABLE IF EXISTS \"dbo\".\"{tbl}\"")).await;
}

/// Makes a table of three rows with `setup`, and reads the server's estimate of it.
async fn check_estimate(
    d: &DriverHandle,
    engine: DbKind,
    schema: &str,
    table: &str,
    sql: [&str; 4],
) {
    let [drop, create, insert, analyse] = sql;
    let _ = d.query(drop.to_string(), Default::default()).next().await;
    exec_sql(d, create).await;
    exec_sql(d, insert).await;
    exec_sql(d, analyse).await;
    let found = estimated_rows(d, engine, schema, table).await;
    let missing = estimated_rows(d, engine, schema, "locus_w_no_such_table").await;
    exec_sql(d, drop).await;
    assert_eq!((found, missing), (Some(3), None), "{engine:?}");
}

#[tokio::test]
#[ignore = "needs live MySQL, PostgreSQL, Oracle and SQL Server servers"]
async fn live_estimated_rows() {
    let my = async {
        let Some((d, s)) = connect_mysql_env().await else {
            return;
        };
        let sql = [
            "DROP TABLE IF EXISTS locus_w_estimate",
            "CREATE TABLE locus_w_estimate (id INT PRIMARY KEY)",
            "INSERT INTO locus_w_estimate VALUES (1), (2), (3)",
            "ANALYZE TABLE locus_w_estimate",
        ];
        check_estimate(&d, DbKind::Mysql, &s, "locus_w_estimate", sql).await;
    };
    let pg = async {
        let Some((d, s)) = connect_pg_env().await else {
            return;
        };
        let sql = [
            "DROP TABLE IF EXISTS locus_w_estimate",
            "CREATE TABLE locus_w_estimate (id int PRIMARY KEY)",
            "INSERT INTO locus_w_estimate VALUES (1), (2), (3)",
            "ANALYZE locus_w_estimate",
        ];
        check_estimate(&d, DbKind::Postgres, &s, "locus_w_estimate", sql).await;
    };
    let ora = async {
        let Some(d) = connect_oracle_env().await else {
            return;
        };
        let s = env_var("ORACLE_TEST_USER").unwrap().to_ascii_uppercase();
        let sql = [
            "BEGIN EXECUTE IMMEDIATE 'DROP TABLE LOCUS_W_ESTIMATE'; EXCEPTION WHEN OTHERS THEN NULL; END;",
            "CREATE TABLE LOCUS_W_ESTIMATE (ID NUMBER PRIMARY KEY)",
            "INSERT INTO LOCUS_W_ESTIMATE SELECT LEVEL FROM DUAL CONNECT BY LEVEL <= 3",
            "BEGIN DBMS_STATS.GATHER_TABLE_STATS(USER, 'LOCUS_W_ESTIMATE'); END;",
        ];
        check_estimate(&d, DbKind::Oracle, &s, "LOCUS_W_ESTIMATE", sql).await;
    };
    let ms = async {
        let Some(d) = connect_mssql_env().await else {
            return;
        };
        let sql = [
            "DROP TABLE IF EXISTS dbo.locus_w_estimate",
            "CREATE TABLE dbo.locus_w_estimate (id int PRIMARY KEY)",
            "INSERT INTO dbo.locus_w_estimate VALUES (1), (2), (3)",
            "UPDATE STATISTICS dbo.locus_w_estimate",
        ];
        check_estimate(&d, DbKind::SqlServer, "dbo", "locus_w_estimate", sql).await;
    };
    tokio::join!(my, pg, ora, ms);
}
