//! "Compare structure" page tab: full-page schema comparison with side-by-side
//! differences, checkbox selection, risk warnings, and sync SQL preview.
//! Read-only: "Open in new query" hands the generated SQL to a new query tab
//! on the target connection without ever running it.

pub(crate) mod load;
mod ops;
mod render;
#[cfg(test)]
mod tests;

use crate::shell::*;
use locus_core::connection::schema_diff::{DiffItem, DiffStatus, SchemaCompare, TableCompare};
use locus_core::connection::store::{DbKind, Env};
use locus_core::query::alter_columns::MysqlCaps;
use locus_core::query::schema_sync::{self, SyncPlan};
use locus_core::util::copyfmt::Dialect;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

/// Persisted spec stored as JSON in `TabData::sql`. On restart the page restores
/// these choices without connecting to any database.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CompareSpec {
    #[serde(default)]
    pub source: Option<(String, String)>,
    #[serde(default)]
    pub target: Option<(String, String)>,
}

impl CompareSpec {
    pub fn from_json(s: &str) -> Self {
        serde_json::from_str(s).unwrap_or_default()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// Connection info shown in the header pickers and popover.
#[derive(Clone)]
pub(crate) struct PickerConn {
    pub id: String,
    pub name: String,
    pub color: Hsla,
    pub env: Env,
    pub badge: crate::connections::meta::Badge,
}

#[derive(Clone)]
pub(crate) enum CachedSqlLine {
    Comment(String),
    Warning {
        text: String,
        danger: bool,
    },
    Sql {
        text: SharedString,
        runs: Vec<(std::ops::Range<usize>, HighlightStyle)>,
    },
}

#[derive(Clone, Debug)]
pub(crate) enum SchemaListState {
    Loading,
    Loaded(Vec<String>),
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PickerSide {
    Source,
    Target,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FilterMode {
    Diff,
    Same,
    All,
}

/// Events sent from `ComparePage` to the shell (`ops.rs`).
pub(crate) enum CompareEvent {
    /// Start reading both sides (shell resolves passwords and open slots lazily).
    Load {
        read_id: u64,
        source: (String, String),
        target: (String, String),
    },
    /// Load schemas of a connection when the user expands it in the picker.
    RequestSchemas(String),
    /// Persisted `{ source, target }` changed.
    SpecChanged(String),
    /// Tab title should be updated.
    TitleChanged(String),
    /// Put generated sync SQL in a new query tab on target (NEVER run it).
    OpenSql { conn_id: String, sql: String },
}

pub(crate) struct ComparePage {
    pub(crate) source: Option<(String, String)>,
    pub(crate) target: Option<(String, String)>,
    pub(crate) conns: Vec<PickerConn>,
    pub(crate) conn_schemas: HashMap<String, SchemaListState>,
    pub(crate) loading: bool,
    pub(crate) restored_idle: bool,
    pub(crate) progress_src: (usize, usize),
    pub(crate) progress_tgt: (usize, usize),
    pub(crate) error: Option<String>,
    pub(crate) read_id: u64,
    pub(crate) cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub(crate) load_task: Option<Task<()>>,
    pub(crate) result: Option<SchemaCompare>,
    /// The exact `(source, target)` pair `result` was read for.
    pub(crate) result_pair: Option<((String, String), (String, String))>,
    pub(crate) source_kind: Option<DbKind>,
    pub(crate) target_kind: Option<DbKind>,
    pub(crate) target_mysql_caps: MysqlCaps,
    pub(crate) selected: HashSet<String>,
    pub(crate) cached_plan: SyncPlan,
    pub(crate) plan_dirty: bool,
    pub(crate) cached_sql: Vec<CachedSqlLine>,
    pub(crate) cached_sql_dark: Option<bool>,
    pub(crate) plain_mode: bool,
    pub(crate) current_table: Option<String>,
    pub(crate) filter: FilterMode,
    pub(crate) search: Entity<InputState>,
    pub(crate) search_text: String,
    pub(crate) show_same_items: bool,
    pub(crate) show_sql: bool,
    pub(crate) picker: Option<PickerSide>,
    pub(crate) picker_conn: Option<String>,
    pub(crate) rows_scroll: UniformListScrollHandle,
    pub(crate) grid_scroll: ScrollHandle,
    pub(crate) sql_scroll: ScrollHandle,
    pub(crate) focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl Drop for ComparePage {
    fn drop(&mut self) {
        if let Some(c) = self.cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
    }
}

impl EventEmitter<CompareEvent> for ComparePage {}

impl ComparePage {
    pub fn new(
        spec: CompareSpec,
        restored: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("schema_compare.search_ph").to_string())
        });
        let sub = cx.subscribe(&search, |this: &mut Self, input, ev: &InputEvent, cx| {
            if let InputEvent::Change = ev {
                this.search_text = input.read(cx).value().to_string();
                cx.notify();
            }
        });
        let has_both = spec.source.is_some() && spec.target.is_some();
        Self {
            source: spec.source,
            target: spec.target,
            conns: Vec::new(),
            conn_schemas: HashMap::new(),
            loading: false,
            // Restored tabs never auto-connect on startup; user clicks Refresh.
            restored_idle: restored && has_both,
            progress_src: (0, 0),
            progress_tgt: (0, 0),
            error: None,
            read_id: 0,
            cancel: None,
            load_task: None,
            result: None,
            result_pair: None,
            source_kind: None,
            target_kind: None,
            target_mysql_caps: MysqlCaps::default(),
            selected: HashSet::new(),
            cached_plan: SyncPlan::default(),
            plan_dirty: true,
            cached_sql: Vec::new(),
            cached_sql_dark: None,
            plain_mode: crate::settings::get(cx).compare_plain,
            current_table: None,
            filter: FilterMode::Diff,
            search,
            search_text: String::new(),
            show_same_items: false,
            show_sql: false,
            picker: None,
            picker_conn: None,
            rows_scroll: UniformListScrollHandle::new(),
            grid_scroll: ScrollHandle::new(),
            sql_scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            _subs: vec![sub],
        }
    }

    pub fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }

    pub fn set_conns(&mut self, conns: Vec<PickerConn>, cx: &mut Context<Self>) {
        self.conns = conns;
        cx.notify();
    }

    pub fn set_schemas(&mut self, conn_id: String, state: SchemaListState, cx: &mut Context<Self>) {
        self.conn_schemas.insert(conn_id, state);
        cx.notify();
    }

    pub fn conn_info(&self, id: &str) -> Option<&PickerConn> {
        self.conns.iter().find(|c| c.id == id)
    }

    pub fn side_label(&self, side: &(String, String)) -> String {
        let name = self
            .conn_info(&side.0)
            .map_or_else(|| side.0.as_str(), |c| c.name.as_str());
        if side.1.is_empty() {
            name.to_string()
        } else {
            format!("{name} · {}", side.1)
        }
    }

    pub fn target_dialect(&self) -> Option<Dialect> {
        match (self.source_kind, self.target_kind) {
            (Some(s), Some(t)) => schema_sync::sync_dialect(s, t).ok(),
            _ => None,
        }
    }

    /// Returns the loaded comparison ONLY when it matches the currently picked pair
    /// and no read is currently in flight.
    pub fn current_result(&self) -> Option<&SchemaCompare> {
        if self.loading {
            return None;
        }
        let (src, tgt) = (self.source.as_ref()?, self.target.as_ref()?);
        let (rs, rt) = self.result_pair.as_ref()?;
        (rs == src && rt == tgt).then_some(self.result.as_ref()?)
    }

    fn clear_result(&mut self) {
        self.result = None;
        self.result_pair = None;
        self.selected.clear();
        self.current_table = None;
        self.source_kind = None;
        self.target_kind = None;
        self.cached_plan = SyncPlan::default();
        self.plan_dirty = false;
        self.cached_sql.clear();
        self.cached_sql_dark = None;
    }

    fn invalidate_plan(&mut self) {
        self.plan_dirty = true;
        self.cached_sql_dark = None;
    }

    pub(crate) fn set_plain_mode(&mut self, plain: bool, cx: &mut Context<Self>) {
        if self.plain_mode == plain {
            return;
        }
        self.plain_mode = plain;
        crate::settings::update(cx, |s| s.compare_plain = plain);
        cx.notify();
    }

    /// Rebuilds syntax-highlighted SQL preview lines only when the plan or theme flips.
    pub(crate) fn ensure_sql_highlights(&mut self, dark: bool) {
        if self.cached_sql_dark == Some(dark) {
            return;
        }
        self.cached_sql_dark = Some(dark);
        self.cached_sql.clear();
        if !self.cached_plan.can_sync {
            return;
        }
        let src = self
            .source
            .as_ref()
            .map(|s| self.side_label(s).replace(['\r', '\n'], " "))
            .unwrap_or_default();
        let tgt = self
            .target
            .as_ref()
            .map(|s| self.side_label(s).replace(['\r', '\n'], " "))
            .unwrap_or_default();
        self.cached_sql.push(CachedSqlLine::Comment(format!(
            "-- {}",
            t!("schema_compare.sql_header", target = tgt, source = src)
        )));
        self.cached_sql.push(CachedSqlLine::Comment(format!(
            "-- {}",
            t!("schema_compare.sql_not_run")
        )));
        for st in &self.cached_plan.statements {
            if let Some(w) = &st.warning {
                let danger = st.bucket == 5 || st.bucket == 6;
                self.cached_sql.push(CachedSqlLine::Warning {
                    text: format!(
                        "-- {}",
                        t!(
                            "schema_compare.sql_warn",
                            msg = w.replace(['\r', '\n'], " ")
                        )
                    ),
                    danger,
                });
            }
            let sql = if st.sql.trim_end().ends_with(';') {
                st.sql.clone()
            } else {
                format!("{};", st.sql)
            };
            let text = SharedString::from(sql);
            let runs = crate::history::page::sql::highlight_runs(&text, dark);
            self.cached_sql.push(CachedSqlLine::Sql { text, runs });
        }
    }

    pub fn spec_json(&self) -> String {
        CompareSpec {
            source: self.source.clone(),
            target: self.target.clone(),
        }
        .to_json()
    }

    pub fn tab_title(&self) -> String {
        match (&self.source, &self.target) {
            (Some(s), Some(tg)) => {
                let sn = self
                    .conn_info(&s.0)
                    .map_or(s.1.as_str(), |c| c.name.as_str());
                let tn = self
                    .conn_info(&tg.0)
                    .map_or(tg.1.as_str(), |c| c.name.as_str());
                if sn == tn {
                    format!("{} → {}", s.1, tg.1)
                } else {
                    format!("{sn} → {tn}")
                }
            }
            (Some(s), None) => {
                let sn = self
                    .conn_info(&s.0)
                    .map_or(s.1.as_str(), |c| c.name.as_str());
                format!("{sn} · {}", s.1)
            }
            _ => t!("schema_compare.title").into_owned(),
        }
    }

    pub fn emit_meta(&mut self, cx: &mut Context<Self>) {
        cx.emit(CompareEvent::SpecChanged(self.spec_json()));
        cx.emit(CompareEvent::TitleChanged(self.tab_title()));
    }

    /// Cancels any active read. If `result_pair` does not match the current pair,
    /// clears stale data as well.
    pub fn cancel_load(&mut self, cx: &mut Context<Self>) {
        self.read_id = self.read_id.wrapping_add(1);
        if let Some(c) = self.cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
        self.load_task = None;
        self.loading = false;
        let matches = match (&self.source, &self.target, &self.result_pair) {
            (Some(s), Some(t), Some((rs, rt))) => s == rs && t == rt,
            _ => false,
        };
        if !matches {
            self.clear_result();
        }
        cx.notify();
    }

    /// Starts comparing the currently chosen source and target.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let (Some(src), Some(tgt)) = (self.source.clone(), self.target.clone()) else {
            return;
        };
        if let Some(c) = self.cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
        self.load_task = None;
        self.read_id = self.read_id.wrapping_add(1);
        let read_id = self.read_id;
        self.loading = true;
        self.restored_idle = false;
        self.error = None;
        self.progress_src = (0, 0);
        self.progress_tgt = (0, 0);
        self.invalidate_plan();
        cx.emit(CompareEvent::Load {
            read_id,
            source: src,
            target: tgt,
        });
        cx.notify();
    }

    pub fn set_side(&mut self, side: PickerSide, val: (String, String), cx: &mut Context<Self>) {
        let changed = match side {
            PickerSide::Source => self.source.as_ref() != Some(&val),
            PickerSide::Target => self.target.as_ref() != Some(&val),
        };
        match side {
            PickerSide::Source => self.source = Some(val),
            PickerSide::Target => self.target = Some(val),
        }
        self.picker = None;
        self.picker_conn = None;
        if changed {
            self.clear_result();
            self.error = None;
        }
        self.emit_meta(cx);
        if self.source.is_some() && self.target.is_some() {
            self.refresh(cx);
        } else {
            cx.notify();
        }
    }

    pub fn swap(&mut self, cx: &mut Context<Self>) {
        if self.source.is_none() && self.target.is_none() {
            return;
        }
        std::mem::swap(&mut self.source, &mut self.target);
        self.picker = None;
        self.clear_result();
        self.error = None;
        self.emit_meta(cx);
        if self.source.is_some() && self.target.is_some() {
            self.refresh(cx);
        } else {
            cx.notify();
        }
    }

    pub fn apply_progress(
        &mut self,
        read_id: u64,
        side: load::SideWhich,
        done: usize,
        total: usize,
        cx: &mut Context<Self>,
    ) {
        if read_id != self.read_id {
            return;
        }
        match side {
            load::SideWhich::Source => {
                self.progress_src = (self.progress_src.0 + done, total);
            }
            load::SideWhich::Target => {
                self.progress_tgt = (self.progress_tgt.0 + done, total);
            }
        }
        cx.notify();
    }

    pub fn apply_loaded(
        &mut self,
        read_id: u64,
        res: Result<load::LoadedCompare, String>,
        cx: &mut Context<Self>,
    ) {
        if read_id != self.read_id {
            // Outdated result from an earlier pick/swap/cancel: ignore.
            return;
        }
        self.loading = false;
        self.cancel = None;
        self.load_task = None;
        match res {
            Ok(data) => {
                let Some((src, tgt)) = self.source.clone().zip(self.target.clone()) else {
                    self.clear_result();
                    cx.notify();
                    return;
                };
                let cmp = locus_core::connection::schema_diff::compare_schemas(
                    &data.source,
                    &data.target,
                );
                self.source_kind = Some(data.source_kind);
                self.target_kind = Some(data.target_kind);
                self.target_mysql_caps = MysqlCaps::from_version(data.target_version.as_deref());
                let dialect = self.target_dialect();
                self.selected = schema_sync::default_selection(dialect, &cmp);
                let keep = self
                    .current_table
                    .as_deref()
                    .filter(|n| cmp.table(n).is_some())
                    .map(str::to_string);
                self.current_table = keep.or_else(|| {
                    cmp.tables
                        .iter()
                        .find(|t| t.status != DiffStatus::Same)
                        .or_else(|| cmp.tables.first())
                        .map(|t| t.name.clone())
                });
                self.result = Some(cmp);
                self.result_pair = Some((src, tgt));
                self.error = None;
                self.invalidate_plan();
                self.ensure_plan();
            }
            Err(msg) if msg == "cancelled" => {}
            Err(msg) => {
                self.clear_result();
                self.error = Some(msg);
            }
        }
        cx.notify();
    }

    pub fn ensure_plan(&mut self) {
        if !self.plan_dirty {
            return;
        }
        self.plan_dirty = false;
        let Some(cmp) = self.current_result() else {
            self.cached_plan = SyncPlan::default();
            return;
        };
        let (Some(sk), Some(tk)) = (self.source_kind, self.target_kind) else {
            self.cached_plan = SyncPlan::default();
            return;
        };
        let spec = locus_core::connection::engine::spec(tk);
        self.cached_plan = schema_sync::generate(
            sk,
            tk,
            self.target_mysql_caps,
            cmp,
            &self.selected,
            &|name| spec.quote_identifier(name),
        );
    }

    #[cfg(test)]
    pub fn sync_plan(&mut self) -> SyncPlan {
        self.ensure_plan();
        self.cached_plan.clone()
    }

    pub fn table_keys(&self, tb: &TableCompare) -> Vec<String> {
        let d = self.target_dialect();
        match tb.status {
            DiffStatus::OnlySource | DiffStatus::OnlyTarget => {
                if schema_sync::table_selectable(d, tb) {
                    vec![tb.name.clone()]
                } else {
                    Vec::new()
                }
            }
            DiffStatus::Changed => tb
                .items
                .iter()
                .filter(|i| schema_sync::item_selectable(d, tb, i))
                .map(|i| i.key.clone())
                .collect(),
            DiffStatus::Same => Vec::new(),
        }
    }

    pub fn toggle_table(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(cmp) = self.current_result() else {
            return;
        };
        let Some(tb) = cmp.table(name) else {
            return;
        };
        let keys = self.table_keys(tb);
        if keys.is_empty() {
            return;
        }
        let all_on = keys.iter().all(|k| self.selected.contains(k));
        for k in keys {
            if all_on {
                self.selected.remove(&k);
            } else {
                self.selected.insert(k);
            }
        }
        self.invalidate_plan();
        cx.notify();
    }

    pub fn toggle_item(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.selected.remove(key) {
            self.selected.insert(key.to_string());
        }
        self.invalidate_plan();
        cx.notify();
    }

    pub fn open_sql(&mut self, cx: &mut Context<Self>) {
        if self.current_result().is_none() {
            return;
        }
        let (Some(src), Some(tgt)) = (self.source.clone(), self.target.clone()) else {
            return;
        };
        self.ensure_plan();
        if !self.cached_plan.can_sync || self.cached_plan.statements.is_empty() {
            return;
        }
        let sql = self
            .cached_plan
            .to_script(&self.side_label(&src), &self.side_label(&tgt));
        cx.emit(CompareEvent::OpenSql {
            conn_id: tgt.0,
            sql,
        });
    }

    pub fn copy_report(&self, cx: &mut App) {
        let (Some(cmp), Some(src), Some(tgt)) = (self.current_result(), &self.source, &self.target)
        else {
            return;
        };
        let text = cmp.report(&self.side_label(src), &self.side_label(tgt));
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        crate::shell::toast::show(t!("schema_compare.copied").to_string(), cx);
    }

    pub fn filtered_tables<'a>(&'a self, cmp: &'a SchemaCompare) -> Vec<&'a TableCompare> {
        let q = self.search_text.trim().to_lowercase();
        cmp.tables
            .iter()
            .filter(|tb| match self.filter {
                FilterMode::Diff => tb.status != DiffStatus::Same,
                FilterMode::Same => tb.status == DiffStatus::Same,
                FilterMode::All => true,
            })
            .filter(|tb| {
                q.is_empty()
                    || tb.name.to_lowercase().contains(&q)
                    || tb.items.iter().any(|i| i.name.to_lowercase().contains(&q))
            })
            .collect()
    }

    pub(crate) fn item_checkbox_state(&self, tb: &TableCompare) -> (bool, bool, bool) {
        let keys = self.table_keys(tb);
        if keys.is_empty() {
            return (false, false, false);
        }
        let n = keys.iter().filter(|k| self.selected.contains(*k)).count();
        (true, n == keys.len(), n > 0 && n < keys.len())
    }

    pub(crate) fn item_selectable(&self, tb: &TableCompare, it: &DiffItem) -> bool {
        schema_sync::item_selectable(self.target_dialect(), tb, it)
    }

    pub(crate) fn toggle_picker(&mut self, side: PickerSide, cx: &mut Context<Self>) {
        if self.picker == Some(side) {
            self.picker = None;
        } else {
            self.picker = Some(side);
            let pre = match side {
                PickerSide::Source => self.source.as_ref().map(|s| s.0.clone()),
                PickerSide::Target => self.target.as_ref().map(|s| s.0.clone()),
            };
            self.picker_conn = pre;
            if let Some(cid) = self.picker_conn.clone()
                && !self.conn_schemas.contains_key(&cid)
            {
                self.conn_schemas
                    .insert(cid.clone(), SchemaListState::Loading);
                cx.emit(CompareEvent::RequestSchemas(cid));
            }
        }
        cx.notify();
    }

    pub(crate) fn expand_picker_conn(&mut self, cid: String, cx: &mut Context<Self>) {
        if self.picker_conn.as_deref() == Some(cid.as_str()) {
            self.picker_conn = None;
        } else {
            self.picker_conn = Some(cid.clone());
            if !matches!(
                self.conn_schemas.get(&cid),
                Some(SchemaListState::Loaded(_) | SchemaListState::Loading)
            ) {
                self.conn_schemas
                    .insert(cid.clone(), SchemaListState::Loading);
                cx.emit(CompareEvent::RequestSchemas(cid));
            }
        }
        cx.notify();
    }
}
