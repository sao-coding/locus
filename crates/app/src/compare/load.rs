//! Concurrency-limited, cancellable schema reader for "Compare structure".
//! Reads bulk `schema_columns()` + `foreign_keys()`, then calls `structure()`
//! per table with bounded concurrency and progress reporting.

use locus_core::connection::db::{DbError, Driver as _, ErrorKind, ForeignKey};
use locus_core::connection::driver::DriverHandle;
use locus_core::connection::pool::Slot;
use locus_core::connection::schema_diff::{SchemaCaps, SchemaSnapshot, TableDef};
use locus_core::connection::store::SavedConnection;
use rust_i18n::t;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::{Semaphore, mpsc};

/// Maximum concurrent `Catalog::structure` calls per schema side.
const CONCURRENCY: usize = 6;
/// Row cap passed to `Catalog::structure` per table (columns/indexes/FKs/checks).
const STRUCT_CAP: u32 = 1000;

/// What reading one side needs, captured on the UI thread only when a side is chosen.
pub(crate) struct SideConn {
    pub conn: SavedConnection,
    pub schema: String,
    pub password: String,
    pub slot: Slot,
    pub ro: Arc<AtomicBool>,
}

/// Which side a progress update belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SideWhich {
    Source,
    Target,
}

/// Messages sent from the background reader to the UI.
pub(crate) enum LoadMsg {
    Progress {
        side: SideWhich,
        done: usize,
        total: usize,
    },
    Done(Result<LoadedCompare, String>),
}

/// Completed read of both sides.
pub(crate) struct LoadedCompare {
    pub source_kind: locus_core::connection::store::DbKind,
    pub target_kind: locus_core::connection::store::DbKind,
    pub target_version: Option<String>,
    pub source: SchemaSnapshot,
    pub target: SchemaSnapshot,
}

/// The open driver of the side's connection, connecting first when none is.
pub(crate) async fn driver_of(
    s: &SideConn,
    rt: &tokio::runtime::Handle,
) -> Result<Arc<DriverHandle>, DbError> {
    let mut g = s.slot.lock().await;
    if let Some(d) = g.as_ref() {
        return Ok(d.clone());
    }
    let d = Arc::new(DriverHandle::connect(rt, &s.conn, s.password.clone(), s.ro.clone()).await?);
    *g = Some(d.clone());
    Ok(d)
}

/// The text shown when a side's connection cannot be opened.
fn connect_failed(s: &SideConn, e: DbError) -> String {
    t!(
        "schema_compare.failed",
        conn = s.conn.name.clone(),
        msg = format!(
            "{}: {}",
            locus_core::query::status::error_title(e.kind),
            e.message
        )
    )
    .into_owned()
}

/// Lists schemas for one connection (used by the picker popover).
pub(crate) async fn read_schemas(
    s: SideConn,
    rt: tokio::runtime::Handle,
) -> Result<Vec<String>, String> {
    let d = driver_of(&s, &rt)
        .await
        .map_err(|e| connect_failed(&s, e))?;
    let Some(cat) = d.catalog() else {
        return Err(t!("objects.not_available").into_owned());
    };
    cat.schemas().await.map_err(|e| {
        format!(
            "{}: {}",
            locus_core::query::status::error_title(e.kind),
            e.message
        )
    })
}

fn group_catalog_fks(
    fks: Vec<ForeignKey>,
    schema: &str,
) -> HashMap<String, Vec<locus_core::connection::db::StructForeignKey>> {
    let mut map: HashMap<String, Vec<locus_core::connection::db::StructForeignKey>> =
        HashMap::new();
    for fk in fks {
        map.entry(fk.table.to_lowercase()).or_default().push(
            locus_core::connection::db::StructForeignKey {
                name: fk.name,
                schema: schema.to_string(),
                table: fk.table,
                columns: fk.columns,
                ref_schema: fk.ref_schema,
                ref_table: fk.ref_table,
                ref_columns: fk.ref_columns,
                on_delete: "NO ACTION".into(),
                on_update: "NO ACTION".into(),
            },
        );
    }
    map
}

