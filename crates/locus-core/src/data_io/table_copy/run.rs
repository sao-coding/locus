//! Streaming, cancellable, bounded-memory table copy engine runner.
//!
//! Reads from the source [`Driver`] via a bounded `QueryHandle` channel
//! (reusing [`crate::data_io::export_stream::Cancel`]), converts each batch to
//! bound [`Param`] values (including `Param::Bytes` for binary columns and
//! exact UTC conversion for `with_tz` timestamps written to offset-free
//! targets), and writes to the target on one pinned session using savepoints
//! and the [`OnError`] / [`TxScope`] policies from [`crate::data_io::import`].
//!
//! Never executes `DROP TABLE` or `TRUNCATE TABLE` on the target.

use super::sqlgen::{self, cell_to_param};
use super::{
    CopyMode, CopyOptions, CopyProgress, GatedTarget, MultiTableReport, TableCopyPlan,
    TableCopyReport,
};
use crate::connection::store::DbKind;
use crate::data_io::export_stream::Cancel;
use crate::data_io::import::{OnError, RowError, TxScope};
use crate::query::apply::exec;
use crate::query::txn;
use db_core::{DbError, Driver, Outcome, Param, QueryEvent, QueryOptions};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

const KEEP_ERRORS: usize = 500;

struct RowData {
    /// 1-based ordinal row number in the source stream.
    row_num: u64,
    params: Vec<Param>,
}

struct WriteCtx<'a> {
    session: &'a dyn Driver,
    engine: DbKind,
    table_q: String,
    cols: Vec<(String, super::types::NeutralType)>,
    per_stmt: usize,
}

fn err_msg(e: &DbError) -> String {
    match e.code {
        Some(c) => format!("[{c}] {}", e.message),
        None => e.message.clone(),
    }
}

fn same_local_file(a: Option<&Path>, b: Option<&Path>) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return false;
    };
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

impl WriteCtx<'_> {
    async fn insert(&self, rows: &[RowData]) -> Result<(), String> {
        let sql = sqlgen::insert_sql(self.engine, &self.table_q, &self.cols, rows.len());
        let params: Vec<Param> = rows.iter().flat_map(|r| r.params.iter().cloned()).collect();
        exec(self.session, sql, params)
            .await
            .map(|_| ())
            .map_err(|e| err_msg(&e))
    }

    async fn rollback_to(&self, name: &str, cause: &str) -> Result<(), String> {
        self.control(&txn::rollback_to_sql(self.engine, name))
            .await
            .map_err(|e| match self.engine {
                // Some SQL Server errors abort the whole transaction and its savepoints.
                DbKind::SqlServer => cause.to_string(),
                _ => e,
            })
    }

    async fn control(&self, sql: &str) -> Result<(), String> {
        exec(self.session, sql.to_string(), Vec::new())
            .await
            .map(|_| ())
            .map_err(|e| err_msg(&e))
    }
}

fn record_error(errors: &mut Vec<RowError>, count: &mut u64, row_num: u64, message: String) {
    *count += 1;
    if errors.len() < KEEP_ERRORS {
        errors.push(RowError {
            line: row_num,
            message,
        });
    }
}

fn progress_snapshot(rep: &TableCopyReport, start: Instant) -> CopyProgress {
    let elapsed = start.elapsed();
    let secs = elapsed.as_secs_f64().max(0.001);
    CopyProgress {
        rows_read: rep.rows_read,
        rows_written: rep.rows_written,
        rows_committed: rep.rows_committed,
        rows_skipped: rep.rows_skipped,
        elapsed,
        rows_per_sec: rep.rows_read as f64 / secs,
    }
}

/// Copies one table according to a pre-computed [`TableCopyPlan`].
///
/// **Production gate requirement:** the caller MUST check the target
/// connection through the Production gate before constructing `gated` with
/// [`GatedTarget::after_production_gate`]. This function never drops or
/// truncates the target table.
pub async fn copy_table(
    source_driver: &dyn Driver,
    target_driver: &dyn Driver,
    plan: &TableCopyPlan,
    gated: &GatedTarget,
    options: &CopyOptions,
    cancel: &Cancel,
    mut progress: impl FnMut(CopyProgress) + Send,
) -> TableCopyReport {
    let start = Instant::now();
    let mut rep = TableCopyReport {
        source: plan.source.clone(),
        target: plan.target.clone(),
        ..Default::default()
    };
    let mut error_count = 0u64;

    let res = copy_inner(
        source_driver,
        target_driver,
        plan,
        gated,
        options,
        cancel,
        &mut progress,
        &mut rep,
        &mut error_count,
        start,
    )
    .await;

    if let Err(e) = res {
        if rep.cancelled || cancel.is_cancelled() {
            rep.cancelled = true;
            rep.fatal = None;
        } else {
            rep.fatal = Some(e);
        }
    }
    rep.rows_skipped = error_count.saturating_sub(
        if rep.fatal.is_some() && options.on_error == OnError::Stop {
            1
        } else {
            0
        },
    );
    rep.elapsed = start.elapsed();
    progress(progress_snapshot(&rep, start));
    rep
}

