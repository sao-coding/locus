//! Shell wiring for "Compare structure" page tabs: opening from a schema's
//! context menu, restoring without auto-connecting, reading both sides lazily
//! with cancellation and progress, and opening sync SQL in a new query tab
//! without running it.

use super::load::{self, LoadMsg, LoadedCompare, SideConn, SideWhich};
use super::{CompareEvent, ComparePage, CompareSpec, PickerConn, SchemaListState};
use crate::shell::*;
use locus_core::workspace::spaces::TabPage;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::mpsc;

impl Locus {
    /// Opens a new "Compare structure" tab with `(conn_id, schema)` as source
    /// and target unset.
    pub(crate) fn open_schema_compare(
        &mut self,
        conn_id: String,
        schema: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.page_window {
            return self.in_main(Some(conn_id.clone()), cx, move |m, window, cx| {
                m.open_schema_compare(conn_id, schema, window, cx)
            });
        }
        let spec = CompareSpec {
            source: Some((conn_id.clone(), schema.clone())),
            target: None,
        };
        let mut data = self.blank_tab(Some(conn_id.clone()), cx);
        data.page = Some(TabPage::SchemaCompare);
        data.sql = spec.to_json();
        let conn_name = self
            .conns
            .iter()
            .find(|c| c.id == conn_id)
            .map_or(schema.as_str(), |c| c.name.as_str());
        data.title = Some(format!("{conn_name} · {schema}"));
        let tab = self.make_tab(&data, window, cx);
        self.space_mut().add_tab(tab, cx);
        self.sync_space_conns(self.active_space, cx);
        self.show_tab(&data.id, window, cx);
        self.schedule_save(cx);
    }

    fn compare_picker_conns(&self, cx: &App) -> Vec<PickerConn> {
        self.conns
            .iter()
            .map(|c| PickerConn {
                id: c.id.clone(),
                name: c.name.clone(),
                color: self.conn_color(&c.id, cx),
                env: c.env,
            })
            .collect()
    }

    fn compare_side_conn(&mut self, conn_id: &str, schema: &str) -> Option<SideConn> {
        let conn = self.conns.iter().find(|c| c.id == conn_id).cloned()?;
        let password = self
            .store
            .password(conn_id)
            .ok()
            .flatten()
            .unwrap_or_default();
        let version = self.conn_version(conn_id);
        Some(SideConn {
            conn,
            schema: schema.to_string(),
            password,
            slot: self.pool.slot(conn_id),
            ro: self.pool.ro_flag(conn_id),
            version,
        })
    }

    /// Creates the view of a new or restored compare tab (called from `attach_page`).
    pub(crate) fn attach_schema_compare(
        &mut self,
        tab: &Entity<QueryTab>,
        data: &TabData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let spec = CompareSpec::from_json(&data.sql);
        // Any tab already carrying both sides came from spaces.json restore: do not
        // auto-connect to either database on startup.
        let restored = spec.source.is_some() && spec.target.is_some();
        let conns = self.compare_picker_conns(cx);
        let view = cx.new(|cx| {
            let mut p = ComparePage::new(spec, restored, window, cx);
            p.conns = conns;
            p
        });
        let focus = view.read(cx).focus_handle(cx);
        let sub = cx.subscribe_in(&view, window, {
            let (tab, view) = (tab.clone(), view.clone());
            move |this, _, ev: &CompareEvent, window, cx| {
                this.handle_compare_event(&tab, &view, ev, window, cx)
            }
        });
        self.tab_subs.push((data.id.clone(), sub));
        tab.update(cx, |t, _| {
            t.pageslot.view = Some(view.into());
            t.pageslot.focus = Some(focus);
        });
    }

