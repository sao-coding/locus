use super::support::*;
use super::*;
use crate::connection::schema_diff::{SchemaSnapshot, TableDef, compare_schemas};
use db_core::structure::{StructCheck, StructColumn, StructForeignKey, StructIndex};

fn q_mysql(s: &str) -> String {
    engine::spec(DbKind::Mysql).quote_identifier(s)
}
fn q_pg(s: &str) -> String {
    engine::spec(DbKind::Postgres).quote_identifier(s)
}
fn q_mssql(s: &str) -> String {
    engine::spec(DbKind::SqlServer).quote_identifier(s)
}
fn q_sqlite(s: &str) -> String {
    engine::spec(DbKind::Sqlite).quote_identifier(s)
}
fn q_oracle(s: &str) -> String {
    engine::spec(DbKind::Oracle).quote_identifier(s)
}

fn col(name: &str, ty: &str, nullable: bool, default: Option<&str>, pk: bool) -> StructColumn {
    StructColumn {
        name: name.into(),
        type_name: ty.into(),
        nullable,
        default: default.map(str::to_string),
        primary_key: pk,
        auto_increment: false,
        comment: None,
        extra: None,
    }
}

fn tbl(name: &str, columns: Vec<StructColumn>) -> TableDef {
    TableDef {
        name: name.into(),
        columns,
        indexes: Vec::new(),
        foreign_keys: Vec::new(),
        checks: Vec::new(),
        detail_loaded: true,
        fks_loaded: true,
        detail_error: None,
        detail_truncated: false,
    }
}

#[test]
fn statement_order_is_drops_fk_idx_create_alter_add_idx_add_fk_drop_col_drop_table() {
    let mut s_orders = tbl(
        "orders",
        vec![
            col("id", "bigint", false, None, true),
            col("coupon_id", "bigint", true, None, false),
            col("amount", "decimal(12,2)", false, None, false),
        ],
    );
    s_orders.indexes = vec![StructIndex {
        name: "idx_coupon".into(),
        columns: vec!["coupon_id".into()],
        unique: false,
        primary: false,
        kind: "BTREE".into(),
    }];
    s_orders.foreign_keys = vec![StructForeignKey {
        name: "fk_orders_coupon".into(),
        schema: "shop".into(),
        table: "orders".into(),
        columns: vec!["coupon_id".into()],
        ref_schema: "shop".into(),
        ref_table: "coupons".into(),
        ref_columns: vec!["id".into()],
        on_delete: "NO ACTION".into(),
        on_update: "NO ACTION".into(),
    }];
    let s_coupons = tbl("coupons", vec![col("id", "bigint", false, None, true)]);
    let src = SchemaSnapshot {
        schema: "shop".into(),
        tables: vec![s_orders, s_coupons],
        ..Default::default()
    };

    let mut t_orders = tbl(
        "orders",
        vec![
            col("id", "bigint", false, None, true),
            col("amount", "decimal(10,2)", false, None, false),
            col("legacy", "varchar(20)", true, None, false),
        ],
    );
    t_orders.indexes = vec![StructIndex {
        name: "idx_legacy".into(),
        columns: vec!["legacy".into()],
        unique: false,
        primary: false,
        kind: "BTREE".into(),
    }];
    t_orders.foreign_keys = vec![StructForeignKey {
        name: "fk_old".into(),
        schema: "shop".into(),
        table: "orders".into(),
        columns: vec!["legacy".into()],
        ref_schema: "shop".into(),
        ref_table: "old_ref".into(),
        ref_columns: vec!["code".into()],
        on_delete: "NO ACTION".into(),
        on_update: "NO ACTION".into(),
    }];
    let t_old = tbl("old_bak", vec![col("id", "bigint", false, None, true)]);
    let tgt = SchemaSnapshot {
        schema: "shop".into(),
        tables: vec![t_orders, t_old],
        ..Default::default()
    };

    let cmp = compare_schemas(&src, &tgt);
    let mut sel: HashSet<String> = cmp
        .tables
        .iter()
        .flat_map(|t| {
            if t.status == DiffStatus::Changed {
                t.items
                    .iter()
                    .filter(|i| i.is_diff())
                    .map(|i| i.key.clone())
                    .collect::<Vec<_>>()
            } else if t.status != DiffStatus::Same {
                vec![t.name.clone()]
            } else {
                vec![]
            }
        })
        .collect();
    let def = default_selection(Some(Dialect::Mysql), &cmp);
    assert!(!def.contains("old_bak"));
    assert!(!def.contains("orders/col/legacy"));
    assert!(!def.contains("orders/idx/idx_legacy"));
    assert!(!def.contains("orders/fk/fk_old"));
    assert!(def.contains("coupons"));
    assert!(def.contains("orders/col/coupon_id"));
    assert!(def.contains("orders/col/amount"));

    let plan = generate(
        DbKind::Mysql,
        DbKind::Mysql,
        MysqlCaps::from_version(Some("8.0.35")),
        &cmp,
        &sel,
        &q_mysql,
    );
    assert!(plan.can_sync);
    let buckets: Vec<u8> = plan.statements.iter().map(|s| s.bucket).collect();
    assert!(
        buckets.windows(2).all(|w| w[0] <= w[1]),
        "buckets not ordered: {buckets:?}"
    );
    assert!(plan.statements[0].sql.contains("DROP FOREIGN KEY `fk_old`"));
    assert!(plan.statements[1].sql.contains("DROP INDEX `idx_legacy`"));
    assert!(
        plan.statements[2]
            .sql
            .starts_with("CREATE TABLE `shop`.`coupons`")
    );
    assert!(
        plan.statements
            .last()
            .unwrap()
            .sql
            .contains("DROP TABLE `shop`.`old_bak`")
    );
    assert!(plan.statements.last().unwrap().warning.is_some());
    sel.clear();
    assert!(
        generate(
            DbKind::Mysql,
            DbKind::Mysql,
            MysqlCaps::default(),
            &cmp,
            &sel,
            &q_mysql
        )
        .statements
        .is_empty()
    );
}