/// Reads one side: bulk `schema_columns()` + `foreign_keys()`, then bounded-concurrency `structure()`.
pub(crate) async fn read_side(
    s: &SideConn,
    which: SideWhich,
    rt: &tokio::runtime::Handle,
    cancel: &Arc<AtomicBool>,
    progress: &mpsc::UnboundedSender<LoadMsg>,
) -> Result<(SchemaSnapshot, Option<String>), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".into());
    }
    let d = driver_of(s, rt).await.map_err(|e| connect_failed(s, e))?;
    // Always read the server version from the open driver (pre-connect metadata is None).
    let version = locus_core::connection::schema_diff::read_server_version(&*d).await;
    let Some(cat) = d.catalog() else {
        return Err(t!(
            "schema_compare.failed",
            conn = s.conn.name.clone(),
            msg = t!("objects.not_available").into_owned()
        )
        .into_owned());
    };

    let (cols_res, fks_res) = tokio::join!(
        locus_core::connection::db::read_schema_columns(cat, &s.schema),
        cat.foreign_keys(&s.schema)
    );
    let sc = cols_res.map_err(|e| {
        t!(
            "schema_compare.failed",
            conn = s.conn.name.clone(),
            msg = format!(
                "{}: {}",
                locus_core::query::status::error_title(e.kind),
                e.message
            )
        )
        .into_owned()
    })?;

    let (fk_map, fk_error) = match fks_res {
        Ok(list) => (Some(group_catalog_fks(list, &s.schema)), None),
        Err(e) => (None, Some(e.message)),
    };

    let total = sc.tables.len();
    let _ = progress.send(LoadMsg::Progress {
        side: which,
        done: 0,
        total,
    });

    // Probe table structures with bounded concurrency.
    let sem = Arc::new(Semaphore::new(CONCURRENCY));
    let struct_unsupported = Arc::new(AtomicBool::new(false));
    let mut handles = Vec::with_capacity(total);
    let base_tables: Vec<TableDef> = sc
        .tables
        .into_iter()
        .map(|(name, cols)| TableDef::from_columns(name, cols))
        .collect();

    for (ix, base) in base_tables.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        let permit = sem
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| "cancelled".to_string())?;
        let d = d.clone();
        let schema = s.schema.clone();
        let cancel = cancel.clone();
        let unsup = struct_unsupported.clone();
        let progress = progress.clone();
        let fk_fallback = fk_map
            .as_ref()
            .and_then(|m| m.get(&base.name.to_lowercase()).cloned());
        handles.push(rt.spawn(async move {
            let _permit = permit;
            if cancel.load(Ordering::Relaxed) {
                return (ix, base);
            }
            let Some(cat) = d.catalog() else {
                return (ix, base);
            };
            if unsup.load(Ordering::Relaxed) {
                let mut td = base;
                if let Some(fks) = fk_fallback {
                    td.foreign_keys = fks;
                    td.fks_loaded = true;
                }
                return (ix, td);
            }
            let mut td = base;
            match cat.structure(&schema, &td.name, STRUCT_CAP).await {
                Ok(st) => {
                    let cap = STRUCT_CAP as usize;
                    td.detail_truncated = st.columns.len() >= cap
                        || st.indexes.len() >= cap
                        || st.foreign_keys.len() >= cap
                        || st.checks.len() >= cap;
                    td.columns = st.columns;
                    td.indexes = st.indexes;
                    td.foreign_keys = st.foreign_keys;
                    td.checks = st.checks;
                    td.detail_loaded = true;
                    td.fks_loaded = true;
                }
                Err(e)
                    if e.kind == ErrorKind::Internal
                        && e.message.to_ascii_lowercase().contains("not supported") =>
                {
                    // Only treat explicit "not supported" as driver-wide lack of `structure()`.
                    unsup.store(true, Ordering::Relaxed);
                    if let Some(fks) = fk_fallback {
                        td.foreign_keys = fks;
                        td.fks_loaded = true;
                    }
                }
                Err(e) => {
                    td.detail_error = Some(e.message);
                    if let Some(fks) = fk_fallback {
                        td.foreign_keys = fks;
                        td.fks_loaded = true;
                    }
                }
            }
            let _ = progress.send(LoadMsg::Progress {
                side: which,
                done: 1,
                total,
            });
            (ix, td)
        }));
    }

    let mut indexed = Vec::with_capacity(handles.len());
    for h in handles {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        let pair = h.await.map_err(|e| e.to_string())?;
        indexed.push(pair);
    }
    indexed.sort_by_key(|(ix, _)| *ix);
    let tables: Vec<TableDef> = indexed.into_iter().map(|(_, t)| t).collect();

    let no_struct = struct_unsupported.load(Ordering::Relaxed);
    let dialect = locus_core::connection::engine::spec(s.conn.kind).copy_dialect;
    let is_mariadb = version
        .as_deref()
        .is_some_and(|v| v.to_ascii_lowercase().contains("mariadb"));
    let version_known = dialect != locus_core::util::copyfmt::Dialect::Mysql || version.is_some();
    let caps = if no_struct {
        SchemaCaps {
            defaults: false,
            auto_increment: false,
            indexes: false,
            foreign_keys: fk_map.is_some(),
            checks: false,
            comments: false,
        }
    } else {
        SchemaCaps {
            comments: dialect != locus_core::util::copyfmt::Dialect::Sqlite,
            ..SchemaCaps::default()
        }
    };
    let note = no_struct.then(|| t!("schema_compare.no_detail_support").into_owned());

    Ok((
        SchemaSnapshot {
            schema: s.schema.clone(),
            tables,
            caps,
            dialect: Some(dialect),
            is_mariadb,
            version_known,
            truncated: sc.truncated,
            fk_error,
            note,
        },
        version,
    ))
}
