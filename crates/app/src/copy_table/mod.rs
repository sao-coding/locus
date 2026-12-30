//! "Copy to…" on a table: copies one or more tables, rows included, to another
//! connection. One dialog: the target and what changes on the way, then the progress,
//! then the result. Types, SQL and the copy itself are
//! `locus_core::data_io::table_copy`. The write passes the Production gate first.
use crate::connections::compare::{Side, driver_of};
use crate::connections::meta::Badge;
use crate::shell::scale::*;
use crate::shell::*;
use locus_core::connection::db::{DbObjectKind, Driver as _, ObjectKind};
use locus_core::connection::driver::DriverHandle;
use locus_core::data_io::table_copy::{
    self, Cancel, CopyMode, CopyOptions, CopyProgress, GatedTarget, MultiTableReport, OnError,
    TableCopyPlan, TableCopySpec, TableRef,
};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::rc::Rc;

mod render;
#[cfg(test)]
mod tests;
mod text;

/// Tables listed at once; the search field finds the others.
const LIST_CAP: u32 = 200;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Setup,
    Running,
    Done,
}

/// What is known about one table for the chosen target.
enum Planned {
    Reading,
    Ready(Box<Ready>),
    Failed(String),
}

#[derive(Clone)]
struct Ready {
    plan: TableCopyPlan,
    /// The source server's estimate.
    rows: Option<u64>,
}

struct Target {
    conn: SavedConnection,
    badge: Badge,
}

/// Table being copied and the counts of each table so far.
#[derive(Clone, Default)]
struct Live {
    at: usize,
    counts: Vec<CopyProgress>,
}

pub(crate) struct CopyTables {
    wb: WeakEntity<Locus>,
    rt: tokio::runtime::Handle,
    source: Target,
    src: Arc<DriverHandle>,
    src_schema: String,
    targets: Vec<Target>,
    target: Option<usize>,
    /// The target's driver, once it is connected.
    tgt: Option<Arc<DriverHandle>>,
    schemas: Vec<String>,
    tgt_schema: Option<String>,
    tables: Vec<String>,
    /// The schema has more tables than are listed.
    more: bool,
    filter: Entity<InputState>,
    /// The tables to copy, in the order they were chosen.
    picked: Vec<String>,
    /// The table shown on the right.
    current: String,
    plans: HashMap<String, Planned>,
    /// Counts target changes and searches: a late answer for an earlier one is dropped.
    epoch: u64,
    search: u64,
    err: Option<String>,
    skip_errors: bool,
    show_sql: bool,
    step: Step,
    /// The tables of the run, as the user confirmed them.
    run: Vec<Ready>,
    live: Live,
    cancel: Arc<Cancel>,
    stopping: bool,
    report: Option<MultiTableReport>,
    /// The dialog is closed and the copy goes on.
    hidden: bool,
    _subs: Vec<Subscription>,
}

/// Shows `me`: a new one, or the running copy again.
fn show(me: Entity<CopyTables>, window: &mut Window, cx: &mut App) {
    me.update(cx, |m, _| m.hidden = false);
    window.open_pop_dialog(cx, move |dialog, _, cx| {
        let t = crate::shell::theme::tokens(cx);
        let w = match me.read(cx).step {
            Step::Setup => W_DLG_L,
            _ => W_DLG_M,
        };
        let closing = me.clone();
        dialog
            .close_button(false)
            .p_0()
            .w(px(w))
            .rounded(px(R_SURFACE))
            .border_color(t.ln2)
            .overflow_hidden()
            .child(me.clone())
            // Enter presses the focused button only.
            .on_ok(|_, _, _| false)
            .on_close(move |_, _, cx| closing.update(cx, |m, cx| m.closed(cx)))
    });
}