/// Copies multiple tables sequentially using their pre-computed plans.
///
/// **Production gate requirement:** the caller MUST check the target
/// connection through the Production gate before constructing each
/// [`GatedTarget`]. Stops starting new tables once `cancel` is triggered.
pub async fn copy_tables(
    source_driver: &dyn Driver,
    target_driver: &dyn Driver,
    plans: &[(&TableCopyPlan, GatedTarget)],
    options: &CopyOptions,
    cancel: &Cancel,
    mut progress: impl FnMut(usize, &TableCopyPlan, CopyProgress) + Send,
) -> MultiTableReport {
    let start = Instant::now();
    let mut out = MultiTableReport::default();
    for (idx, (plan, gated)) in plans.iter().enumerate() {
        if cancel.is_cancelled() {
            out.cancelled = true;
            break;
        }
        let rep = copy_table(
            source_driver,
            target_driver,
            plan,
            gated,
            options,
            cancel,
            |p| progress(idx, plan, p),
        )
        .await;
        out.total_read += rep.rows_read;
        out.total_written += rep.rows_written;
        out.total_committed += rep.rows_committed;
        out.total_skipped += rep.rows_skipped;
        if rep.cancelled {
            out.cancelled = true;
        }
        let stop = rep.cancelled || (rep.fatal.is_some() && options.on_error == OnError::Stop);
        out.tables.push(rep);
        if stop {
            break;
        }
    }
    out.elapsed = start.elapsed();
    out
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal helper carries the active copy state and callbacks"
)]
async fn copy_inner(
    source_driver: &dyn Driver,
    target_driver: &dyn Driver,
    plan: &TableCopyPlan,
    gated: &GatedTarget,
    options: &CopyOptions,
    cancel: &Cancel,
    progress: &mut (impl FnMut(CopyProgress) + Send),
    rep: &mut TableCopyReport,
    error_count: &mut u64,
    start: Instant,
) -> Result<(), String> {
    if !gated.matches(plan) {
        return Err("gated target does not match the copy plan".into());
    }
    if plan.columns.is_empty() {
        return Err("no column is mapped".into());
    }
    // Streaming a read while committing writes on the same SQLite file triggers
    // SQLITE_BUSY ("database is locked") in rollback-journal mode. Fail before
    // creating any target object.
    if plan.source_engine == DbKind::Sqlite
        && plan.target_engine == DbKind::Sqlite
        && same_local_file(
            source_driver.local_file_path(),
            target_driver.local_file_path(),
        )
    {
        return Err(
            "source and target point to the same SQLite file; streaming a read while writing would lock the database"
                .into(),
        );
    }
    if cancel.is_cancelled() {
        rep.cancelled = true;
        return Ok(());
    }

    let batch_size = options.batch_size.max(1);
    let session = target_driver.session().await.map_err(|e| err_msg(&e))?;
    let table_q = crate::data_io::import::sqlgen::qualified(
        plan.target_engine,
        plan.target.schema.as_deref(),
        &plan.target.table,
    );
    let cols: Vec<(String, super::types::NeutralType)> = plan
        .columns
        .iter()
        .map(|c| (c.target_name.clone(), c.target_neutral.clone()))
        .collect();
    let cx = WriteCtx {
        session: &*session,
        engine: plan.target_engine,
        table_q,
        per_stmt: sqlgen::batch_rows_per_stmt(plan.target_engine, cols.len(), batch_size),
        cols,
    };

    // CREATE TABLE runs before any data transaction (MySQL/Oracle DDL implicitly commits).
    // Never drops or truncates the target table, even on error or cancel.
    if plan.mode == CopyMode::CreateNew {
        let ddl = plan
            .create_table_sql
            .as_deref()
            .ok_or_else(|| "missing CREATE TABLE SQL in CreateNew plan".to_string())?;
        cx.control(ddl).await?;
        rep.table_created = true;
    }

    let single = options.scope == TxScope::Single;
    if single {
        cx.control(txn::begin_sql(cx.engine)).await?;
    }

    // Stream rows from the source with bounded channel backpressure.
    let mut handle = source_driver.query(
        plan.select_sql.clone(),
        QueryOptions {
            batch_rows: batch_size,
            ..Default::default()
        },
    );
    cancel.attach(handle.canceller());
    if cancel.is_cancelled() {
        handle.cancel();
    }

    let mut pending: Vec<RowData> = Vec::with_capacity(batch_size);
    let mut last_report = Instant::now();
    let mut fatal: Option<String> = None;
    let mut stream_outcome: Option<Outcome> = None;
    let mut saw_columns = false;

    'stream: loop {
        let Some(ev) = handle.next().await else {
            stream_outcome = Some(Outcome::Failed(DbError::new(
                db_core::ErrorKind::Internal,
                "the source query stream ended without a result",
            )));
            break;
        };
        match ev {
            QueryEvent::Started { .. } | QueryEvent::Notice { .. } => {}
            QueryEvent::Columns(meta) => {
                if saw_columns {
                    handle.cancel();
                    continue;
                }
                saw_columns = true;
                if meta.len() != plan.columns.len() {
                    fatal = Some(format!(
                        "source returned {} columns, plan expects {}",
                        meta.len(),
                        plan.columns.len()
                    ));
                    handle.cancel();
                }
            }
            QueryEvent::Affected { .. } => {
                fatal = Some("source query returned no rows".into());
                handle.cancel();
            }
            QueryEvent::Batch(batch) => {
                if fatal.is_some() {
                    continue;
                }
                let nrows = batch.rows();
                let ncols = batch.columns();
                if ncols != plan.columns.len() {
                    fatal = Some(format!(
                        "source batch has {} columns, plan expects {}",
                        ncols,
                        plan.columns.len()
                    ));
                    handle.cancel();
                    continue;
                }
                for r in 0..nrows {
                    if cancel.is_cancelled() {
                        rep.cancelled = true;
                        handle.cancel();
                        break 'stream;
                    }
                    rep.rows_read += 1;
                    let row_num = rep.rows_read;
                    let mut params = Vec::with_capacity(ncols);
                    let mut conv_err = None;
                    for c in 0..ncols {
                        let cp = &plan.columns[c];
                        match cell_to_param(
                            plan.target_engine,
                            &cp.source_neutral,
                            &cp.target_neutral,
                            batch.cell(r, c),
                        ) {
                            Ok(p) => params.push(p),
                            Err(msg) => {
                                conv_err = Some(format!("column '{}': {msg}", cp.source_name));
                                break;
                            }
                        }
                    }
                    if let Some(msg) = conv_err {
                        record_error(&mut rep.errors, error_count, row_num, msg.clone());
                        if options.on_error == OnError::Stop {
                            fatal = Some(format!("row {row_num}: {msg}"));
                            handle.cancel();
                            pending.clear();
                            break 'stream;
                        }
                        continue;
                    }
                    pending.push(RowData { row_num, params });
                    if pending.len() >= batch_size {
                        if let Err(e) = flush_batch(
                            &cx,
                            &pending,
                            single,
                            options.on_error,
                            &mut rep.errors,
                            error_count,
                            &mut rep.rows_written,
                            &mut rep.rows_committed,
                        )
                        .await
                        {
                            if cancel.is_cancelled() {
                                rep.cancelled = true;
                            } else {
                                fatal = Some(e);
                            }
                            handle.cancel();
                            pending.clear();
                            break 'stream;
                        }
                        pending.clear();
                        if last_report.elapsed() >= Duration::from_millis(200) {
                            rep.rows_skipped = *error_count;
                            progress(progress_snapshot(rep, start));
                            last_report = Instant::now();
                        }
                    }
                }
                if cancel.is_cancelled() {
                    rep.cancelled = true;
                    handle.cancel();
                    break 'stream;
                }
            }
            QueryEvent::Finished(o) => {
                stream_outcome = Some(o);
                break;
            }
        }
    }

    cancel.detach();
    drop(handle);

    // If the user cancelled, report cancelled even if the driver surfaced Failed
    // (e.g. SQLITE_INTERRUPT, ORA-01013, PostgreSQL 57014).
    if cancel.is_cancelled() {
        rep.cancelled = true;
        fatal = None;
    }

    if !rep.cancelled && fatal.is_none() {
        match stream_outcome {
            Some(Outcome::Done { .. }) => {
                if !pending.is_empty()
                    && let Err(e) = flush_batch(
                        &cx,
                        &pending,
                        single,
                        options.on_error,
                        &mut rep.errors,
                        error_count,
                        &mut rep.rows_written,
                        &mut rep.rows_committed,
                    )
                    .await
                {
                    if cancel.is_cancelled() {
                        rep.cancelled = true;
                    } else {
                        fatal = Some(e);
                    }
                }
            }
            Some(Outcome::Cancelled) => {
                rep.cancelled = true;
            }
            Some(Outcome::Failed(e)) => {
                fatal = Some(err_msg(&e));
            }
            None => {
                fatal = Some("the source query stream ended unexpectedly".into());
            }
        }
    }
    pending.clear();

    if single {
        if fatal.is_some() || rep.cancelled {
            let _ = cx.control(txn::ROLLBACK).await;
            rep.rolled_back = true;
            rep.rows_committed = 0;
        } else if let Err(e) = cx.control(txn::COMMIT).await {
            let _ = cx.control(txn::ROLLBACK).await;
            rep.rolled_back = true;
            rep.rows_committed = 0;
            fatal = Some(e);
        } else {
            rep.rows_committed = rep.rows_written;
        }
    }

    match fatal {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// Inserts one batch behind a savepoint. In `PerBatch` scope, wraps it in its
/// own transaction and updates `rows_committed` only after `COMMIT` succeeds.
#[expect(
    clippy::too_many_arguments,
    reason = "internal helper carries the active copy state and callbacks"
)]
async fn flush_batch(
    cx: &WriteCtx<'_>,
    batch: &[RowData],
    single: bool,
    on_error: OnError,
    errors: &mut Vec<RowError>,
    error_count: &mut u64,
    rows_written: &mut u64,
    rows_committed: &mut u64,
) -> Result<(), String> {
    if !single {
        cx.control(txn::begin_sql(cx.engine)).await?;
    }
    let mut added = 0u64;
    let res = flush_rows(cx, batch, on_error, errors, error_count, &mut added).await;
    if !single {
        match &res {
            Ok(()) => {
                if let Err(e) = cx.control(txn::COMMIT).await {
                    let _ = cx.control(txn::ROLLBACK).await;
                    return Err(e);
                }
                *rows_written += added;
                *rows_committed += added;
            }
            Err(_) => {
                let _ = cx.control(txn::ROLLBACK).await;
            }
        }
    } else {
        *rows_written += added;
    }
    res
}

