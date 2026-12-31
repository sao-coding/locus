use super::joinedit::{OriginPlan, key_plan, plan_origins};
use super::*;
use crate::ui::input;

impl QueryTab {
    // ---- editability -----------------------------------------------------

    pub(super) fn check_editable(&mut self, cx: &mut Context<Self>) {
        let Some(driver) = self.driver.clone() else {
            return;
        };
        let single_result = self.out.results.len() == 1;
        let conn = self
            .conn_id
            .as_ref()
            .and_then(|id| self.space_conns.iter().find(|c| &c.id == id));
        let default_db = conn.and_then(|c| c.database.clone());
        let conn_read_only = conn.is_some_and(|c| c.refuses_writes());
        for r in &self.out.results {
            self.check_result_editable(
                r.table.clone(),
                &driver,
                &default_db,
                single_result,
                conn_read_only,
                cx,
            );
        }
    }

    /// Decides whether one result grid is editable (single table, keys known, the
    /// connection takes writes) and wires its foreign-key navigation separately;
    /// catalog and synonym lookups run asynchronously so showing the result never waits.
    fn check_result_editable(
        &self,
        table: Entity<TableState<ResultGrid>>,
        driver: &Arc<locus_core::connection::driver::DriverHandle>,
        default_db: &Option<String>,
        single_result: bool,
        conn_read_only: bool,
        cx: &mut Context<Self>,
    ) {
        let cols = table.read(cx).delegate().rs.columns().to_vec();
        if cols.is_empty() {
            return;
        }
        table.update(cx, |t, _| t.delegate_mut().driver = Some(driver.clone()));
        let col_names: Vec<String> = cols.iter().map(|c| c.name.clone()).collect();
        let origins: Vec<_> = cols.iter().map(|c| c.origin.clone()).collect();
        let plan = resolve_result_plan(
            &origins,
            &col_names,
            single_result.then(|| self.base_sql()),
            driver.is_oracle(),
            default_db.as_deref(),
        );
        if let Some(target) = plan.nav {
            self.wire_single_fk(table.clone(), driver, target, cx);
        }
        let reason = |key: &str| Some(t!(key).into_owned());
        match plan.edit {
            EditPlan::ReadOnly(key) => {
                table.update(cx, |t, cx| {
                    t.delegate_mut().read_only_reason = reason(key);
                    cx.notify();
                });
            }
            EditPlan::Joined { groups, loose } => {
                self.check_joined(table, driver, groups, loose, conn_read_only, cx);
            }
            EditPlan::Single {
                schema,
                table: tbl,
                cols: edit_cols,
            } => {
                // A read-only connection would refuse the edits only when they are applied:
                // say so now. Foreign-key navigation above still works, it only reads.
                if conn_read_only {
                    table.update(cx, |t, cx| {
                        t.delegate_mut().read_only_reason = reason("edit.ro_connection");
                        cx.notify();
                    });
                    return;
                }
                let Some(catalog_fut) = driver.catalog().map(|c| c.columns(&schema, &tbl)) else {
                    table.update(cx, |t, cx| {
                        t.delegate_mut().read_only_reason = reason("edit.ro_no_catalog");
                        cx.notify();
                    });
                    return;
                };
                let o = locus_core::connection::db::ColumnOrigin {
                    schema,
                    table: tbl,
                    column: String::new(),
                };
                let d = driver.clone();
                cx.spawn(async move |_, cx| {
                    let res = catalog_fut.await;
                    table.update(cx, |t, cx| {
                        let g = t.delegate_mut();
                        match res {
                            Err(e) => {
                                g.read_only_reason =
                                    Some(t!("edit.ro_catalog_error", msg = e.message).into_owned())
                            }
                            Ok(info) => set_edit_target(g, &info, &edit_cols, &d, &o),
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    /// Loads foreign-key navigation for a single-table result without blocking
    /// the UI. For Oracle, resolves the real owner/table (including current schema,
    /// PUBLIC and user synonyms) and queries only that table's keys.
    fn wire_single_fk(
        &self,
        table: Entity<TableState<ResultGrid>>,
        driver: &Arc<locus_core::connection::driver::DriverHandle>,
        target: NavTarget,
        cx: &mut Context<Self>,
    ) {
        if driver.catalog().is_none() {
            return;
        }
        let dialect = crate::results::ui::dialect_of(Some(driver));
        if target.resolve_oracle {
            let d = driver.clone();
            let table = table.clone();
            cx.spawn(async move |_, cx| {
                let run_d = d.clone();
                let run: locus_core::query::types::Fetch = Arc::new(move |s| {
                    let d = run_d.clone();
                    Box::pin(async move { crate::routines::fetch(&*d, s).await })
                });
                let Ok(Some(loc)) = locus_core::query::types::locate::oracle_table(
                    run,
                    &target.schema,
                    &target.table,
                )
                .await
                else {
                    return;
                };
                let Some(cat) = d.catalog() else {
                    return;
                };
                if let Ok(cols) = cat.columns(&loc.schema, &loc.name).await {
                    table.update(cx, |t, cx| {
                        let g = t.delegate_mut();
                        let types: Vec<String> =
                            g.rs.columns().iter().map(|c| c.type_name.clone()).collect();
                        for (i, ty) in oracle_national_types(&types, &target.cols, &cols) {
                            g.rs.set_type_name(i, ty);
                        }
                        cx.notify();
                    });
                }
                let (fut, per_table) = match cat.table_foreign_keys(&loc.schema, &loc.name) {
                    Some(fut) => (fut, true),
                    None => (cat.foreign_keys(&loc.schema), false),
                };
                let Ok(fks) = fut.await else {
                    return;
                };
                table.update(cx, |t, cx| {
                    let g = t.delegate_mut();
                    let n = target.cols.len();
                    g.fk = vec![crate::results::grid::FkCtx {
                        schema: loc.schema,
                        table: loc.name,
                        cols: target.cols,
                        fks: Vec::new(),
                        out_cols: vec![false; n],
                        driver: d,
                        dialect,
                        per_table,
                    }];
                    g.set_fks(0, fks);
                    cx.notify();
                });
            })
            .detach();
            return;
        }
        let Some(cat) = driver.catalog() else {
            return;
        };
        let (fk_fut, per_table) = match cat.table_foreign_keys(&target.schema, &target.table) {
            Some(fut) => (fut, true),
            None => (cat.foreign_keys(&target.schema), false),
        };
        let ctx = crate::results::grid::FkCtx {
            schema: target.schema,
            table: target.table,
            out_cols: vec![false; target.cols.len()],
            cols: target.cols,
            fks: Vec::new(),
            driver: driver.clone(),
            dialect,
            per_table,
        };
        table.update(cx, |t, _| t.delegate_mut().fk = vec![ctx]);
        let table = table.clone();
        cx.spawn(async move |_, cx| {
            if let Ok(fks) = fk_fut.await {
                table.update(cx, |t, cx| {
                    t.delegate_mut().set_fks(0, fks);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// A message from a result grid: open linked rows, or redraw the
    /// footer (selection numbers).
    pub(super) fn grid_up(&mut self, m: crate::results::grid::GridUp, cx: &mut Context<Self>) {
        use crate::results::grid::GridUp;
        match m {
            GridUp::Open(to, place) => {
                if let Some(conn_id) = self.conn_id.clone() {
                    cx.emit(TabEvent::OpenRows { conn_id, to, place });
                }
            }
            GridUp::Stats => cx.notify(),
            GridUp::Col(a) => self.col_act(a, cx),
            GridUp::ColMenu(menu, pos) => self.show_grid_menu(menu, pos, cx),
        }
    }

    // ---- apply staged edits ---------------------------------------------

    /// The staged statements Apply would send (empty when nothing is staged).
    pub fn staged_statements(&self, cx: &App) -> Vec<Statement> {
        self.current_table()
            .map(|t| t.read(cx).delegate().statements())
            .unwrap_or_default()
    }

    /// Sends the staged edits. Only the shell calls this, after the
    /// Production gate (`TabEvent::ApplyRequest`).
    pub fn apply_edits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(table) = self.current_table().cloned() else {
            return;
        };
        let Some(driver) = self.driver.clone() else {
            return;
        };
        let stmts = table.read(cx).delegate().statements();
        if stmts.is_empty() || self.ap.applying || self.busy(cx) {
            return;
        }
        self.ap.applying = true;
        self.ap.error = None;
        let tx = self.tx.manual().then(|| {
            (
                self.txn.for_next_run(self.tx.open),
                !self.tx.open,
                self.conn_id.clone().unwrap_or_default(),
            )
        });
        // A connection edit while this Apply runs makes the session it pins stale.
        let epoch = self.txn.settings_epoch;
        let task = cx.spawn_in(window, async move |this, cx| {
            let res = match tx {
                // Manual mode: the edits join the tab's transaction; nothing commits.
                Some((session, begin, conn_id)) => {
                    let n = stmts.len() as u32;
                    let session = match session {
                        Some(s) => Ok(s),
                        None => locus_core::query::txn::TxSession::open(&driver, &conn_id)
                            .await
                            .map_err(|e| e.message),
                    };
                    match session {
                        Ok(s) => {
                            let res = locus_core::query::apply::apply_in_tx(
                                &*s.driver, s.engine, begin, stmts,
                            )
                            .await;
                            // A failed statement can end the transaction on SQL Server.
                            let ended = res.is_err() && s.still_open().await == Some(false);
                            let _ = this.update(cx, |t, cx| {
                                t.txn.pin(s, epoch);
                                if begin {
                                    t.tx.began(Instant::now());
                                    t.txn.note = None;
                                    t.tx_watch(cx);
                                }
                                if res.is_ok() {
                                    t.tx.applied(n, Instant::now());
                                }
                                if ended {
                                    t.note_server_rollback(cx);
                                }
                                cx.notify();
                            });
                            res
                        }
                        Err(e) => Err(e),
                    }
                }
                None => locus_core::query::apply::apply(driver, stmts).await,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.ap.applying = false;
                this.ap.task = None;
                cx.emit(TabEvent::ApplyDone);
                match res {
                    Ok(()) => {
                        // Show what is stored now (generated keys, defaults, triggers).
                        table.update(cx, |t, _| t.delegate_mut().discard());
                        let _ = window;
                        cx.emit(TabEvent::Rerun);
                    }
                    Err(e) => this.ap.error = Some(e),
                }
                cx.notify();
            });
        });
        self.ap.task = Some(task);
        cx.notify();
    }

    pub fn preview_edits(&self, window: &mut Window, cx: &mut App) {
        let Some(table) = self.current_table() else {
            return;
        };
        let stmts = table.read(cx).delegate().statements();
        let engine = self.driver.as_ref().map(|d| d.engine_kind());
        let text = preview_text(&stmts, engine.unwrap_or_default(), self.tx.manual());
        let state = cx.new(|cx| {
            gpui_kit::component::input::TextareaState::new(window, cx)
                .rows(14)
                .default_value(text)
        });
        window.open_pop_dialog(cx, move |dialog, _, cx| {
            dialog
                .title(t!("edit.preview_title").to_string())
                .w(px(760.))
                .child(
                    v_flex()
                        .gap(px(sc::S4))
                        .child(
                            div()
                                .text_size(sc::text_rem(sc::TX_BASE))
                                .text_color(cx.theme().muted_foreground)
                                .child(t!("edit.preview_note").to_string()),
                        )
                        .child(input::area(&state).readonly(true).h(px(320.))),
                )
        });
    }

    // ---- grid keys --------------------------------------------------------

    /// The grid in front, when it (or its cell editor) has focus.
    pub(super) fn focused_table(
        &self,
        window: &Window,
        cx: &App,
    ) -> Option<Entity<TableState<ResultGrid>>> {
        let table = self.current_table()?.clone();
        table
            .read(cx)
            .focus_handle(cx)
            .contains_focused(window, cx)
            .then_some(table)
    }

    /// A cell of the focused grid is being edited.
    pub fn grid_editing(&self, window: &Window, cx: &App) -> bool {
        self.focused_table(window, cx)
            .is_some_and(|t| t.read(cx).delegate().is_editing())
    }

    /// Esc in a cell edit: drop the edit, keep the grid focused.
    pub fn grid_cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(table) = self.focused_table(window, cx) else {
            return;
        };
        table.update(cx, |t, cx| t.delegate_mut().cancel_edit(cx));
        table.read(cx).focus_handle(cx).focus(window, cx);
    }

    /// The focused grid, when it is not editing a cell (the cell editor keeps its keys).
    pub(super) fn grid_for_keys(
        &self,
        window: &Window,
        cx: &App,
    ) -> Option<Entity<TableState<ResultGrid>>> {
        self.focused_table(window, cx)
            .filter(|t| !t.read(cx).delegate().is_editing())
    }

    /// Ctrl+Shift+C: the column name(s) of the selection.
    pub(super) fn grid_copy_columns(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(table) = self.grid_for_keys(window, cx) else {
            return false;
        };
        let sel = table.read(cx).selection();
        let g = table.read(cx).delegate();
        let cols = g.rs.columns();
        let names: Vec<String> = match (g.range_bounds(), sel) {
            (Some((_, cs)), _) => cs
                .filter_map(|c| cols.get(c).map(|x| x.name.clone()))
                .collect(),
            (None, TableSelection::Cell(_, c) | TableSelection::Column(c)) => cols
                .get(c)
                .map(|x| vec![x.name.clone()])
                .unwrap_or_default(),
            _ => cols.iter().map(|x| x.name.clone()).collect(),
        };
        cx.write_to_clipboard(ClipboardItem::new_string(names.join(", ")));
        true
    }

    /// Ctrl+C: the range, else the cell / row / column, as TSV.
    pub(super) fn grid_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(table) = self.grid_for_keys(window, cx) else {
            return false;
        };
        let g = table.read(cx).delegate();
        if let Some(text) = g.copy_selected_rows().or_else(|| g.copy_range()) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            return true;
        }
        let sel = table.read(cx).selection();
        let g = table.read(cx).delegate();
        let n = g.rs.columns().len();
        let text = match sel {
            TableSelection::Cell(r, c) => Some(g.copy_rows_tsv(&[r], c..c + 1)),
            TableSelection::Row(r) => Some(g.copy_rows_tsv(&[r], 0..n)),
            TableSelection::Column(c) => {
                Some(g.copy_rows_tsv(&(0..g.rows_count_all()).collect::<Vec<_>>(), c..c + 1))
            }
            TableSelection::None => None,
        };
        let Some(text) = text else {
            return false;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        true
    }

    /// Shift+arrow: grow the range from the selected cell.
    pub(super) fn grid_extend(
        &mut self,
        dr: isize,
        dc: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(table) = self.grid_for_keys(window, cx) else {
            return false;
        };
        let from = match table.read(cx).selection() {
            TableSelection::Cell(r, c) => (r, c),
            TableSelection::Row(r) => (r, 0),
            _ => (0, 0),
        };
        table.update(cx, |t, cx| {
            let end = t.delegate_mut().extend_range(from, dr, dc);
            t.delegate_mut().range_changed(cx);
            t.scroll_to_row(end.0, cx);
            cx.notify();
        });
        true
    }

    /// Delete: mark the rows picked in the row-number gutter for deletion (or restore them).
    pub(super) fn grid_delete_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(table) = self.grid_for_keys(window, cx) else {
            return false;
        };
        let g = table.read(cx).delegate();
        if !g.rows_editable() || g.rows_selected() == 0 || self.ap.applying {
            return false;
        }
        table.update(cx, |t, cx| {
            t.delegate_mut().delete_selected();
            cx.notify();
        });
        cx.notify();
        true
    }

    /// F2 / Enter on a cell: edit it, or open the viewer when read-only.
    pub(super) fn grid_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(table) = self.grid_for_keys(window, cx) else {
            return false;
        };
        let TableSelection::Cell(r, c) = table.read(cx).selection() else {
            return false;
        };
        table.update(cx, |t, cx| {
            if t.delegate().can_edit(r, c) {
                t.delegate_mut().start_edit(r, c, window, cx);
            } else {
                open_viewer(t.delegate(), r, c, window, cx);
            }
        });
        true
    }

    /// Shift+Enter on a cell whose value has a line break: its popup with the whole value.
    pub(super) fn grid_show_value(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(table) = self.grid_for_keys(window, cx) else {
            return false;
        };
        let TableSelection::Cell(r, c) = table.read(cx).selection() else {
            return false;
        };
        if !table.read(cx).delegate().cell_has_break(r, c) {
            return false;
        }
        table.update(cx, |t, cx| {
            t.delegate_mut().toggle_value_popup(r, c, window, cx)
        });
        true
    }

    /// The grid's key handlers (context `Grid`, see `shell::keymap`). A key that
    /// does not apply goes on to the table's own bindings.
    pub(super) fn grid_actions(el: Div, cx: &mut Context<Self>) -> Div {
        use crate::shell::keymap::act;
        fn done(handled: bool, cx: &mut App) {
            if !handled {
                cx.propagate();
            }
        }
        el.key_context("Grid")
            .on_action(cx.listener(|this, _: &act::GridCopy, w, cx| {
                let h = this.grid_copy(w, cx);
                done(h, cx)
            }))
            .on_action(cx.listener(|this, _: &act::GridCopyColumns, w, cx| {
                let h = this.grid_copy_columns(w, cx);
                done(h, cx)
            }))
            .on_action(cx.listener(|this, _: &act::GridExtendUp, w, cx| {
                let h = this.grid_extend(-1, 0, w, cx);
                done(h, cx)
            }))
            .on_action(cx.listener(|this, _: &act::GridExtendDown, w, cx| {
                let h = this.grid_extend(1, 0, w, cx);
                done(h, cx)
            }))
            .on_action(cx.listener(|this, _: &act::GridExtendLeft, w, cx| {
                let h = this.grid_extend(0, -1, w, cx);
                done(h, cx)
            }))
            .on_action(cx.listener(|this, _: &act::GridExtendRight, w, cx| {
                let h = this.grid_extend(0, 1, w, cx);
                done(h, cx)
            }))
            .on_action(cx.listener(|this, _: &act::GridShowValue, w, cx| {
                let h = this.grid_show_value(w, cx);
                done(h, cx)
            }))
            .on_action(cx.listener(|this, _: &act::GridEdit, w, cx| {
                let h = this.grid_edit(w, cx);
                done(h, cx)
            }))
            .on_action(cx.listener(|this, _: &act::GridDeleteRows, w, cx| {
                let h = this.grid_delete_rows(w, cx);
                done(h, cx)
            }))
    }
}

/// Keys, quoting and the reason (if any) a result cannot be edited, from the table's columns.
fn set_edit_target(
    g: &mut ResultGrid,
    info: &[locus_core::connection::db::ColumnInfo],
    names: &[String],
    d: &Arc<locus_core::connection::driver::DriverHandle>,
    o: &locus_core::connection::db::ColumnOrigin,
) {
    match key_plan(info, names, d.is_sqlite(), &o.table, false) {
        Err(why) => g.read_only_reason = Some(why),
        Ok(key) => {
            let quoted_table = format!(
                "{}.{}",
                d.quote_identifier(&o.schema),
                d.quote_identifier(&o.table)
            );
            let quoted_columns: Vec<String> = names.iter().map(|n| d.quote_identifier(n)).collect();
            g.targets = vec![EditTarget {
                schema: o.schema.clone(),
                table: o.table.clone(),
                cols: (0..names.len()).collect(),
                key_names: key.iter().map(|&k| names[k].clone()).collect(),
                insert_defaults: locus_core::query::apply::insert_defaults_sql(
                    d.engine_kind(),
                    &quoted_table,
                    &quoted_columns[key[0]],
                ),
                key,
                quoted_table,
                quoted_columns,
            }];
            g.writable = true;
            g.read_only_reason = None;
        }
    }
}

/// Foreign-key navigation target resolved independently of editability.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct NavTarget {
    pub schema: String,
    pub table: String,
    /// Table column name for each result column; empty for aliased or computed columns.
    pub cols: Vec<String>,
    /// True for Oracle: resolve `schema.table` (empty schema -> current schema / PUBLIC)
    /// and synonyms through the dictionary before reading foreign keys.
    pub resolve_oracle: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum EditPlan {
    ReadOnly(&'static str),
    Single {
        schema: String,
        table: String,
        cols: Vec<String>,
    },
    Joined {
        groups: Vec<super::joinedit::JoinGroup>,
        loose: Vec<usize>,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct ResultPlan {
    pub nav: Option<NavTarget>,
    pub edit: EditPlan,
}

/// Decides single-table foreign-key navigation and editability separately.
/// `sql` is only supplied for a single result set (a script with multiple statements
/// cannot safely attribute its SQL to one grid).
pub(super) fn resolve_result_plan(
    origins: &[Option<locus_core::connection::db::ColumnOrigin>],
    col_names: &[String],
    sql: Option<&str>,
    is_oracle: bool,
    default_db: Option<&str>,
) -> ResultPlan {
    if is_oracle {
        let nav = sql.and_then(|s| oracle_nav_target(s, col_names));
        return ResultPlan {
            nav,
            edit: EditPlan::ReadOnly("edit.ro_oracle"),
        };
    }
    let mut resolved = origins.to_vec();
    // Drivers without column origins (sidecar): a plain single-table
    // SELECT names its table; columns are then taken by name.
    if let Some(sql) = sql
        && resolved.iter().all(Option::is_none)
        && let Some(tr) = locus_core::query::types::single_table(sql)
        && let Some(schema) = tr.schema.clone().or_else(|| default_db.map(String::from))
    {
        resolved = col_names
            .iter()
            .map(|name| {
                Some(locus_core::connection::db::ColumnOrigin {
                    schema: schema.clone(),
                    table: tr.table.clone(),
                    column: name.clone(),
                })
            })
            .collect();
    }
    match plan_origins(&resolved) {
        OriginPlan::Expression => ResultPlan {
            nav: None,
            edit: EditPlan::ReadOnly("edit.ro_expression"),
        },
        OriginPlan::Joined { groups, loose } => ResultPlan {
            nav: None,
            edit: EditPlan::Joined { groups, loose },
        },
        OriginPlan::Single => {
            let first = resolved[0].clone().unwrap();
            let cols: Vec<String> = resolved
                .iter()
                .map(|x| x.as_ref().unwrap().column.clone())
                .collect();
            ResultPlan {
                nav: Some(NavTarget {
                    schema: first.schema.clone(),
                    table: first.table.clone(),
                    cols: cols.clone(),
                    resolve_oracle: false,
                }),
                edit: EditPlan::Single {
                    schema: first.schema,
                    table: first.table,
                    cols,
                },
            }
        }
    }
}

/// Oracle's driver cannot tell national-character columns apart, so a result
/// reads `NVARCHAR2`, `NCHAR` and `NCLOB` as `VARCHAR2`, `CHAR` and `CLOB`.
/// Returns the columns whose table column says otherwise, with the right name.
/// `cols` are the table columns behind the result columns (empty: an expression).
fn oracle_national_types(
    types: &[String],
    cols: &[String],
    table: &[locus_core::connection::db::ColumnInfo],
) -> Vec<(usize, String)> {
    types
        .iter()
        .zip(cols)
        .enumerate()
        .filter_map(|(i, (ty, col))| {
            let c = table.iter().find(|c| !col.is_empty() && c.name == *col)?;
            let base = c.type_name.split('(').next()?.trim().to_ascii_uppercase();
            let generic = match base.as_str() {
                "NVARCHAR2" => "VARCHAR2",
                "NCHAR" => "CHAR",
                "NCLOB" => "CLOB",
                _ => return None,
            };
            ty.eq_ignore_ascii_case(generic).then_some((i, base))
        })
        .collect()
}

fn oracle_nav_target(sql: &str, col_names: &[String]) -> Option<NavTarget> {
    use locus_core::query::types::{Fold, SingleSelectCols, single_table_select};
    let sel = single_table_select(sql, Fold::Upper)?;
    let cols = match sel.columns {
        SingleSelectCols::All => col_names.to_vec(),
        SingleSelectCols::List(items) if items.len() == col_names.len() => {
            items.into_iter().map(Option::unwrap_or_default).collect()
        }
        SingleSelectCols::List(_) => return None,
    };
    if cols.iter().all(String::is_empty) {
        return None;
    }
    // On Oracle `conn.database` is the service name, not the default schema:
    // keep an empty schema so `locate::oracle_table` resolves CURRENT_SCHEMA and PUBLIC.
    Some(NavTarget {
        schema: sel.table.schema.unwrap_or_default(),
        table: sel.table.table,
        cols,
        resolve_oracle: true,
    })
}

#[cfg(test)]
mod tests {
    use super::{EditPlan, NavTarget, oracle_national_types, resolve_result_plan};
    use locus_core::connection::db::ColumnOrigin;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn oracle_single_table_is_read_only_but_navigable() {
        let cols = names(&["EMPNO", "DEPTNO"]);
        let p = resolve_result_plan(
            &[None, None],
            &cols,
            Some("SELECT * FROM emp"),
            true,
            Some("FREEPDB1"),
        );
        assert_eq!(p.edit, EditPlan::ReadOnly("edit.ro_oracle"));
        assert_eq!(
            p.nav,
            Some(NavTarget {
                schema: String::new(),
                table: "EMP".into(),
                cols,
                resolve_oracle: true,
            })
        );
    }

    #[test]
    fn oracle_quoted_and_qualified_tables_keep_exact_case() {
        let cols = names(&["ID", "PARENT_ID"]);
        let p = resolve_result_plan(
            &[None, None],
            &cols,
            Some(r#"SELECT "id", parent_id FROM hr."my_child" c"#),
            true,
            Some("ORCL"),
        );
        assert_eq!(p.edit, EditPlan::ReadOnly("edit.ro_oracle"));
        assert_eq!(
            p.nav,
            Some(NavTarget {
                schema: "HR".into(),
                table: "my_child".into(),
                cols: names(&["id", "PARENT_ID"]),
                resolve_oracle: true,
            })
        );
    }

    #[test]
    fn oracle_aliased_and_computed_columns_get_no_link() {
        let cols = names(&["EMPNO", "DEPTNO", "DNAME", "X"]);
        let p = resolve_result_plan(
            &[None, None, None, None],
            &cols,
            Some("SELECT empno, 10 AS deptno, ename AS dname, deptno + 1 FROM emp"),
            true,
            None,
        );
        assert_eq!(p.edit, EditPlan::ReadOnly("edit.ro_oracle"));
        assert_eq!(
            p.nav,
            Some(NavTarget {
                schema: String::new(),
                table: "EMP".into(),
                cols: names(&["EMPNO", "", "", ""]),
                resolve_oracle: true,
            })
        );
        // Only computed/aliased columns -> no navigation at all.
        let p = resolve_result_plan(
            &[None],
            &names(&["DEPTNO"]),
            Some("SELECT 10 AS deptno FROM emp"),
            true,
            None,
        );
        assert_eq!(p.edit, EditPlan::ReadOnly("edit.ro_oracle"));
        assert_eq!(p.nav, None);
    }

    #[test]
    fn oracle_joins_and_multi_statement_stay_unlinked() {
        let cols = names(&["ID", "NAME"]);
        for sql in [
            None,
            Some("SELECT a.id, b.name FROM a JOIN b ON a.id = b.id"),
            Some("SELECT DISTINCT id, name FROM a"),
            Some("SELECT a.*, 1 AS id FROM a"),
        ] {
            let p = resolve_result_plan(&[None, None], &cols, sql, true, Some("ORCL"));
            assert_eq!(p.edit, EditPlan::ReadOnly("edit.ro_oracle"));
            assert_eq!(p.nav, None, "{sql:?}");
        }
    }

    #[test]
    fn non_oracle_keeps_edit_and_nav_targets() {
        let origins = [
            Some(ColumnOrigin {
                schema: "shop".into(),
                table: "orders".into(),
                column: "id".into(),
            }),
            Some(ColumnOrigin {
                schema: "shop".into(),
                table: "orders".into(),
                column: "customer_id".into(),
            }),
        ];
        let cols = names(&["id", "customer_id"]);
        let p = resolve_result_plan(&origins, &cols, None, false, None);
        assert_eq!(
            p.nav,
            Some(NavTarget {
                schema: "shop".into(),
                table: "orders".into(),
                cols: cols.clone(),
                resolve_oracle: false,
            })
        );
        assert_eq!(
            p.edit,
            EditPlan::Single {
                schema: "shop".into(),
                table: "orders".into(),
                cols,
            }
        );
    }

    #[test]
    fn oracle_national_columns_take_the_table_type() {
        let col = |name: &str, ty: &str| locus_core::connection::db::ColumnInfo {
            name: name.into(),
            type_name: ty.into(),
            nullable: true,
            primary_key: false,
        };
        let table = [
            col("A", "NVARCHAR2(20)"),
            col("B", "VARCHAR2(20)"),
            col("C", "NCHAR(3)"),
            col("D", "NCLOB"),
            col("E", "NVARCHAR2(5)"),
        ];
        let got = oracle_national_types(
            &names(&["VARCHAR2", "VARCHAR2", "CHAR", "CLOB", "VARCHAR2", "NUMBER"]),
            &names(&["A", "B", "C", "D", "", "E"]),
            &table,
        );
        assert_eq!(
            got,
            vec![
                (0, "NVARCHAR2".to_string()),
                (2, "NCHAR".to_string()),
                (3, "NCLOB".to_string()),
            ]
        );
    }
}