#[test]
fn cross_engine_and_redis_are_blocked() {
    assert!(sync_dialect(DbKind::Mysql, DbKind::Postgres).is_err());
    assert!(sync_dialect(DbKind::Sqlite, DbKind::Mysql).is_err());
    assert!(sync_dialect(DbKind::Redis, DbKind::Redis).is_err());
    assert_eq!(
        sync_dialect(DbKind::Mysql, DbKind::Mysql),
        Ok(Dialect::Mysql)
    );
}

#[test]
fn postgres_oracle_mssql_generate_valid_dialect_sql() {
    let mut s = tbl(
        "orders",
        vec![
            col("id", "integer", false, None, true),
            col("note", "varchar(200)", true, None, false),
        ],
    );
    s.indexes = vec![StructIndex {
        name: "idx_note".into(),
        columns: vec!["note".into()],
        unique: false,
        primary: false,
        kind: "btree".into(),
    }];
    let t = tbl("orders", vec![col("id", "integer", false, None, true)]);
    let cmp = compare_schemas(
        &SchemaSnapshot {
            schema: "public".into(),
            tables: vec![s],
            ..Default::default()
        },
        &SchemaSnapshot {
            schema: "public".into(),
            tables: vec![t],
            ..Default::default()
        },
    );
    let sel = default_selection(Some(Dialect::Postgres), &cmp);

    let pg = generate(
        DbKind::Postgres,
        DbKind::Postgres,
        MysqlCaps::default(),
        &cmp,
        &sel,
        &q_pg,
    );
    assert!(pg.statements.iter().any(|s| {
        s.sql
            .contains(r#"ALTER TABLE "public"."orders" ADD COLUMN "note" varchar(200)"#)
    }));
    assert!(pg.statements.iter().any(|s| {
        s.sql
            .contains(r#"CREATE INDEX "idx_note" ON "public"."orders" ("note")"#)
    }));

    let ora = generate(
        DbKind::Oracle,
        DbKind::Oracle,
        MysqlCaps::default(),
        &cmp,
        &sel,
        &q_oracle,
    );
    assert!(ora.statements.iter().any(|s| {
        s.sql
            .contains(r#"ALTER TABLE "public"."orders" ADD ("note" varchar(200))"#)
    }));
    assert!(ora.statements.iter().any(|s| {
        s.sql
            .contains(r#"CREATE INDEX "public"."idx_note" ON "public"."orders" ("note")"#)
    }));

    let mut ms_s = tbl(
        "orders",
        vec![
            col("id", "integer", false, None, true),
            col("note", "varchar(200)", true, None, false),
        ],
    );
    ms_s.indexes = vec![StructIndex {
        name: "idx_note".into(),
        columns: vec!["note".into()],
        unique: false,
        primary: false,
        kind: "NONCLUSTERED".into(),
    }];
    let ms_cmp = compare_schemas(
        &SchemaSnapshot {
            schema: "public".into(),
            tables: vec![ms_s],
            ..Default::default()
        },
        &SchemaSnapshot {
            schema: "public".into(),
            tables: vec![tbl("orders", vec![col("id", "integer", false, None, true)])],
            ..Default::default()
        },
    );
    let ms = generate(
        DbKind::SqlServer,
        DbKind::SqlServer,
        MysqlCaps::default(),
        &ms_cmp,
        &sel,
        &q_mssql,
    );
    assert!(ms.statements.iter().any(|s| {
        s.sql
            .contains("ALTER TABLE [public].[orders] ADD [note] varchar(200)")
    }));
    assert!(ms.statements.iter().any(|s| {
        s.sql
            .contains("CREATE INDEX [idx_note] ON [public].[orders] ([note])")
    }));
}

#[test]
fn sqlite_marks_unsupported_and_emits_no_sql_for_them() {
    let mut s = tbl(
        "orders",
        vec![
            col("id", "INTEGER", false, None, true),
            col("amount", "REAL", false, Some("0"), false),
        ],
    );
    s.foreign_keys = vec![StructForeignKey {
        name: "orders_fk0".into(),
        schema: "main".into(),
        table: "orders".into(),
        columns: vec!["id".into()],
        ref_schema: "main".into(),
        ref_table: "users".into(),
        ref_columns: vec!["id".into()],
        on_delete: "NO ACTION".into(),
        on_update: "NO ACTION".into(),
    }];
    s.checks = vec![StructCheck {
        name: "check_1".into(),
        expression: "amount >= 0".into(),
    }];
    let t = tbl(
        "orders",
        vec![
            col("id", "INTEGER", false, None, true),
            col("amount", "TEXT", true, None, false),
        ],
    );
    let cmp = compare_schemas(
        &SchemaSnapshot {
            schema: "main".into(),
            tables: vec![s],
            ..Default::default()
        },
        &SchemaSnapshot {
            schema: "main".into(),
            tables: vec![t],
            ..Default::default()
        },
    );
    let tb = cmp.table("orders").unwrap();
    for it in tb.items.iter().filter(|i| i.is_diff()) {
        assert!(
            unsupported_reason(Dialect::Sqlite, tb, it).is_some(),
            "expected unsupported for {:?}",
            it.key
        );
        assert!(!item_selectable(Some(Dialect::Sqlite), tb, it));
    }
    let all_keys: HashSet<String> = tb.items.iter().map(|i| i.key.clone()).collect();
    let plan = generate(
        DbKind::Sqlite,
        DbKind::Sqlite,
        MysqlCaps::default(),
        &cmp,
        &all_keys,
        &q_sqlite,
    );
    assert!(plan.statements.is_empty());
}

#[test]
fn sqlite_roundtrip_on_real_temp_databases() {
    use db_core::Driver as _;
    use db_core::structure::TableStructure;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("locus-sc-test-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src_path = dir.join("src.db");
    let tgt_path = dir.join("tgt.db");
    db_sqlite::create_database(&src_path).unwrap();
    db_sqlite::create_database(&tgt_path).unwrap();

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();

    let setup_sql = |path: &std::path::Path, sql: &str| {
        let path = path.to_path_buf();
        rt.block_on(async {
            let drv = db_sqlite::SqliteDriver::connect(path, false).await.unwrap();
            for stmt in sql.split(';').map(str::trim).filter(|s| !s.is_empty()) {
                let mut h = drv.query(stmt.to_string(), db_core::QueryOptions::default());
                while let Some(ev) = h.next().await {
                    if let db_core::QueryEvent::Finished(db_core::Outcome::Failed(error)) = ev {
                        panic!("SQL failed: {stmt}\n{}", error.message);
                    }
                }
            }
        });
    };

    setup_sql(
        &src_path,
        "CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT NOT NULL);
         CREATE TABLE coupons (id INTEGER PRIMARY KEY, code TEXT NOT NULL, UNIQUE (code));
         CREATE TABLE orders (
             id INTEGER PRIMARY KEY,
             user_id INTEGER NOT NULL,
             note TEXT DEFAULT '',
             FOREIGN KEY (user_id) REFERENCES users (id)
         );
         CREATE INDEX idx_orders_user ON orders (user_id);
         CREATE INDEX idx_users_email ON users (email);",
    );
    setup_sql(
        &tgt_path,
        "CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT NOT NULL);
         CREATE TABLE orders (
             id INTEGER PRIMARY KEY,
             user_id INTEGER NOT NULL
         );
         CREATE TABLE old_tmp (id INTEGER PRIMARY KEY);",
    );

    let read_snap = |path: &std::path::Path| -> SchemaSnapshot {
        let path = path.to_path_buf();
        rt.block_on(async {
            let drv = db_sqlite::SqliteDriver::connect(path, false).await.unwrap();
            let cat = drv.catalog().unwrap();
            let sc = db_core::read_schema_columns(cat, "main").await.unwrap();
            let mut tables = Vec::new();
            for (name, _) in sc.tables {
                let st: TableStructure = cat.structure("main", &name, 1000).await.unwrap();
                tables.push(TableDef {
                    name,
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
                schema: "main".into(),
                dialect: Some(Dialect::Sqlite),
                tables,
                ..Default::default()
            }
        })
    };

    let s_snap = read_snap(&src_path);
    let t_snap = read_snap(&tgt_path);
    let cmp = compare_schemas(&s_snap, &t_snap);
    let sel = default_selection(Some(Dialect::Sqlite), &cmp);
    assert!(sel.contains("coupons"));
    assert!(sel.contains("orders/col/note"));
    assert!(sel.contains("orders/idx/idx_orders_user"));
    assert!(sel.contains("users/idx/idx_users_email"));
    assert!(!sel.contains("old_tmp"));

    let plan = generate(
        DbKind::Sqlite,
        DbKind::Sqlite,
        MysqlCaps::default(),
        &cmp,
        &sel,
        &q_sqlite,
    );
    assert!(plan.can_sync && !plan.statements.is_empty());
    let script = plan
        .statements
        .iter()
        .map(|s| format!("{};", s.sql))
        .collect::<Vec<_>>()
        .join("\n");
    setup_sql(&tgt_path, &script);

    let t_after = read_snap(&tgt_path);
    let cmp_after = compare_schemas(&s_snap, &t_after);
    let sel_after = default_selection(Some(Dialect::Sqlite), &cmp_after);
    assert!(
        sel_after.is_empty(),
        "expected all ticked diffs resolved, left: {sel_after:?}\nscript:\n{script}"
    );
    assert!(cmp_after.table("old_tmp").is_some());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mysql_string_defaults_are_quoted_and_on_update_preserved() {
    let s = tbl(
        "orders",
        vec![
            StructColumn {
                extra: None,
                ..col("status", "varchar(20)", false, Some("pending"), false)
            },
            StructColumn {
                extra: Some("on update CURRENT_TIMESTAMP".into()),
                ..col(
                    "updated_at",
                    "datetime",
                    false,
                    Some("CURRENT_TIMESTAMP"),
                    false,
                )
            },
        ],
    );
    let src = SchemaSnapshot {
        schema: "shop".into(),
        dialect: Some(Dialect::Mysql),
        tables: vec![s],
        ..Default::default()
    };
    let tgt = SchemaSnapshot {
        schema: "shop".into(),
        dialect: Some(Dialect::Mysql),
        tables: vec![],
        ..Default::default()
    };
    let cmp = compare_schemas(&src, &tgt);
    let sel = default_selection(Some(Dialect::Mysql), &cmp);
    let plan = generate(
        DbKind::Mysql,
        DbKind::Mysql,
        MysqlCaps::from_version(Some("8.0.35")),
        &cmp,
        &sel,
        &q_mysql,
    );
    let sql = &plan.statements[0].sql;
    assert!(
        sql.contains("DEFAULT 'pending'"),
        "unquoted string default: {sql}"
    );
    assert!(
        sql.contains("ON UPDATE CURRENT_TIMESTAMP"),
        "lost ON UPDATE: {sql}"
    );
}

#[test]
fn references_are_schema_qualified_outside_sqlite() {
    let mut s = tbl(
        "orders",
        vec![
            col("id", "integer", false, None, true),
            col("coupon_id", "integer", true, None, false),
        ],
    );
    s.foreign_keys = vec![StructForeignKey {
        name: "fk_orders_coupon".into(),
        schema: "src".into(),
        table: "orders".into(),
        columns: vec!["coupon_id".into()],
        ref_schema: "src".into(),
        ref_table: "coupons".into(),
        ref_columns: vec!["id".into()],
        on_delete: "NO ACTION".into(),
        on_update: "NO ACTION".into(),
    }];
    let t = tbl("orders", vec![col("id", "integer", false, None, true)]);
    let cmp = compare_schemas(
        &SchemaSnapshot {
            schema: "src".into(),
            tables: vec![s],
            ..Default::default()
        },
        &SchemaSnapshot {
            schema: "public".into(),
            tables: vec![t],
            ..Default::default()
        },
    );
    let mut sel = HashSet::new();
    sel.insert("orders/fk/fk_orders_coupon".into());
    let pg = generate(
        DbKind::Postgres,
        DbKind::Postgres,
        MysqlCaps::default(),
        &cmp,
        &sel,
        &q_pg,
    );
    assert!(
        pg.statements
            .iter()
            .any(|st| st.sql.contains(r#"REFERENCES "public"."coupons""#)),
        "{:?}",
        pg.statements
    );
    let ms = generate(
        DbKind::SqlServer,
        DbKind::SqlServer,
        MysqlCaps::default(),
        &cmp,
        &sel,
        &q_mssql,
    );
    assert!(
        ms.statements
            .iter()
            .any(|st| st.sql.contains("REFERENCES [public].[coupons]")),
        "{:?}",
        ms.statements
    );
    let ora = generate(
        DbKind::Oracle,
        DbKind::Oracle,
        MysqlCaps::default(),
        &cmp,
        &sel,
        &q_oracle,
    );
    assert!(
        ora.statements
            .iter()
            .any(|st| st.sql.contains(r#"REFERENCES "public"."coupons""#)),
        "{:?}",
        ora.statements
    );
}

#[test]
fn pg_serial_create_uses_identity_not_source_nextval() {
    let mut id = col(
        "id",
        "integer",
        false,
        Some("nextval('src_t_id_seq'::regclass)"),
        true,
    );
    id.auto_increment = true;
    let cmp = compare_schemas(
        &SchemaSnapshot {
            schema: "src".into(),
            tables: vec![tbl("t", vec![id])],
            ..Default::default()
        },
        &SchemaSnapshot {
            schema: "tgt".into(),
            tables: vec![],
            ..Default::default()
        },
    );
    let sel = default_selection(Some(Dialect::Postgres), &cmp);
    let pg = generate(
        DbKind::Postgres,
        DbKind::Postgres,
        MysqlCaps::default(),
        &cmp,
        &sel,
        &q_pg,
    );
    let sql = &pg.statements[0].sql;
    assert!(!sql.contains("nextval("), "leaked source sequence: {sql}");
    assert!(sql.contains("GENERATED BY DEFAULT AS IDENTITY"), "{sql}");
}

#[test]
fn pg_and_mssql_unique_index_drop_is_marked_unsupported() {
    let mut t = tbl(
        "u",
        vec![
            col("id", "integer", false, None, true),
            col("email", "text", false, None, false),
        ],
    );
    t.indexes = vec![StructIndex {
        name: "u_email_key".into(),
        columns: vec!["email".into()],
        unique: true,
        primary: false,
        kind: "btree".into(),
    }];
    let s = tbl(
        "u",
        vec![
            col("id", "integer", false, None, true),
            col("email", "text", false, None, false),
        ],
    );
    let cmp = compare_schemas(
        &SchemaSnapshot {
            schema: "public".into(),
            tables: vec![s],
            ..Default::default()
        },
        &SchemaSnapshot {
            schema: "public".into(),
            tables: vec![t],
            ..Default::default()
        },
    );
    let tb = cmp.table("u").unwrap();
    let it = tb
        .items
        .iter()
        .find(|i| i.section == crate::connection::schema_diff::ItemSection::Index)
        .unwrap();
    assert!(unsupported_reason(Dialect::Postgres, tb, it).is_some());
    assert!(unsupported_reason(Dialect::SqlServer, tb, it).is_some());
}

#[test]
fn expr_and_partial_indexes_are_unsupported() {
    let mut s = tbl(
        "t",
        vec![
            col("id", "integer", false, None, true),
            col("a", "text", true, None, false),
        ],
    );
    s.indexes = vec![
        StructIndex {
            name: "ix_expr".into(),
            columns: vec!["<expr>".into()],
            unique: false,
            primary: false,
            kind: "BTREE".into(),
        },
        StructIndex {
            name: "ix_partial".into(),
            columns: vec!["a".into()],
            unique: false,
            primary: false,
            kind: "BTREE (partial)".into(),
        },
    ];
    let t = tbl(
        "t",
        vec![
            col("id", "integer", false, None, true),
            col("a", "text", true, None, false),
        ],
    );
    let cmp = compare_schemas(
        &SchemaSnapshot {
            schema: "main".into(),
            tables: vec![s],
            ..Default::default()
        },
        &SchemaSnapshot {
            schema: "main".into(),
            tables: vec![t],
            ..Default::default()
        },
    );
    let tb = cmp.table("t").unwrap();
    for it in tb
        .items
        .iter()
        .filter(|i| i.section == crate::connection::schema_diff::ItemSection::Index)
    {
        assert!(
            unsupported_reason(Dialect::Sqlite, tb, it).is_some(),
            "expected unsupported for {}",
            it.name
        );
    }
}

#[test]
fn mariadb_uses_drop_constraint_for_check() {
    let mut t = tbl("t", vec![col("qty", "int", false, None, false)]);
    t.checks = vec![StructCheck {
        name: "ck_qty".into(),
        expression: "qty > 0".into(),
    }];
    let s = tbl("t", vec![col("qty", "int", false, None, false)]);
    let cmp = compare_schemas(
        &SchemaSnapshot {
            schema: "shop".into(),
            tables: vec![s],
            ..Default::default()
        },
        &SchemaSnapshot {
            schema: "shop".into(),
            tables: vec![t],
            ..Default::default()
        },
    );
    let mut sel = HashSet::new();
    sel.insert("t/chk/ck_qty".into());
    let maria = generate(
        DbKind::Mysql,
        DbKind::Mysql,
        MysqlCaps::from_version(Some("11.8.5-MariaDB")),
        &cmp,
        &sel,
        &q_mysql,
    );
    assert!(
        maria.statements[0].sql.contains("DROP CONSTRAINT `ck_qty`"),
        "{}",
        maria.statements[0].sql
    );
}

#[test]
fn sqlite_add_and_drop_restrictions() {
    let s = tbl(
        "t",
        vec![
            col("id", "INTEGER", false, None, true),
            col("req", "TEXT", false, None, false),
            col("ts", "TEXT", true, Some("CURRENT_TIMESTAMP"), false),
        ],
    );
    let mut t = tbl(
        "t",
        vec![
            col("id", "INTEGER", false, None, true),
            col("indexed_col", "TEXT", true, None, false),
        ],
    );
    t.indexes = vec![StructIndex {
        name: "ix_indexed".into(),
        columns: vec!["indexed_col".into()],
        unique: false,
        primary: false,
        kind: "BTREE".into(),
    }];
    let cmp = compare_schemas(
        &SchemaSnapshot {
            schema: "main".into(),
            tables: vec![s],
            ..Default::default()
        },
        &SchemaSnapshot {
            schema: "main".into(),
            tables: vec![t],
            ..Default::default()
        },
    );
    let tb = cmp.table("t").unwrap();
    for col_name in ["req", "ts", "indexed_col"] {
        let it = tb.items.iter().find(|i| i.name == col_name).unwrap();
        assert!(
            unsupported_reason(Dialect::Sqlite, tb, it).is_some(),
            "expected SQLite unsupported for {col_name}"
        );
    }
}

#[test]
fn every_selectable_item_produces_sql_on_all_dialects() {
    let mut s_id = col("id", "int", false, None, true);
    s_id.comment = Some("id cmt".into());
    let mut s_chg = col("chg", "varchar(120)", true, Some("'hi'"), false);
    s_chg.comment = Some("chg cmt".into());
    let mut s = tbl(
        "t",
        vec![
            s_id,
            s_chg,
            col("a", "int", false, None, false),
            col("added", "varchar(40)", true, None, false),
        ],
    );
    s.indexes = vec![StructIndex {
        name: "ix_new".into(),
        columns: vec!["added".into()],
        unique: false,
        primary: false,
        kind: String::new(),
    }];
    s.foreign_keys = vec![StructForeignKey {
        name: "fk_new".into(),
        schema: "s".into(),
        table: "t".into(),
        columns: vec!["a".into()],
        ref_schema: "s".into(),
        ref_table: "p".into(),
        ref_columns: vec!["id".into()],
        on_delete: "NO ACTION".into(),
        on_update: "NO ACTION".into(),
    }];
    s.checks = vec![StructCheck {
        name: "ck_new".into(),
        expression: "a > 0".into(),
    }];
    let mut t = tbl(
        "t",
        vec![
            col("id", "int", false, None, false),
            col("chg", "varchar(40)", true, None, false),
            col("a", "int", false, None, true),
            col("removed", "varchar(20)", true, None, false),
        ],
    );
    t.indexes = vec![StructIndex {
        name: "ix_old".into(),
        columns: vec!["removed".into()],
        unique: false,
        primary: false,
        kind: String::new(),
    }];
    t.checks = vec![StructCheck {
        name: "ck_old".into(),
        expression: "a >= 0".into(),
    }];
    let cmp = compare_schemas(
        &SchemaSnapshot {
            schema: "s".into(),
            tables: vec![s],
            ..Default::default()
        },
        &SchemaSnapshot {
            schema: "s".into(),
            tables: vec![t],
            ..Default::default()
        },
    );
    let tb = cmp.table("t").unwrap();
    for (kind, d, caps, q) in [
        (
            DbKind::Mysql,
            Dialect::Mysql,
            MysqlCaps::from_version(Some("8.4.0")),
            &q_mysql as &dyn Fn(&str) -> String,
        ),
        (
            DbKind::Mysql,
            Dialect::Mysql,
            MysqlCaps::from_version(Some("11.8.0-MariaDB")),
            &q_mysql as &dyn Fn(&str) -> String,
        ),
        (
            DbKind::Postgres,
            Dialect::Postgres,
            MysqlCaps::default(),
            &q_pg as &dyn Fn(&str) -> String,
        ),
        (
            DbKind::Oracle,
            Dialect::Oracle,
            MysqlCaps::default(),
            &q_oracle as &dyn Fn(&str) -> String,
        ),
        (
            DbKind::SqlServer,
            Dialect::SqlServer,
            MysqlCaps::default(),
            &q_mssql as &dyn Fn(&str) -> String,
        ),
        (
            DbKind::Sqlite,
            Dialect::Sqlite,
            MysqlCaps::default(),
            &q_sqlite as &dyn Fn(&str) -> String,
        ),
    ] {
        for it in tb.items.iter().filter(|i| item_selectable(Some(d), tb, i)) {
            let mut sel = HashSet::new();
            sel.insert(it.key.clone());
            let plan = generate(kind, kind, caps, &cmp, &sel, q);
            assert!(
                !plan.statements.is_empty(),
                "{d:?} ({:?}): selectable item {} emitted zero SQL",
                caps.flavor,
                it.key
            );
        }
    }
}

#[test]
fn incomplete_detail_table_is_not_selectable() {
    let mut s = tbl("missing_t", vec![col("id", "int", false, None, true)]);
    s.detail_loaded = false;
    let cmp = compare_schemas(
        &SchemaSnapshot {
            schema: "s".into(),
            tables: vec![s],
            ..Default::default()
        },
        &SchemaSnapshot {
            schema: "s".into(),
            tables: vec![],
            ..Default::default()
        },
    );
    let tb = cmp.table("missing_t").unwrap();
    assert!(!table_selectable(Some(Dialect::Mysql), tb));
}

#[test]
fn dropping_mutually_referencing_tables_drops_fks_first() {
    let fk = |table: &str, col_name: &str, ref_table: &str| StructForeignKey {
        name: format!("fk_{table}"),
        schema: "shop".into(),
        table: table.into(),
        columns: vec![col_name.into()],
        ref_schema: "shop".into(),
        ref_table: ref_table.into(),
        ref_columns: vec!["id".into()],
        on_delete: "NO ACTION".into(),
        on_update: "NO ACTION".into(),
    };
    let mut ta = tbl(
        "a",
        vec![
            col("id", "int", false, None, true),
            col("b_id", "int", true, None, false),
        ],
    );
    ta.foreign_keys = vec![fk("a", "b_id", "b")];
    let mut tb = tbl(
        "b",
        vec![
            col("id", "int", false, None, true),
            col("a_id", "int", true, None, false),
        ],
    );
    tb.foreign_keys = vec![fk("b", "a_id", "a")];
    let cmp = compare_schemas(
        &SchemaSnapshot {
            schema: "shop".into(),
            tables: vec![],
            ..Default::default()
        },
        &SchemaSnapshot {
            schema: "shop".into(),
            tables: vec![ta, tb],
            ..Default::default()
        },
    );
    let mut sel = HashSet::new();
    sel.insert("a".into());
    sel.insert("b".into());
    let plan = generate(
        DbKind::Mysql,
        DbKind::Mysql,
        MysqlCaps::default(),
        &cmp,
        &sel,
        &q_mysql,
    );
    let fk_pos = plan
        .statements
        .iter()
        .position(|s| s.sql.contains("DROP FOREIGN KEY"))
        .expect("expected DROP FOREIGN KEY before DROP TABLE");
    let drop_pos = plan
        .statements
        .iter()
        .position(|s| s.sql.contains("DROP TABLE"))
        .unwrap();
    assert!(fk_pos < drop_pos);
}

#[test]
fn create_carries_comment_and_modify_preserves_target_comment() {
    let mut s_new = col("c", "varchar(50)", true, None, false);
    s_new.comment = Some("src comment".into());
    let s_tbl = tbl(
        "t",
        vec![col("note", "varchar(200)", true, None, false), s_new],
    );
    let mut t_note = col("note", "varchar(100)", true, None, false);
    t_note.comment = Some("keep target comment".into());
    let t_tbl = tbl("t", vec![t_note]);
    let cmp = compare_schemas(
        &SchemaSnapshot {
            schema: "shop".into(),
            tables: vec![s_tbl],
            ..Default::default()
        },
        &SchemaSnapshot {
            schema: "shop".into(),
            tables: vec![t_tbl],
            ..Default::default()
        },
    );
    let mut sel = HashSet::new();
    sel.insert("t/col/c".into());
    sel.insert("t/col/note".into());
    let plan = generate(
        DbKind::Mysql,
        DbKind::Mysql,
        MysqlCaps::default(),
        &cmp,
        &sel,
        &q_mysql,
    );
    let joined = plan
        .statements
        .iter()
        .map(|s| s.sql.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(joined.contains("COMMENT 'src comment'"), "{joined}");
    assert!(joined.contains("COMMENT 'keep target comment'"), "{joined}");
}

#[test]
fn to_script_sanitizes_newlines_and_splits_mssql_defaults() {
    let s = tbl(
        "items",
        vec![
            col("id", "int", false, None, true),
            col("a", "int", false, Some("1"), false),
            col("b", "int", false, Some("2"), false),
        ],
    );
    let t = tbl(
        "items",
        vec![
            col("id", "int", false, None, true),
            col("a", "int", false, Some("0"), false),
            col("b", "int", false, Some("0"), false),
        ],
    );
    let cmp = compare_schemas(
        &SchemaSnapshot {
            schema: "dbo".into(),
            tables: vec![s],
            ..Default::default()
        },
        &SchemaSnapshot {
            schema: "dbo".into(),
            tables: vec![t],
            ..Default::default()
        },
    );
    let mut sel = HashSet::new();
    sel.insert("items/col/a".into());
    sel.insert("items/col/b".into());
    let plan = generate(
        DbKind::SqlServer,
        DbKind::SqlServer,
        MysqlCaps::default(),
        &cmp,
        &sel,
        &q_mssql,
    );
    let script = plan.to_script("dev\nDROP TABLE bad; --", "prod\r\nSELECT 1;");
    let stmts: Vec<&str> = db_core::sql::split_statements(&script)
        .into_iter()
        .map(|r| &script[r])
        .collect();
    assert!(
        !stmts.iter().any(|st| st
            .lines()
            .any(|l| !l.trim_start().starts_with("--") && l.contains("DROP TABLE bad"))),
        "newline in label broke out of header comment:\n{script}"
    );
    assert!(
        stmts.len() >= 2,
        "two SQL Server default changes must split into separate batches, got {}:\n{script}",
        stmts.len()
    );
}

#[test]
fn unknown_mysql_version_blocks_sync_sql() {
    let s = tbl("t", vec![col("id", "int", false, None, true)]);
    let cmp = compare_schemas(
        &SchemaSnapshot {
            schema: "s".into(),
            tables: vec![s],
            dialect: Some(Dialect::Mysql),
            version_known: false,
            ..Default::default()
        },
        &SchemaSnapshot {
            schema: "t".into(),
            tables: vec![],
            dialect: Some(Dialect::Mysql),
            version_known: true,
            ..Default::default()
        },
    );
    let sel = default_selection(Some(Dialect::Mysql), &cmp);
    let plan = generate(
        DbKind::Mysql,
        DbKind::Mysql,
        MysqlCaps::default(),
        &cmp,
        &sel,
        &q_mysql,
    );
    assert!(!plan.can_sync);
    assert!(plan.blocked_reason.is_some());
    assert!(plan.statements.is_empty());
}

#[test]
fn special_index_markers_compare_diff_and_block_create() {
    let cases = [
        (Dialect::Postgres, "btree (partial: (deleted_at IS NULL))"),
        (Dialect::Postgres, "btree (include: note)"),
        (Dialect::Postgres, "btree (desc: 1)"),
        (Dialect::Postgres, "btree (expr)"),
        (Dialect::Mysql, "BTREE (prefix:1=10)"),
        (Dialect::Mysql, "BTREE (desc:1)"),
        (Dialect::SqlServer, "NONCLUSTERED (partial: ([active]=(1)))"),
        (Dialect::SqlServer, "NONCLUSTERED (include: note)"),
        (Dialect::SqlServer, "NONCLUSTERED (desc: 1)"),
        (Dialect::Oracle, "NORMAL (desc)"),
        (Dialect::Oracle, "FUNCTION-BASED NORMAL"),
    ];
    for (d, kind) in cases {
        let mut s = tbl(
            "t",
            vec![
                col("id", "int", false, None, true),
                col("a", "varchar(50)", true, None, false),
            ],
        );
        s.indexes = vec![StructIndex {
            name: "ix_a".into(),
            columns: vec!["a".into()],
            unique: true,
            primary: false,
            kind: kind.into(),
        }];
        let mut t = tbl(
            "t",
            vec![
                col("id", "int", false, None, true),
                col("a", "varchar(50)", true, None, false),
            ],
        );
        t.indexes = vec![StructIndex {
            name: "ix_a".into(),
            columns: vec!["a".into()],
            unique: true,
            primary: false,
            kind: if d == Dialect::SqlServer {
                "NONCLUSTERED".into()
            } else {
                "btree".into()
            },
        }];
        let cmp = compare_schemas(
            &SchemaSnapshot {
                schema: "s".into(),
                tables: vec![s],
                ..Default::default()
            },
            &SchemaSnapshot {
                schema: "s".into(),
                tables: vec![t],
                ..Default::default()
            },
        );
        let tb = cmp.table("t").expect("diff detected");
        assert_eq!(tb.status, DiffStatus::Changed, "{d:?} / {kind}");
        let it = tb
            .items
            .iter()
            .find(|i| i.section == crate::connection::schema_diff::ItemSection::Index)
            .expect("index item");
        assert!(
            unsupported_reason(d, tb, it).is_some(),
            "expected unsupported for {d:?} / {kind}"
        );
    }

    // PG/MSSQL unique constraint drops use DROP CONSTRAINT instead of being blocked.
    let mut t = tbl(
        "u",
        vec![
            col("id", "int", false, None, true),
            col("email", "text", false, None, false),
        ],
    );
    t.indexes = vec![StructIndex {
        name: "u_email_key".into(),
        columns: vec!["email".into()],
        unique: true,
        primary: false,
        kind: "btree (constraint)".into(),
    }];
    let s = tbl(
        "u",
        vec![
            col("id", "int", false, None, true),
            col("email", "text", false, None, false),
        ],
    );
    let cmp = compare_schemas(
        &SchemaSnapshot {
            schema: "public".into(),
            tables: vec![s],
            ..Default::default()
        },
        &SchemaSnapshot {
            schema: "public".into(),
            tables: vec![t],
            ..Default::default()
        },
    );
    let mut sel = HashSet::new();
    sel.insert("u/idx/u_email_key".into());
    let pg = generate(
        DbKind::Postgres,
        DbKind::Postgres,
        MysqlCaps::default(),
        &cmp,
        &sel,
        &q_pg,
    );
    assert!(
        pg.statements
            .iter()
            .any(|st| st.sql.contains(r#"DROP CONSTRAINT "u_email_key""#)),
        "expected DROP CONSTRAINT on PG, got: {:?}",
        pg.statements
    );
}

/// One difference at a time: whatever can be ticked must give SQL that really makes the change.
#[test]
fn each_single_column_difference_gives_sql_or_cannot_be_ticked() {
    type Quote<'a> = &'a dyn Fn(&str) -> String;
    let kinds: [(DbKind, Quote); 5] = [
        (DbKind::Mysql, &q_mysql),
        (DbKind::Postgres, &q_pg),
        (DbKind::Oracle, &q_oracle),
        (DbKind::SqlServer, &q_mssql),
        (DbKind::Sqlite, &q_sqlite),
    ];
    let base = col("n", "int", true, None, false);
    let with = |f: &dyn Fn(&mut StructColumn)| {
        let mut c = base.clone();
        f(&mut c);
        c
    };
    let ty = with(&|c| c.type_name = "bigint".into());
    let req = with(&|c| c.nullable = false);
    let def = with(&|c| c.default = Some("5".into()));
    let cmt = with(&|c| c.comment = Some("note".into()));
    let auto = with(&|c| c.auto_increment = true);
    for (kind, q) in kinds {
        let d = sync_dialect(kind, kind).unwrap();
        for (label, s, t) in [
            ("type", Some(&ty), Some(&base)),
            ("not null", Some(&req), Some(&base)),
            ("null", Some(&base), Some(&req)),
            ("set default", Some(&def), Some(&base)),
            ("drop default", Some(&base), Some(&def)),
            ("comment", Some(&cmt), Some(&base)),
            ("auto on", Some(&auto), Some(&base)),
            ("auto off", Some(&base), Some(&auto)),
            ("add", Some(&base), None),
            ("add auto", Some(&auto), None),
            ("add comment", Some(&cmt), None),
            ("drop", None, Some(&base)),
        ] {
            let side = |c: Option<&StructColumn>| SchemaSnapshot {
                schema: "s".into(),
                tables: vec![tbl(
                    "t",
                    std::iter::once(col("k", "int", false, None, false))
                        .chain(c.cloned())
                        .collect(),
                )],
                ..Default::default()
            };
            let cmp = compare_schemas(&side(s), &side(t));
            let tb = cmp.table("t").unwrap();
            let item = tb.items.iter().find(|i| i.is_diff()).unwrap();
            if !item_selectable(Some(d), tb, item) {
                assert!(unsupported_reason(d, tb, item).is_some(), "{d:?} {label}");
                continue;
            }
            let sel = HashSet::from([item.key.clone()]);
            let caps = MysqlCaps::from_version(Some("8.4.0"));
            let sql: Vec<String> = generate(kind, kind, caps, &cmp, &sel, q)
                .statements
                .into_iter()
                .map(|s| s.sql)
                .collect();
            assert!(!sql.is_empty(), "{d:?} {label}: ticked but no SQL");
            let all = sql.join("\n");
            if label == "add auto" {
                assert!(all.contains("IDENTITY"), "{d:?}: {all}");
            }
            if label.contains("comment") && d != Dialect::Sqlite {
                assert!(all.contains("note"), "{d:?} {label}: {all}");
            }
        }
    }
}

#[test]
fn postgres_type_change_keeps_the_sequence_default() {
    let auto = |ty: &str, seq: &str| {
        let mut c = col("id", ty, false, Some(seq), false);
        c.auto_increment = true;
        SchemaSnapshot {
            schema: "s".into(),
            tables: vec![tbl("t", vec![c])],
            ..Default::default()
        }
    };
    let cmp = compare_schemas(
        &auto("bigint", "nextval('a_seq'::regclass)"),
        &auto("integer", "nextval('b_seq'::regclass)"),
    );
    let sel = HashSet::from([cmp.tables[0].items[0].key.clone()]);
    let plan = generate(
        DbKind::Postgres,
        DbKind::Postgres,
        MysqlCaps::default(),
        &cmp,
        &sel,
        &q_pg,
    );
    let sql: Vec<_> = plan.statements.iter().map(|s| s.sql.as_str()).collect();
    assert_eq!(sql.len(), 1, "{sql:?}");
    assert!(sql[0].contains("TYPE bigint"), "{sql:?}");
}
