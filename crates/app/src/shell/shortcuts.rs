//! Keyboard shortcuts taken before the editor's bindings, and the actions they run.
use super::*;

/// Shortcuts the shell takes before the editor's own key bindings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Shortcut {
    /// Ctrl+Enter: the selection, or everything in the editor.
    Run,
    /// Ctrl+Shift+Enter: the selection, or the statement at the cursor.
    RunStatement,
    /// Everything, whatever is selected (palette only).
    RunScript,
    Cancel,
    NewTab,
    /// Ctrl+Shift+N: another window of its own (own Spaces, tabs and connection list).
    NewWindow,
    CloseTab,
    NextTab,
    PrevTab,
    Space(usize),
    NextSpace,
    /// Ctrl+Shift+O: the palette on the Spaces, the one used before first.
    FindSpace,
    OpenFile,
    Save,
    SaveAs,
    Palette,
    Settings,
    Export,
    ImportData,
    /// Connections from DBeaver's `data-sources.json` (palette only).
    ImportDbeaver,
    PrevSpace,
    ToggleSidebar,
    IconSidebar,
    SplitRight,
    SplitLeft,
    SplitUp,
    SplitDown,
    ClosePane,
    NextPane,
    PrevPane,
    /// Right panel: Schema (Ctrl+J) / History.
    ToggleSchema,
    /// Editor tools.
    Format,
    Find,
    Replace,
    Explain,
    ExplainAnalyze,
    /// Ctrl+Shift+H: the Query History tab.
    History,
    /// Palette: lock every Production connection now.
    LockAllProd,
    /// Ctrl+Shift+R: the diagram of the current connection / schema.
    OpenDiagram,
    /// Palette: bind / unbind the Space to a folder of .sql files.
    BindFolder,
    UnbindFolder,
    /// Ctrl+Shift+M: maximise the focused pane for now, or restore it.
    ToggleZoom,
    /// Palette: a new query in a new pane on the right.
    NewSplit,
    /// Palette: dissolve the focused pane's split group (keeps the tabs).
    Unsplit,
    /// Manual transactions: Commit (Ctrl+Alt+Enter), Rollback (Ctrl+Alt+Z), mode (Ctrl+Alt+T).
    TxCommit,
    TxRollback,
    TxMode,
    /// Palette: save the editor text (or selection) as a saved query.
    SaveQuery,
    /// Palette: the client-side variables of the tab (`@set`, `${name}`).
    ShowVariables,
    /// Palette: the Saved tab (queries and snippets).
    OpenSaved,
    /// Git panel: Ctrl+Shift+G toggles it; the others are palette commands.
    ToggleGit,
    GitCommit,
    GitPull,
    GitPush,
    GitFetch,
    GitSwitchBranch,
    GitRefresh,
    /// F2 in the schema tree / palette: rename the selected table or view.
    RenameObject,
    /// F4: opens the object whose name the editor's cursor is on (Oracle).
    OpenObject,
}

impl Locus {
    // ---- keys -------------------------------------------------------------