    fn handle_compare_event(
        &mut self,
        tab: &Entity<QueryTab>,
        view: &Entity<ComparePage>,
        ev: &CompareEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            CompareEvent::SpecChanged(json) => {
                let json = json.clone();
                let state = tab.read(cx).editor.read(cx).state.clone();
                state.update(cx, |s, cx| s.set_value(json, window, cx));
                self.schedule_save(cx);
            }
            CompareEvent::TitleChanged(title) => {
                let title = title.clone();
                tab.update(cx, |t, cx| {
                    t.title = Some(title);
                    cx.notify();
                });
                self.schedule_save(cx);
                cx.notify();
            }
            CompareEvent::OpenSql { conn_id, sql } => {
                // NEVER run the generated SQL automatically.
                self.open_sql_tab(conn_id.clone(), sql.clone(), false, window, cx);
            }
            CompareEvent::RequestSchemas(conn_id) => {
                self.load_picker_schemas(view.clone(), conn_id.clone(), cx);
            }
            CompareEvent::Load {
                read_id,
                source,
                target,
            } => {
                self.start_compare_load(view.clone(), *read_id, source.clone(), target.clone(), cx);
            }
        }
    }

    fn load_picker_schemas(
        &mut self,
        view: Entity<ComparePage>,
        conn_id: String,
        cx: &mut Context<Self>,
    ) {
        // Use already-loaded completion cache if present without connecting.
        if let Some(schemas) = self
            .completions
            .lock()
            .get(&conn_id)
            .and_then(|cc| cc.schemas.clone())
        {
            view.update(cx, |p, cx| {
                p.set_schemas(conn_id.clone(), SchemaListState::Loaded(schemas), cx)
            });
            return;
        }
        let Some(side) = self.compare_side_conn(&conn_id, "") else {
            view.update(cx, |p, cx| {
                p.set_schemas(
                    conn_id,
                    SchemaListState::Failed(t!("error.no_connection").into_owned()),
                    cx,
                )
            });
            return;
        };
        let rt = self.pool.rt().clone();
        let task = rt
            .clone()
            .spawn(async move { load::read_schemas(side, rt).await });
        cx.spawn(async move |this, cx| {
            let res = task.await.unwrap_or_else(|e| Err(e.to_string()));
            view.update(cx, |p, cx| {
                let state = match res {
                    Ok(list) => SchemaListState::Loaded(list),
                    Err(e) => SchemaListState::Failed(e),
                };
                p.set_schemas(conn_id, state, cx);
            });
            let _ = this.update(cx, |this, cx| this.sync_objects(cx));
        })
        .detach();
    }

    fn start_compare_load(
        &mut self,
        view: Entity<ComparePage>,
        read_id: u64,
        source: (String, String),
        target: (String, String),
        cx: &mut Context<Self>,
    ) {
        let (Some(sa), Some(sb)) = (
            self.compare_side_conn(&source.0, &source.1),
            self.compare_side_conn(&target.0, &target.1),
        ) else {
            view.update(cx, |p, cx| {
                p.apply_loaded(read_id, Err(t!("error.no_connection").into_owned()), cx)
            });
            return;
        };
        let rt = self.pool.rt().clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, mut rx) = mpsc::unbounded_channel::<LoadMsg>();
        let cancel_bg = cancel.clone();
        let rt_bg = rt.clone();
        let source_kind = sa.conn.kind;
        let target_kind = sb.conn.kind;
        rt.spawn(async move {
            let tx_done = tx.clone();
            let res = async {
                let (ra, rb) = tokio::join!(
                    load::read_side(&sa, SideWhich::Source, &rt_bg, &cancel_bg, &tx),
                    load::read_side(&sb, SideWhich::Target, &rt_bg, &cancel_bg, &tx),
                );
                if cancel_bg.load(Ordering::Relaxed) {
                    return Err("cancelled".to_string());
                }
                let (src_snap, _src_ver) = ra?;
                let (tgt_snap, tgt_ver) = rb?;
                Ok(LoadedCompare {
                    source_kind,
                    target_kind,
                    target_version: tgt_ver,
                    source: src_snap,
                    target: tgt_snap,
                })
            }
            .await;
            let _ = tx_done.send(LoadMsg::Done(res));
        });
        let view_bg = view.clone();
        let task = cx.spawn(async move |this, cx| {
            while let Some(msg) = rx.recv().await {
                match msg {
                    LoadMsg::Progress { side, done, total } => {
                        view_bg.update(cx, |p, cx| {
                            p.apply_progress(read_id, side, done, total, cx);
                        });
                    }
                    LoadMsg::Done(res) => {
                        view_bg.update(cx, |p, cx| p.apply_loaded(read_id, res, cx));
                        break;
                    }
                }
            }
            let _ = this.update(cx, |this, cx| this.sync_objects(cx));
        });
        view.update(cx, |p, _| {
            if p.read_id == read_id {
                p.cancel = Some(cancel);
                p.load_task = Some(task);
            }
        });
    }

    /// Refreshes connection lists of every open compare page (called from `sync_pages`).
    pub(crate) fn sync_compare_pages(&mut self, cx: &mut Context<Self>) {
        let infos = self.compare_picker_conns(cx);
        for s in &self.spaces {
            for tab in &s.tabs {
                let t = tab.read(cx);
                if t.pageslot.kind == Some(TabPage::SchemaCompare)
                    && let Some(v) = t
                        .pageslot
                        .view
                        .clone()
                        .and_then(|v| v.downcast::<ComparePage>().ok())
                {
                    v.update(cx, |p, cx| p.set_conns(infos.clone(), cx));
                }
            }
        }
    }

    /// Header bar of a compare page tab (replaces the default card header).
    pub(crate) fn render_compare_header(
        &self,
        tab: &Entity<QueryTab>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let page = tab
            .read(cx)
            .pageslot
            .view
            .clone()
            .and_then(|v| v.downcast::<ComparePage>().ok());
        let Some(page) = page else {
            return self.render_page_header(TabPage::SchemaCompare, cx);
        };
        let bar = page.read(cx).render_header_controls(&page, cx);
        crate::shell::header::header_bar()
            .border_color(t.ln)
            .children(self.start_toggle(cx))
            .child(div().flex_1().min_w_0().child(bar))
            .children(
                self.page_window
                    .then(|| self.window_button(tab, cx))
                    .flatten(),
            )
            .children(self.page_end_toggle(cx))
            .test_support()
            .into_any_element()
    }
}