impl Locus {
    /// Opens the dialog with `table` chosen, or the copy that is still running.
    pub(crate) fn open_copy_table(
        &mut self,
        conn_id: String,
        schema: String,
        table: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(running) = self
            .copying
            .as_ref()
            .filter(|c| c.read(cx).step == Step::Running)
        {
            show(running.clone(), window, cx);
            return;
        }
        let Some(conn) = self.conns.iter().find(|c| c.id == conn_id).cloned() else {
            return;
        };
        let Some(src) = self.pool.open_driver(&conn_id) else {
            crate::shell::toast::show(t!("error.no_connection").to_string(), cx);
            return;
        };
        let target = |c: &SavedConnection| Target {
            conn: c.clone(),
            badge: self.badge_of(c, cx),
        };
        let source = target(&conn);
        let targets: Vec<Target> = self
            .conns
            .iter()
            .filter(|c| locus_core::connection::engine::spec(c.kind).is_sql && !c.refuses_writes())
            .map(target)
            .collect();
        let (wb, rt) = (cx.entity().downgrade(), self.pool.rt().clone());
        let me =
            cx.new(|cx| CopyTables::new(wb, rt, source, src, schema, table, targets, window, cx));
        self.copying = Some(me.clone());
        show(me, window, cx);
    }
}