    /// A shell action arrived from a key binding: runs it, or lets the key go on
    /// to the next binding (the focused element's own) when it does not apply.
    pub(crate) fn on_shortcut(
        &mut self,
        s: Shortcut,
        esc: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) {
            cx.propagate();
            return;
        }
        let handled = self.perform(s, esc, window, cx);
        cx.notify();
        if !handled {
            cx.propagate();
        }
    }

    /// Runs one command (a key binding, or a palette / welcome entry). `esc`:
    /// it came from Esc, which does more than the other Cancel keys. Returns
    /// false when the command does not apply here.
    pub(crate) fn perform(
        &mut self,
        s: Shortcut,
        esc: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Esc on the Space popover closes it, keeping the colours it previews.
        if s == Shortcut::Cancel && self.space_pop.is_some() {
            self.close_space_popover(cx);
            return true;
        }
        // Esc closes the schema tree's rename field first.
        if s == Shortcut::Cancel && self.objects.update(cx, |o, cx| o.cancel_rename(window, cx)) {
            return true;
        }
        if s == Shortcut::Cancel && self.renaming.is_some() {
            self.renaming = None;
            cx.notify();
            return true;
        }
        // Ctrl+Enter in the Git commit box commits instead of running the editor's query.
        if s == Shortcut::Run && self.git.read(cx).msg_focused(window, cx) {
            self.git.update(cx, |g, cx| g.commit(window, cx));
            return true;
        }
        // A pop-out window has no sidebar to toggle; Ctrl+W closes the window (it is the only tab).
        if self.viewer {
            match s {
                Shortcut::ToggleSidebar | Shortcut::IconSidebar | Shortcut::FindSpace => {
                    return false;
                }
                Shortcut::CloseTab => {
                    if self.should_close(window, cx) {
                        window.remove_window();
                    }
                    return true;
                }
                _ => {}
            }
        }
        let tab = self.active_tab(cx);
        // History / Settings pages have no editor, results or file.
        if tab.read(cx).pageslot.kind.is_some()
            && matches!(
                s,
                Shortcut::Run
                    | Shortcut::RunStatement
                    | Shortcut::RunScript
                    | Shortcut::Cancel
                    | Shortcut::Save
                    | Shortcut::SaveAs
                    | Shortcut::Export
                    | Shortcut::SaveQuery
                    | Shortcut::OpenObject
            )
        {
            return false;
        }
        match s {
            Shortcut::Run => self.run_tab(tab, RunMode::All, None, window, cx),
            Shortcut::RunStatement => self.run_tab(tab, RunMode::Current, None, window, cx),
            Shortcut::RunScript => self.run_tab(tab, RunMode::Script, None, window, cx),
            Shortcut::Cancel => {
                // A diagram first closes its search, then clears its selection.
                if tab.read(cx).diagram.is_some()
                    && tab.update(cx, |t, cx| t.diagram_escape(window, cx))
                {
                    return true;
                }
                if tab.read(cx).structure.is_some()
                    && tab.update(cx, |t, cx| t.structure_escape(window, cx))
                {
                    return true;
                }
                // The order is `locus_core::util::keymap::esc_step` (unit-tested there).
                use locus_core::util::keymap::{EscState, EscStep, esc_step};
                let t = tab.read(cx);
                let state = EscState {
                    renaming: false,
                    page: false,
                    busy: t.busy(cx) || t.pg.paused,
                    find_open: t.find.is_some(),
                    cell_editing: t.grid_editing(window, cx),
                    in_editor: t
                        .editor
                        .read(cx)
                        .state
                        .read(cx)
                        .focus_handle(cx)
                        .contains_focused(window, cx),
                    zoomed: self.space().zoomed(),
                };
                match esc_step(state, esc) {
                    EscStep::CloseRename | EscStep::PassOn => return false,
                    EscStep::CancelQuery => tab.update(cx, |t, cx| t.cancel(cx)),
                    EscStep::CloseFind => tab.update(cx, |t, cx| t.close_find(window, cx)),
                    EscStep::CancelCellEdit => {
                        tab.update(cx, |t, cx| t.grid_cancel_edit(window, cx));
                    }
                    EscStep::LeaveZoom => {
                        if !self.leave_zoom(cx) {
                            return false;
                        }
                    }
                }
            }
            Shortcut::NewTab => self.new_tab(window, cx),
            Shortcut::NewWindow => self.new_window(window, cx),
            Shortcut::CloseTab => {
                let id = tab.read(cx).id.clone();
                self.close_tab(&id, window, cx);
            }
            Shortcut::NextTab => self.cycle_tab(1, window, cx),
            Shortcut::PrevTab => self.cycle_tab(-1, window, cx),
            Shortcut::Space(i) => {
                if i >= self.spaces.len() {
                    return false;
                }
                self.switch_space(i, window, cx);
            }
            Shortcut::NextSpace | Shortcut::PrevSpace => {
                let n = self.spaces.len();
                let i = if s == Shortcut::NextSpace {
                    (self.active_space + 1) % n
                } else {
                    (self.active_space + n - 1) % n
                };
                self.switch_space(i, window, cx);
            }
            Shortcut::ToggleSidebar => {
                let m = if self.sidebar == SidebarMode::Hidden {
                    SidebarMode::Full
                } else {
                    SidebarMode::Hidden
                };
                self.set_sidebar_mode(m, cx);
            }
            Shortcut::IconSidebar => {
                let m = if self.sidebar == SidebarMode::Icons {
                    SidebarMode::Full
                } else {
                    SidebarMode::Icons
                };
                self.set_sidebar_mode(m, cx);
            }
            Shortcut::SplitRight => self.split(None, SplitAxis::Row, false, window, cx),
            Shortcut::SplitDown => self.split(None, SplitAxis::Column, false, window, cx),
            Shortcut::SplitLeft => self.split(None, SplitAxis::Row, true, window, cx),
            Shortcut::SplitUp => self.split(None, SplitAxis::Column, true, window, cx),
            Shortcut::ClosePane => {
                let f = self.space().focused;
                self.close_pane(f, window, cx);
            }
            Shortcut::NextPane | Shortcut::PrevPane => {
                let n = self.space().panes().len();
                let f = self.space().focused;
                let next = if s == Shortcut::NextPane {
                    (f + 1) % n
                } else {
                    (f + n - 1) % n
                };
                self.focus_pane(next, window, cx);
            }
            Shortcut::OpenFile => self.open_file(window, cx),
            Shortcut::Save => self.save_tab(tab, false, false, window, cx),
            Shortcut::SaveAs => self.save_tab(tab, true, false, window, cx),
            Shortcut::Palette => self.open_palette(window, cx),
            Shortcut::FindSpace => self.open_space_search(window, cx),
            Shortcut::Settings => self.open_settings(window, cx),
            Shortcut::Export => tab.update(cx, |t, cx| t.export_current(window, cx)),
            Shortcut::ImportData => {
                if let Some(c) = tab.read(cx).conn_id.clone() {
                    self.open_import(c, String::new(), None, None, window, cx)
                }
            }
            Shortcut::ImportDbeaver => self.import_dbeaver(window, cx),
            Shortcut::ToggleSchema => self.toggle_right_panel(RightPanel::Schema, cx),
            Shortcut::History => self.open_history(window, cx),
            Shortcut::LockAllProd => self.lock_all_prod(cx),
            Shortcut::Format => self.format_sql(window, cx),
            Shortcut::Find => self.find_replace(false, window, cx),
            Shortcut::Replace => self.find_replace(true, window, cx),
            Shortcut::Explain => self.explain(false, window, cx),
            Shortcut::ExplainAnalyze => self.explain(true, window, cx),
            Shortcut::OpenDiagram => self.open_current_diagram(window, cx),
            Shortcut::BindFolder => self.bind_folder(window, cx),
            Shortcut::UnbindFolder => self.set_folder(None, cx),
            Shortcut::ToggleZoom => self.toggle_zoom(cx),
            Shortcut::NewSplit => self.new_split(window, cx),
            Shortcut::Unsplit => self.unsplit_current(window, cx),
            Shortcut::TxCommit => self.tx_end_active(true, window, cx),
            Shortcut::TxRollback => self.tx_end_active(false, window, cx),
            Shortcut::TxMode => self.tx_toggle_mode(window, cx),
            Shortcut::SaveQuery => self.save_query_dialog(window, cx),
            Shortcut::OpenSaved => self.open_saved(window, cx),
            Shortcut::ShowVariables => self.show_variables(window, cx),
            Shortcut::ToggleGit
            | Shortcut::GitCommit
            | Shortcut::GitPull
            | Shortcut::GitPush
            | Shortcut::GitFetch
            | Shortcut::GitSwitchBranch
            | Shortcut::GitRefresh => self.git_command(s, window, cx),
            Shortcut::OpenObject => self.open_object_at_cursor(window, cx),
            Shortcut::RenameObject => return self.rename_selected(false, window, cx),
        }
        cx.notify();
        true
    }
}