async fn flush_rows(
    cx: &WriteCtx<'_>,
    batch: &[RowData],
    on_error: OnError,
    errors: &mut Vec<RowError>,
    error_count: &mut u64,
    added: &mut u64,
) -> Result<(), String> {
    cx.control(&txn::savepoint_sql(cx.engine, "locus_cp"))
        .await?;
    let mut failed = None;
    for chunk in batch.chunks(cx.per_stmt) {
        if let Err(m) = cx.insert(chunk).await {
            failed = Some(m);
            break;
        }
    }
    let Some(cause) = failed else {
        *added += batch.len() as u64;
        return Ok(());
    };
    cx.rollback_to("locus_cp", &cause).await?;
    for r in batch {
        cx.control(&txn::savepoint_sql(cx.engine, "locus_cp_r"))
            .await?;
        match cx.insert(std::slice::from_ref(r)).await {
            Ok(()) => *added += 1,
            Err(m) => {
                if let Err(e) = cx.rollback_to("locus_cp_r", &m).await {
                    record_error(errors, error_count, r.row_num, e.clone());
                    return Err(format!("row {}: {e}", r.row_num));
                }
                record_error(errors, error_count, r.row_num, m.clone());
                if on_error == OnError::Stop {
                    return Err(format!("row {}: {m}", r.row_num));
                }
            }
        }
    }
    Ok(())
}

/// Convenience helper: wraps `Arc<Cancel>` creation.
pub fn new_cancel() -> Arc<Cancel> {
    Arc::new(Cancel::default())
}