impl CopyTables {
    #[expect(clippy::too_many_arguments, reason = "one caller, all of it needed")]
    fn new(
        wb: WeakEntity<Locus>,
        rt: tokio::runtime::Handle,
        source: Target,
        src: Arc<DriverHandle>,
        src_schema: String,
        table: String,
        targets: Vec<Target>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("tcopy.search").to_string()));
        let sub = cx.subscribe(&filter, |this, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.load_tables(cx);
            }
        });
        let mut me = Self {
            wb,
            rt,
            source,
            src,
            src_schema,
            targets,
            target: None,
            tgt: None,
            schemas: Vec::new(),
            tgt_schema: None,
            tables: vec![table.clone()],
            more: false,
            filter,
            picked: vec![table.clone()],
            current: table,
            plans: HashMap::new(),
            epoch: 0,
            search: 0,
            err: None,
            skip_errors: false,
            show_sql: false,
            step: Step::Setup,
            run: Vec::new(),
            live: Live::default(),
            cancel: table_copy::new_cancel(),
            stopping: false,
            report: None,
            hidden: false,
            _subs: vec![sub],
        };
        me.load_tables(cx);
        me
    }

    /// Reads the source's tables whose name contains the searched text.
    fn load_tables(&mut self, cx: &mut Context<Self>) {
        self.search += 1;
        let (search, src, schema) = (self.search, self.src.clone(), self.src_schema.clone());
        let text = self.filter.read(cx).value().trim().to_string();
        let searching = !text.is_empty();
        let task = self.rt.spawn(async move {
            let cat = src.catalog()?;
            cat.list_page(
                &schema,
                DbObjectKind::Table,
                searching.then_some(text.as_str()),
                LIST_CAP,
            )
            .await
            .ok()
        });
        cx.spawn(async move |this, cx| {
            let Ok(Some(page)) = task.await else { return };
            let _ = this.update(cx, |this, cx| {
                if this.search != search {
                    return;
                }
                this.more = page
                    .total
                    .map_or(page.entries.len() >= LIST_CAP as usize, |n| {
                        n > page.entries.len() as u64
                    });
                this.tables = page.entries.into_iter().map(|e| e.name).collect();
                if !searching {
                    // The chosen tables stay in sight in a schema with more than are listed.
                    for p in this.picked.iter().rev() {
                        if !this.tables.contains(p) {
                            this.tables.insert(0, p.clone());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A target was chosen: connect to it and read its schemas.
    fn choose_target(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(id) = self.targets.get(ix).map(|t| t.conn.id.clone()) else {
            return;
        };
        let side = self
            .wb
            .update(cx, |wb, _| wb.compare_side((id, String::new())))
            .ok()
            .flatten();
        let Some(side) = side else { return };
        self.target = Some(ix);
        self.tgt = None;
        self.schemas.clear();
        self.tgt_schema = None;
        self.reset_plans();
        let (epoch, rt) = (self.epoch, self.rt.clone());
        let task = self.rt.spawn(async move { read_target(side, rt).await });
        cx.spawn(async move |this, cx| {
            let res = task.await.unwrap_or_else(|e| Err(e.to_string()));
            let _ = this.update(cx, |this, cx| {
                if this.epoch != epoch {
                    return;
                }
                match res {
                    Ok((driver, schemas, schema)) => {
                        this.tgt = Some(driver);
                        this.schemas = schemas;
                        this.choose_schema(schema, cx);
                    }
                    Err(e) => this.err = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn choose_schema(&mut self, schema: String, cx: &mut Context<Self>) {
        self.tgt_schema = Some(schema);
        self.reset_plans();
        for table in self.picked.clone() {
            self.plan(table, cx);
        }
        self.plan(self.current.clone(), cx);
        cx.notify();
    }

    fn reset_plans(&mut self) {
        self.epoch += 1;
        self.plans.clear();
        self.err = None;
    }

    /// Shows `table` on the right.
    fn show_table(&mut self, table: String, cx: &mut Context<Self>) {
        self.current = table.clone();
        self.plan(table, cx);
        cx.notify();
    }

    fn pick(&mut self, table: String, on: bool, cx: &mut Context<Self>) {
        self.picked.retain(|p| *p != table);
        if on {
            self.picked.push(table.clone());
        }
        self.show_table(table, cx);
    }

    /// Reads `table` and works out how it lands on the target (once per target).
    fn plan(&mut self, table: String, cx: &mut Context<Self>) {
        let (Some(tgt), Some(schema)) = (self.tgt.clone(), self.tgt_schema.clone()) else {
            return;
        };
        if matches!(
            self.plans.get(&table),
            Some(Planned::Reading | Planned::Ready(_))
        ) {
            return;
        }
        self.plans.insert(table.clone(), Planned::Reading);
        let same_place = self
            .target
            .and_then(|i| self.targets.get(i))
            .is_some_and(|t| t.conn.id == self.source.conn.id && schema == self.src_schema);
        let (epoch, src, src_schema) = (self.epoch, self.src.clone(), self.src_schema.clone());
        let name = table.clone();
        let task = self
            .rt
            .spawn(async move { plan_one(&src, src_schema, &tgt, schema, name, same_place).await });
        cx.spawn(async move |this, cx| {
            let res = task.await.unwrap_or_else(|e| Err(e.to_string()));
            let _ = this.update(cx, |this, cx| {
                if this.epoch != epoch {
                    return;
                }
                let planned = match res {
                    Ok(r) => Planned::Ready(Box::new(r)),
                    Err(e) => Planned::Failed(e),
                };
                this.plans.insert(table, planned);
                cx.notify();
            });
        })
        .detach();
    }

    /// The chosen tables with their plans, or `None` while one is missing or failed.
    fn ready(&self) -> Option<Vec<Ready>> {
        if self.picked.is_empty() {
            return None;
        }
        self.picked
            .iter()
            .map(|p| match self.plans.get(p) {
                Some(Planned::Ready(r)) => Some((**r).clone()),
                _ => None,
            })
            .collect()
    }

    fn target_locked(&self, cx: &App) -> bool {
        let Some(t) = self.target.and_then(|i| self.targets.get(i)) else {
            return false;
        };
        self.wb
            .upgrade()
            .is_some_and(|wb| wb.read(cx).conn_locked(&t.conn))
    }

    /// Copy pressed: unlock when the target is locked, then the Production gate, then run.
    fn request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(run) = self.ready() else { return };
        let Some(conn) = self
            .target
            .and_then(|i| self.targets.get(i))
            .map(|t| t.conn.clone())
        else {
            return;
        };
        let sql = preview_sql(&run);
        let me = cx.entity();
        let go: crate::prod::Cont = Rc::new(move |_, window, cx| {
            let run = run.clone();
            me.update(cx, |m, cx| m.begin(run, window, cx));
        });
        let g = crate::prod::Gated {
            tab: None,
            conn: conn.clone(),
            classified: Locus::classify_run(&sql),
            preview: sql,
            go,
        };
        let locked = self.target_locked(cx);
        let wb = self.wb.clone();
        // After this update: the gate may go on at once, and that updates this dialog.
        window.defer(cx, move |window, cx| {
            let _ = wb.update(cx, |wb, cx| {
                if locked {
                    let then: crate::prod::Cont =
                        Rc::new(move |wb, window, cx| wb.gate(g.clone(), window, cx));
                    wb.open_unlock(conn.id.clone(), Some(then), window, cx);
                } else {
                    wb.gate(g, window, cx);
                }
            });
        });
    }

    fn begin(&mut self, run: Vec<Ready>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tgt) = self.tgt.clone() else { return };
        if self.step == Step::Running {
            return;
        }
        self.step = Step::Running;
        self.stopping = false;
        self.report = None;
        self.cancel = table_copy::new_cancel();
        self.live = Live {
            at: 0,
            counts: vec![CopyProgress::default(); run.len()],
        };
        self.run = run.clone();
        let shared = Arc::new(Mutex::new(self.live.clone()));
        let (src, cancel, sink) = (self.src.clone(), self.cancel.clone(), shared.clone());
        let options = CopyOptions {
            on_error: if self.skip_errors {
                OnError::Skip
            } else {
                OnError::Stop
            },
            ..CopyOptions::default()
        };
        let mut handle = self.rt.spawn(async move {
            let plans: Vec<_> = run
                .iter()
                .map(|r| (&r.plan, GatedTarget::after_production_gate(&r.plan)))
                .collect();
            table_copy::copy_tables(&*src, &*tgt, &plans, &options, &cancel, |i, _, p| {
                let mut live = sink.lock();
                live.at = i;
                if let Some(slot) = live.counts.get_mut(i) {
                    *slot = p;
                }
            })
            .await
        });
        // Held by the task, so that the copy ends and reports with the dialog closed too.
        let me = cx.entity();
        cx.spawn_in(window, async move |_, cx| {
            while !handle.is_finished() {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let live = shared.lock().clone();
                me.update(cx, |m, cx| {
                    m.live = live;
                    cx.notify();
                });
            }
            let res = (&mut handle).await.map_err(|e| e.to_string());
            let _ = me.update_in(cx, |m, window, cx| m.finished(res, window, cx));
        })
        .detach();
        cx.notify();
    }

    fn finished(
        &mut self,
        res: Result<MultiTableReport, String>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step = Step::Done;
        match res {
            Ok(r) => self.report = Some(r),
            Err(e) => self.err = Some(e),
        }
        if let Some(id) = self
            .target
            .and_then(|i| self.targets.get(i))
            .map(|t| t.conn.id.clone())
        {
            let _ = self.wb.update(cx, |wb, cx| {
                wb.after_run(&id, cx);
                wb.objects
                    .update(cx, |tree, cx| tree.refresh_after_ddl(&id, cx));
            });
        }
        if self.hidden {
            let me = cx.entity();
            crate::shell::toast::show_action(
                self.result_title(),
                t!("tcopy.view").to_string(),
                move |window, cx| show(me.clone(), window, cx),
                cx,
            );
        }
        cx.notify();
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.stopping = true;
        self.cancel.cancel();
        cx.notify();
    }

    /// The dialog closed, by a button or Escape. A running copy goes on.
    fn closed(&mut self, cx: &mut Context<Self>) {
        self.hidden = true;
        if self.step == Step::Running {
            let me = cx.entity();
            crate::shell::toast::show_action(
                t!("tcopy.goes_on").to_string(),
                t!("tcopy.view").to_string(),
                move |window, cx| show(me.clone(), window, cx),
                cx,
            );
        }
    }

    /// Opens the last table that got rows.
    fn open_target(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self
            .target
            .and_then(|i| self.targets.get(i))
            .map(|t| t.conn.id.clone())
        else {
            return;
        };
        let Some(t) = self.run.first().map(|r| r.plan.target.clone()) else {
            return;
        };
        window.close_dialog(cx);
        let _ = self.wb.update(cx, |wb, cx| {
            wb.open_table_view(id, t.schema.unwrap_or_default(), t.table, window, cx)
        });
    }
}

/// The server's own schemas, where nobody's tables belong.
fn is_system_schema(engine: locus_core::connection::store::DbKind, name: &str) -> bool {
    use locus_core::connection::store::DbKind;
    let own: &[&str] = match engine {
        DbKind::Mysql => &["information_schema", "mysql", "performance_schema", "sys"],
        DbKind::Postgres => &["information_schema", "pg_catalog", "pg_toast"],
        DbKind::SqlServer => &["information_schema", "sys"],
        DbKind::Oracle => &["sys"],
        DbKind::Sqlite | DbKind::Redis => &[],
    };
    own.iter().any(|s| s.eq_ignore_ascii_case(name))
}

/// Connects, lists the schemas and picks the one to start with.
async fn read_target(
    side: Side,
    rt: tokio::runtime::Handle,
) -> Result<(Arc<DriverHandle>, Vec<String>, String), String> {
    let d = driver_of(&side, &rt).await.map_err(|e| e.message)?;
    let cat = d
        .catalog()
        .ok_or_else(|| t!("objects.not_available").into_owned())?;
    let mut schemas = cat.schemas().await.map_err(|e| e.message)?;
    schemas.retain(|s| !is_system_schema(d.engine_kind(), s));
    let own = cat.current_schema().await.ok().flatten();
    let first = own
        .filter(|s| !s.is_empty())
        .or_else(|| schemas.first().cloned())
        .unwrap_or_default();
    Ok((d, schemas, first))
}

/// The plan of one table: a new table on the target, or the rows added to the table that
/// is already there under that name.
async fn plan_one(
    src: &DriverHandle,
    src_schema: String,
    tgt: &DriverHandle,
    tgt_schema: String,
    table: String,
    same_place: bool,
) -> Result<Ready, String> {
    let named = |s: &str| (!s.is_empty()).then(|| s.to_string());
    let mut spec = TableCopySpec {
        source_engine: src.engine_kind(),
        source: TableRef::new(named(&src_schema), table.clone()),
        target_engine: tgt.engine_kind(),
        target: TableRef::new(named(&tgt_schema), table.clone()),
        mode: CopyMode::CreateNew,
        columns: None,
        where_clause: None,
    };
    if same_place {
        return Err(t!("tcopy.same_table").into_owned());
    }
    let mut plan = table_copy::inspect_and_plan(src, Some(tgt), &spec)
        .await
        .map_err(|e| e.message)?;
    // The plan may have folded the name (Oracle: upper case).
    let name = plan.target.table.clone();
    let cat = tgt
        .catalog()
        .ok_or_else(|| t!("objects.not_available").into_owned())?;
    let there = cat
        .objects_by_prefix(&tgt_schema, &name, 50)
        .await
        .map_err(|e| e.message)?
        .objects
        .into_iter()
        .find(|o| o.name == name);
    if let Some(o) = there {
        if o.kind != ObjectKind::Table {
            return Err(t!("tcopy.name_taken", name = name).into_owned());
        }
        spec.target.table = name;
        spec.mode = CopyMode::Append;
        plan = table_copy::inspect_and_plan(src, Some(tgt), &spec)
            .await
            .map_err(|e| e.message)?;
    }
    let rows = table_copy::estimated_rows(src, src.engine_kind(), &src_schema, &table).await;
    Ok(Ready { plan, rows })
}

/// What the Production dialogs and the audit log show.
fn preview_sql(run: &[Ready]) -> String {
    let mut out = String::new();
    for r in run {
        if let Some(c) = &r.plan.create_table_sql {
            out.push_str(c);
            out.push_str(";\n");
        }
        let q = locus_core::data_io::import::sqlgen::qualified(
            r.plan.target_engine,
            r.plan.target.schema.as_deref(),
            &r.plan.target.table,
        );
        out.push_str(&format!("INSERT INTO {q} (...) VALUES (...);\n"));
    }
    out
}