impl Shortcut {
    /// Its group in Settings › Shortcuts (a locale key).
    fn group(self) -> &'static str {
        use Shortcut::*;
        match self {
            Run | RunStatement | RunScript | Cancel | Explain | ExplainAnalyze | TxCommit
            | TxRollback | TxMode => "set.k_run",
            Format | Find | Replace | SaveQuery | ShowVariables | OpenObject => "set.k_edit",
            NewTab | NewWindow | CloseTab | NextTab | PrevTab | OpenFile | Save | SaveAs
            | Export | ImportData | OpenSaved | History => "set.k_files",
            Palette | Settings | SplitRight | SplitLeft | SplitUp | SplitDown | ClosePane
            | NextPane | PrevPane | ToggleZoom | NewSplit | Unsplit | ToggleSidebar
            | IconSidebar | ToggleSchema | OpenDiagram => "set.k_view",
            Space(_) | NextSpace | PrevSpace | FindSpace | BindFolder | UnbindFolder
            | ImportDbeaver | LockAllProd | RenameObject => "set.k_spaces",
            ToggleGit | GitCommit | GitPull | GitPush | GitFetch | GitSwitchBranch | GitRefresh => {
                "git.set_cat"
            }
        }
    }
}

/// Every command with its group in Settings › Shortcuts (a locale key), a group's commands
/// together: the palette itself, then what it lists.
pub(crate) fn commands() -> impl Iterator<Item = (Shortcut, &'static str)> {
    const GROUPS: [&str; 6] = [
        "set.k_run",
        "set.k_edit",
        "set.k_files",
        "set.k_view",
        "set.k_spaces",
        "git.set_cat",
    ];
    let all = || {
        let listed = crate::palette::ACTIONS.iter().map(|(s, _)| *s);
        std::iter::once(Shortcut::Palette).chain(listed)
    };
    GROUPS
        .into_iter()
        .flat_map(move |g| all().filter(move |s| s.group() == g).map(move |s| (s, g)))
}

/// What the palette and Settings call it.
pub(crate) fn command_name(s: Shortcut) -> String {
    let listed = crate::palette::ACTIONS.iter().find(|(a, _)| *a == s);
    match (s, listed) {
        (Shortcut::Palette, _) => t!("sp.k_palette").into_owned(),
        (Shortcut::Space(i), _) => format!("{} {}", t!("sp.k_space"), i + 1),
        (_, Some((_, k))) => t!(*k).into_owned(),
        _ => s.name().into(),
    }
}

/// [`command_name`] of the action `name` (without `locus::`).
pub(crate) fn name_of(name: &str) -> String {
    let spaces = (0..9).map(Shortcut::Space);
    let found = commands()
        .map(|(s, _)| s)
        .chain(spaces)
        .find(|s| s.name() == name);
    found.map_or_else(|| name.to_string(), command_name)
}
