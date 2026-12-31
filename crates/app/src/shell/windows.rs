//! More than one window: one MAIN window and any number of PAGE windows.
//!
//! - **Main window.** It has the Spaces, the sidebar and the panels, and alone writes
//!   `spaces.json`. There is never a second one.
//! - **Page window.** One page (query, table view, diagram, History, ...) and nothing else: no
//!   sidebar, rail or Space name. "Open this page in a new window" moves the tab in front there.
//!   It never becomes a full window: whatever would open another tab opens it in the main window
//!   ([`Locus::in_main`]), which is opened again from `spaces.json` if it was closed.
//! - **Going back.** "Move back to main window" moves the page. Closing a page window puts a tab
//!   that holds query text back in the main window's list, without taking focus; a table view
//!   or a diagram just closes, after asking about what would be lost.
//! - **Query text is never only in a page window.** The page window keeps a draft of it in
//!   [`Shared`], which the main window writes to `spaces.json` with its own tabs; with no main
//!   window, the page window writes it into the file itself. So quitting, updating or a crash
//!   keeps it, and the next start shows it as a tab of its Space.
//! - **Front window.** Things that must happen once, not once per window (an MCP confirm
//!   dialog, an MCP history entry, the toast host), go to the window used last.
//! - **Connections.** `connections.json` is shared; a window picks up another window's
//!   changes when it is activated (`Locus::reload_conns`).
use super::*;
use locus_core::workspace::spaces::TabPage;

/// What every window of the app starts from: the kit's title bar, and on Linux the frame Locus
/// draws itself. GPUI asks for the desktop's own title bar by default, which KDE would show
/// above ours.
fn rows_view(to: &crate::results::grid::RowRef) -> locus_core::query::table_view::TableView {
    let mut view = locus_core::query::table_view::TableView::new(&to.schema, &to.table);
    view.filter = to.filter.clone();
    view
}

pub(crate) fn window_options() -> WindowOptions {
    let mut opts = TitleBar::window_options();
    if cfg!(target_os = "linux") {
        opts.window_decorations = Some(WindowDecorations::Client);
        // The name of the desktop entry (locus.desktop): gives the window its icon.
        opts.app_id = Some("locus".into());
    }
    opts
}

/// The visible window inside `Window::viewport_size`, in the coordinates of mouse events. On Linux
/// the viewport also holds the shadow Locus draws around its window (20 px a side, none on a side
/// at a screen edge); elsewhere the two are the same.
pub(crate) fn frame(window: &Window) -> Bounds<Pixels> {
    let pad = gpui_kit::component::window_paddings(window);
    let view = window.viewport_size();
    Bounds::new(
        point(pad.left, pad.top),
        size(
            view.width - pad.left - pad.right,
            view.height - pad.top - pad.bottom,
        ),
    )
}

/// App-wide state shared by every window (a global).
pub(crate) struct Shared {
    pub history: Entity<crate::history::History>,
    pub saved: Entity<crate::saved::SavedLib>,
    windows: Vec<Win>,
    /// The window used last.
    front: Option<EntityId>,
    /// The query text held by page windows.
    drafts: Vec<Draft>,
}

impl Global for Shared {}

struct Win {
    locus: WeakEntity<Locus>,
    handle: AnyWindowHandle,
    /// A page window. Kept here: the entity may be in use when this is asked.
    page: bool,
}

/// The tab of a page window, to be saved as a tab of the Space it came from.
#[derive(Clone)]
struct Draft {
    window: EntityId,
    space: String,
    data: TabData,
}

impl Shared {
    /// The shared stores: created by the first window, handed to the others.
    pub(crate) fn stores(
        persist: bool,
        cx: &mut App,
    ) -> (
        Entity<crate::history::History>,
        Entity<crate::saved::SavedLib>,
    ) {
        if let Some(s) = cx.try_global::<Shared>() {
            return (s.history.clone(), s.saved.clone());
        }
        let history = cx.new(|_| crate::history::History::new(persist));
        let saved = cx.new(|_| crate::saved::SavedLib::new(persist));
        cx.set_global(Shared {
            history: history.clone(),
            saved: saved.clone(),
            windows: Vec::new(),
            front: None,
            drafts: Vec::new(),
        });
        (history, saved)
    }

    fn alive(&mut self) -> Vec<(Entity<Locus>, AnyWindowHandle)> {
        self.windows.retain(|w| w.locus.upgrade().is_some());
        self.windows
            .iter()
            .filter_map(|w| Some((w.locus.upgrade()?, w.handle)))
            .collect()
    }
}

fn shared(cx: &mut App) -> Option<&mut Shared> {
    cx.has_global::<Shared>().then(|| cx.global_mut::<Shared>())
}

/// The main window, while it is open.
pub(crate) fn main_window(cx: &mut App) -> Option<(Entity<Locus>, AnyWindowHandle)> {
    let open = cx.windows();
    shared(cx)?
        .windows
        .iter()
        .filter(|w| !w.page && open.contains(&w.handle))
        .find_map(|w| Some((w.locus.upgrade()?, w.handle)))
}

/// Adds a window; it is the front one.
pub(crate) fn register(me: &Entity<Locus>, handle: AnyWindowHandle, page: bool, cx: &mut App) {
    let s = cx.global_mut::<Shared>();
    s.windows.push(Win {
        locus: me.downgrade(),
        handle,
        page,
    });
    s.front = Some(me.entity_id());
}

pub(crate) fn set_front(id: EntityId, cx: &mut App) {
    if let Some(s) = shared(cx) {
        s.front = Some(id);
    }
}

/// Whether window `id` is the one used last (the oldest one when that window is gone).
pub(crate) fn is_front(id: EntityId, cx: &mut App) -> bool {
    let Some(s) = shared(cx) else {
        return true;
    };
    let alive = s.alive();
    match s.front {
        Some(f) if alive.iter().any(|(l, _)| l.entity_id() == f) => f == id,
        _ => alive.first().is_none_or(|(l, _)| l.entity_id() == id),
    }
}

/// Every other open window.
pub(crate) fn others(me: EntityId, cx: &mut App) -> Vec<(Entity<Locus>, AnyWindowHandle)> {
    shared(cx)
        .map(|s| {
            s.alive()
                .into_iter()
                .filter(|(l, _)| l.entity_id() != me)
                .collect()
        })
        .unwrap_or_default()
}

/// A window went away: its draft goes with it, and the oldest one left takes the toasts.
fn released(id: EntityId, cx: &mut App) {
    let Some(s) = shared(cx) else {
        return;
    };
    s.drafts.retain(|d| d.window != id);
    let Some((next, _)) = s.alive().into_iter().next() else {
        return;
    };
    next.update(cx, |l, cx| {
        toast::use_host(&l.toasts, cx);
        cx.notify();
    });
}

/// How a window starts.
pub(crate) enum Start {
    /// The first window: restore `spaces.json` (or the first-run Space with this SQL).
    Restore(String),
    /// The main window, opened again for a page window (whose connection list this is).
    Reopen(Vec<SavedConnection>),
    /// A page window: one tab, no sidebar, with the connection list of the window it came from.
    Page(Box<SpacesFile>, Vec<SavedConnection>),
}

/// Whether the tab holds query text, which closing its window must not lose.
fn keeps_text(data: &TabData) -> bool {
    data.page.is_none()
        && data.table_view.is_none()
        && data.diagram.is_none()
        && !data.sql.trim().is_empty()
}

/// The Space for a tab: the one it came from, else the active one if it has the connection,
/// else the first that has it, else the active one.
fn home_space(
    file: &[(&str, &[String])],
    active: usize,
    origin: &str,
    conn: Option<&str>,
) -> usize {
    let has = |i: usize| conn.is_some_and(|c| file[i].1.iter().any(|x| x == c));
    file.iter()
        .position(|(id, _)| *id == origin)
        .or_else(|| has(active).then_some(active))
        .or_else(|| (0..file.len()).find(|i| has(*i)))
        .unwrap_or(active)
}

/// Writes a page window's tab into `file`: over the tab of the same id, else as a new tab of
/// its Space. With `keep` off the tab is taken out instead.
fn put_in_file(file: &mut SpacesFile, origin: &str, data: &TabData, keep: bool) {
    if file.spaces.is_empty() {
        return;
    }
    let at = file.spaces.iter().enumerate().find_map(|(s, sp)| {
        let t = sp.tabs.iter().position(|t| t.id == data.id)?;
        Some((s, t))
    });
    match at {
        Some((s, t)) if keep => file.spaces[s].tabs[t] = data.clone(),
        Some((s, t)) => {
            file.spaces[s].tabs.remove(t);
        }
        None if keep => {
            let spaces: Vec<_> = file
                .spaces
                .iter()
                .map(|s| (s.id.as_str(), s.connections.as_slice()))
                .collect();
            let active = file.active_space.min(spaces.len() - 1);
            let i = home_space(&spaces, active, origin, data.conn_id.as_deref());
            let space = &mut file.spaces[i];
            if let Some(c) = &data.conn_id
                && !space.connections.contains(c)
            {
                space.connections.push(c.clone());
            }
            space.tabs.push(data.clone());
        }
        None => {}
    }
}

/// Adds the text held by page windows to what the main window is about to save.
pub(crate) fn add_drafts(file: &mut SpacesFile, cx: &mut App) {
    let Some(s) = shared(cx) else {
        return;
    };
    for d in &s.drafts {
        // Still a tab of the main window (being moved): that one is current.
        if !file
            .spaces
            .iter()
            .any(|s| s.tabs.iter().any(|t| t.id == d.data.id))
        {
            put_in_file(file, &d.space, &d.data, true);
        }
    }
}

/// Takes the tabs that page windows hold out of a file about to be restored.
pub(crate) fn leave_out_drafts(file: &mut SpacesFile, cx: &mut App) {
    let Some(s) = shared(cx) else {
        return;
    };
    for space in &mut file.spaces {
        space
            .tabs
            .retain(|t| !s.drafts.iter().any(|d| d.data.id == t.id));
    }
}

/// Changes `spaces.json` for a page window, while there is no main window to do it.
fn write_to_file(origin: &str, data: &TabData, keep: bool, cx: &mut App) {
    let Some(mut file) = SpacesFile::load() else {
        return;
    };
    put_in_file(&mut file, origin, data, keep);
    if let Err(e) = file.save() {
        log::warn!("spaces.json could not be saved: {e}");
        toast::show(
            t!("dataerr.spaces_save", msg = e.to_string()).to_string(),
            cx,
        );
    }
}

/// Opens the main window again, restored from `spaces.json`.
fn reopen_main(
    store: Store,
    rt: tokio::runtime::Handle,
    conns: Vec<SavedConnection>,
    cx: &mut App,
) -> Option<(Entity<Locus>, AnyWindowHandle)> {
    let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
    open_locus(store, rt, Start::Reopen(conns), bounds, cx);
    main_window(cx)
}

/// Opens a window holding a `Locus`; `false` (and a toast) when it could not be opened.
fn open_locus(
    store: Store,
    rt: tokio::runtime::Handle,
    start: Start,
    bounds: Bounds<Pixels>,
    cx: &mut App,
) -> bool {
    let mut opts = window_options();
    opts.window_bounds = Some(WindowBounds::Windowed(bounds));
    opts.window_min_size = Some(size(px(720.), px(480.)));
    if let Some(tb) = &mut opts.titlebar {
        tb.title = Some(t!("app.title").to_string().into());
    }
    let result = gpui_kit::open_window(opts, cx, move |window, cx| {
        apply_theme(window, cx);
        cx.new(|cx| Locus::build(store, rt, start, window, cx))
    });
    if let Err(e) = result {
        log::warn!("new window could not be opened: {e}");
        toast::show(
            t!("shell.window_failed", msg = e.to_string()).to_string(),
            cx,
        );
        return false;
    }
    true
}

/// Commands about what a page window does not have: Spaces, sidebar, panels, splits and a
/// second tab.
pub(crate) fn main_only(s: Shortcut) -> bool {
    use Shortcut::*;
    matches!(
        s,
        NewWindow
            | ToggleSidebar
            | IconSidebar
            | ToggleSchema
            | FindSpace
            | Space(_)
            | NextSpace
            | PrevSpace
            | BindFolder
            | UnbindFolder
            | SplitRight
            | SplitLeft
            | SplitUp
            | SplitDown
            | ClosePane
            | NextPane
            | PrevPane
            | ToggleZoom
            | NewSplit
            | Unsplit
            | NextTab
            | PrevTab
            | ToggleGit
            | GitCommit
            | GitPull
            | GitPush
            | GitFetch
            | GitSwitchBranch
            | GitRefresh
            | RenameObject
    )
}

impl Locus {
    /// The file of a page window: one Space with the look, connections and folder of the active
    /// one (and its id, so the tab finds its way back), holding `tab`.
    fn window_file(&self, tab: TabData, cx: &App) -> SpacesFile {
        let s = self.space();
        let mut connections = s.connections.clone();
        if let Some(c) = &tab.conn_id
            && !connections.contains(c)
        {
            connections.push(c.clone());
        }
        let mut file = self.snapshot(cx);
        file.spaces = vec![SpaceData {
            id: s.id.clone(),
            name: s.name.clone(),
            color: s.color,
            icon: s.icon.clone(),
            custom_hue: Some(s.theme.primary().h),
            theme: Some(s.theme.clone()),
            connections,
            tabs: vec![tab],
            active_tab: None,
            layout: None,
            focused_pane: 0,
            view: s.view,
            folder: s.folder.clone(),
            groups: Default::default(),
        }];
        file.active_space = 0;
        file.sidebar = SidebarMode::Hidden;
        file.right_panel = None;
        file
    }

    /// Opens a page window on `tab`, a little down and to the right of this one.
    fn open_page_window(&self, tab: TabData, window: &Window, cx: &mut App) -> bool {
        let file = self.window_file(tab, cx);
        // Maximised: the size it would have restored to.
        let mut b = match window.window_bounds() {
            WindowBounds::Windowed(b)
            | WindowBounds::Maximized(b)
            | WindowBounds::Fullscreen(b) => b,
        };
        b.origin += point(px(28.), px(28.));
        let start = Start::Page(Box::new(file), self.conns.clone());
        open_locus(self.store.clone(), self.pool.rt().clone(), start, b, cx)
    }

    /// In a page window, runs `then` in the main window instead: in the Space that has `conn`
    /// (else the active one, which gets it), with the window brought forward.
    pub(crate) fn in_main(
        &mut self,
        conn: Option<String>,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Locus, &mut Window, &mut Context<Locus>) + 'static,
    ) {
        let (store, rt, conns) = (
            self.store.clone(),
            self.pool.rt().clone(),
            self.conns.clone(),
        );
        cx.defer(move |cx| {
            let Some((main, handle)) =
                main_window(cx).or_else(|| reopen_main(store, rt, conns, cx))
            else {
                return;
            };
            let _ = handle.update(cx, |_, window, cx| {
                main.update(cx, |m, cx| {
                    m.reload_conns(cx);
                    if let Some(c) = &conn {
                        m.go_to_conn(c, window, cx);
                    }
                    then(m, window, cx);
                });
                window.activate_window();
            });
        });
    }

    /// Shows the Space that has `conn`, adding it to the active one when none does.
    fn go_to_conn(&mut self, conn: &str, window: &mut Window, cx: &mut Context<Self>) {
        let has = |s: &Space| s.connections.iter().any(|c| c == conn);
        if !has(self.space()) {
            match self.spaces.iter().position(has) {
                Some(i) => self.switch_space(i, window, cx),
                None => self.ensure_conn_in_space(conn, cx),
            }
        }
    }

    /// Takes a page window's tab into this, the main window. With `show` it comes to the front.
    fn adopt(
        &mut self,
        data: TabData,
        origin: &str,
        show: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Already here: the same tab, or the one History / Settings / Saved of a Space.
        let single = matches!(
            data.page,
            Some(TabPage::History | TabPage::Settings | TabPage::Saved)
        );
        let spaces: Vec<_> = self
            .spaces
            .iter()
            .map(|s| (s.id.as_str(), s.connections.as_slice()))
            .collect();
        let i = home_space(&spaces, self.active_space, origin, data.conn_id.as_deref());
        let found = self.spaces.iter().enumerate().find_map(|(si, s)| {
            s.tabs.iter().find_map(|t| {
                let t = t.read(cx);
                (t.id == data.id || (single && si == i && t.pageslot.kind == data.page))
                    .then(|| (si, t.id.clone()))
            })
        });
        let (i, id) = match found {
            Some(found) => found,
            None => {
                if let Some(c) = &data.conn_id
                    && !self.spaces[i].connections.contains(c)
                    && self.conns.iter().any(|x| &x.id == c)
                {
                    self.spaces[i].connections.push(c.clone());
                }
                let tab = self.make_tab(&data, window, cx);
                self.spaces[i].add_tab(tab, cx);
                self.sync_space_conns(i, cx);
                (i, data.id)
            }
        };
        if show {
            if i != self.active_space {
                self.switch_space(i, window, cx);
            }
            self.show_tab(&id, window, cx);
        }
        self.save_now(cx);
        cx.notify();
    }

    /// Hands this page window's tab to the main window (`show`: opening it again if need be).
    pub(crate) fn send_home(&mut self, data: TabData, show: bool, cx: &mut Context<Self>) {
        let origin = self.space().id.clone();
        if !show && main_window(cx).is_none() {
            if self.store.persists() {
                write_to_file(&origin, &data, true, cx);
            }
            return;
        }
        let (store, rt, conns) = (
            self.store.clone(),
            self.pool.rt().clone(),
            self.conns.clone(),
        );
        let persist = store.persists();
        cx.defer(move |cx| {
            let home = main_window(cx)
                .or_else(|| show.then(|| reopen_main(store, rt, conns, cx)).flatten());
            let adopted = home.is_some_and(|(main, handle)| {
                handle
                    .update(cx, |_, window, cx| {
                        main.update(cx, |m, cx| m.adopt(data.clone(), &origin, show, window, cx));
                        if show {
                            window.activate_window();
                        }
                    })
                    .is_ok()
            });
            // The main window closed in the meantime: into the file.
            if !adopted && persist {
                write_to_file(&origin, &data, true, cx);
            }
        });
    }

    /// A page window's save: its query text, for the main window to write (or written here).
    pub(crate) fn keep_page_text(&mut self, cx: &mut Context<Self>) {
        if !self.page_window || self.left {
            return;
        }
        let data = self.active_tab(cx).read(cx).data(cx);
        let (window, space) = (cx.entity_id(), self.space().id.clone());
        let keep = keeps_text(&data);
        let mut had = false;
        if let Some(s) = shared(cx) {
            had = s.drafts.iter().any(|d| d.window == window);
            s.drafts.retain(|d| d.window != window);
            if keep {
                s.drafts.push(Draft {
                    window,
                    space: space.clone(),
                    data: data.clone(),
                });
            }
        }
        match main_window(cx) {
            Some((main, _)) => {
                let main = main.downgrade();
                cx.defer(move |cx| {
                    let _ = main.update(cx, |m, cx| m.schedule_save(cx));
                });
            }
            None if self.store.persists() && (keep || had) => {
                write_to_file(&space, &data, keep, cx)
            }
            None => {}
        }
    }

    /// The window is about to close: a page window's query text goes to the main window.
    pub(crate) fn leaving(&mut self, cx: &mut Context<Self>) {
        if !self.page_window || self.left {
            return;
        }
        self.keep_page_text(cx);
        self.left = true;
        let data = self.active_tab(cx).read(cx).data(cx);
        if keeps_text(&data) {
            self.send_home(data, false, cx);
        }
    }

    /// Whether closing or moving `tab` would throw away work that is not in its data: edits
    /// of a result grid or of a table's structure that were not applied.
    fn unkept(tab: &Entity<QueryTab>, cx: &App) -> bool {
        let t = tab.read(cx);
        t.has_staged_edits(cx) || t.has_structure_changes()
    }

    /// Asks before `unkept` work is lost; `then` runs when the user agrees.
    pub(crate) fn confirm_lose(
        &mut self,
        tab: &Entity<QueryTab>,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: crate::prod::Cont,
    ) -> bool {
        if !Self::unkept(tab, cx) {
            return false;
        }
        self.confirm_discard(
            t!("shell.page_discard_title").into_owned(),
            t!("shell.page_discard_body").into_owned(),
            then,
            window,
            cx,
        );
        true
    }

    /// Whether a tab can leave for another window: a running query or an open transaction
    /// belongs to this window's connection.
    pub(crate) fn can_move_to_window(&self, id: &str, cx: &App) -> bool {
        self.space().tab(id, cx).is_some_and(|t| {
            let t = t.read(cx);
            !t.busy(cx) && !t.tx.needs_prompt()
        })
    }

    /// "Open this page in a new window": the tab (text, file, connection, page, diagram or
    /// table view; not its result rows) moves to a page window.
    pub(crate) fn move_tab_to_new_window(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_move_to_window(id, cx) {
            toast::show(t!("shell.move_window_busy").to_string(), cx);
            return;
        }
        let Some(tab) = self.space().tab(id, cx) else {
            return;
        };
        let id2 = id.to_string();
        let then: crate::prod::Cont =
            std::rc::Rc::new(move |wb, window, cx| wb.move_tab_out(&id2, window, cx));
        if !self.confirm_lose(&tab, window, cx, then) {
            self.move_tab_out(id, window, cx);
        }
    }

    fn move_tab_out(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.space().tab(id, cx) else {
            return;
        };
        let mut data = tab.read(cx).data(cx);
        data.pinned = false;
        // No window, no move: the tab stays here with its text.
        if self.open_page_window(data, window, cx) {
            self.close_tab_now(id, window, cx);
        }
    }

    /// The command and the header button: the tab in front moves to a page window.
    pub(crate) fn pop_out_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.active_tab(cx).read(cx).id.clone();
        self.move_tab_to_new_window(&id, window, cx);
    }

    /// "Move back to main window", in a page window.
    pub(crate) fn move_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tab = self.active_tab(cx);
        let id = tab.read(cx).id.clone();
        if !self.can_move_to_window(&id, cx) {
            toast::show(t!("shell.move_window_busy").to_string(), cx);
            return;
        }
        let then: crate::prod::Cont =
            std::rc::Rc::new(|wb, window, cx| wb.move_back_now(window, cx));
        if !self.confirm_lose(&tab, window, cx, then) {
            self.move_back_now(window, cx);
        }
    }

    fn move_back_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut data = self.active_tab(cx).read(cx).data(cx);
        data.pinned = false;
        self.keep_page_text(cx);
        self.left = true;
        self.send_home(data, true, cx);
        // Closed after the main window has opened: with no window left Locus quits.
        let (me, handle) = (cx.entity(), window.window_handle());
        cx.defer(move |cx| {
            if main_window(cx).is_none() {
                // It could not be opened: the page stays here.
                me.update(cx, |l, _| l.left = false);
                return;
            }
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        });
    }

    /// "Open in new window" on a table in the schema tree: its table view alone in a viewer
    /// window (the table view runs when the window first shows it).
    pub(crate) fn open_table_window(
        &mut self,
        conn_id: String,
        schema: String,
        table: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut data = self.blank_tab(Some(conn_id), cx);
        data.table_view = Some(locus_core::query::table_view::TableView::new(schema, table));
        self.open_page_window(data, window, cx);
    }

    /// The rows a result cell links to, as a table view alone in a page window.
    pub(crate) fn open_rows_window(
        &mut self,
        conn_id: String,
        to: &crate::results::grid::RowRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut data = self.blank_tab(Some(conn_id), cx);
        data.table_view = Some(rows_view(to));
        self.open_page_window(data, window, cx);
    }

    /// The rows a result cell links to, as a table view beside tab `from`. The next ones
    /// opened from that tab take the same pane.
    pub(crate) fn open_rows_beside(
        &mut self,
        from: &str,
        conn_id: String,
        to: &crate::results::grid::RowRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.page_window {
            // One page and no panes: a window of its own.
            return self.open_rows_window(conn_id, to, window, cx);
        }
        let Some(kind) = self.conns.iter().find(|c| c.id == conn_id).map(|c| c.kind) else {
            return;
        };
        let view = rows_view(to);
        let beside = self
            .rows_beside
            .get(from)
            .filter(|id| self.space().panes().contains(id))
            .and_then(|id| self.space().tab(id, cx))
            .filter(|t| {
                let t = t.read(cx);
                t.table_mode.is_some()
                    && t.conn_id.as_ref() == Some(&conn_id)
                    && !t.busy(cx)
                    && !t.has_staged_edits(cx)
            });
        if let Some(tab) = beside {
            tab.update(cx, |t, cx| t.enter_table_mode(view, kind, window, cx));
            let sql = tab.read(cx).table_sql();
            self.run_tab(tab, RunMode::Script, sql, window, cx);
            self.schedule_save(cx);
            return cx.notify();
        }
        let mut data = self.blank_tab(Some(conn_id), cx);
        data.table_view = Some(view);
        let tab = self.make_tab(&data, window, cx);
        self.space_mut().add_tab(tab, cx);
        self.sync_space_conns(self.active_space, cx);
        self.rows_beside.insert(from.to_string(), data.id.clone());
        self.split_with(&data.id, from, window, cx);
        // The result it came from keeps the focus.
        self.show_tab(from, window, cx);
    }

    /// "Show relations in new window": the diagram centred on a table, alone in a page window.
    pub(crate) fn open_relations_window(
        &mut self,
        conn_id: String,
        schema: String,
        table: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scope = er_diagram::Scope::Centre {
            table: format!("{schema}.{table}"),
            depth: er_diagram::Depth::Hops(1),
        };
        let data = self.diagram_tab_data(conn_id, schema, scope, cx);
        self.open_page_window(data, window, cx);
    }

    /// The header button that moves the page between the windows: back to the main window in
    /// a page window, out of it on a table view or diagram.
    pub(crate) fn window_button(
        &self,
        tab: &Entity<QueryTab>,
        cx: &mut Context<Self>,
    ) -> Option<btn::Btn> {
        if self.page_window {
            let button = btn::icon("move-back", crate::shell::icons::icon("dock-back"))
                .tooltip(t!("shell.move_back").into_owned())
                .on_click(cx.listener(|this, _, window, cx| this.move_back(window, cx)));
            return Some(button);
        }
        let t = tab.read(cx);
        (t.table_mode.is_some() || t.diagram.is_some()).then(|| {
            btn::icon("pop-out", crate::shell::icons::icon("external-link"))
                .tooltip(keymap::with_key(
                    t!("actions.new_window"),
                    Shortcut::NewWindow,
                    cx,
                ))
                .on_click(cx.listener(|this, _, window, cx| this.pop_out_active(window, cx)))
        })
    }

    /// Whether this window writes `spaces.json`.
    pub(crate) fn saves_spaces(&self) -> bool {
        !self.page_window && self.store.persists()
    }

    /// Picks up connections another window saved or deleted (activation).
    pub(crate) fn reload_conns(&mut self, cx: &mut Context<Self>) {
        if !self.store.persists() {
            return;
        }
        let list = self.store.load();
        let same = list.len() == self.conns.len()
            && list
                .iter()
                .zip(&self.conns)
                .all(|(a, b)| serde_json::to_value(a).ok() == serde_json::to_value(b).ok());
        if same {
            return;
        }
        let gone: Vec<String> = self
            .conns
            .iter()
            .filter(|c| !list.iter().any(|x| x.id == c.id))
            .map(|c| c.id.clone())
            .collect();
        let changed: Vec<String> = list
            .iter()
            .filter(|c| {
                self.conns.iter().any(|x| {
                    x.id == c.id && serde_json::to_value(x).ok() != serde_json::to_value(*c).ok()
                })
            })
            .map(|c| c.id.clone())
            .collect();
        self.conns = list;
        self.init_prod_locks();
        self.sync_mcp_conns(cx);
        for id in gone.iter().chain(&changed) {
            self.pool
                .retire_with_reason(id, "changed in another window");
            self.prod_conn_closed(id, cx);
        }
        for s in &mut self.spaces {
            s.connections.retain(|c| !gone.contains(c));
        }
        for t in self
            .spaces
            .iter()
            .flat_map(|s| s.tabs.iter())
            .cloned()
            .collect::<Vec<_>>()
        {
            t.update(cx, |t, cx| {
                if t.conn_id.as_ref().is_some_and(|c| gone.contains(c)) {
                    t.conn_id = None;
                    cx.notify();
                }
            });
        }
        for i in 0..self.spaces.len() {
            self.sync_space_conns(i, cx);
        }
        self.schedule_save(cx);
        cx.notify();
    }

    /// Makes this entity one window of the app: listed, front when used, and the oldest
    /// window left takes over what it held once it is gone. Called at the end of `build`.
    pub(crate) fn join_windows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity();
        let id = me.entity_id();
        register(&me, window.window_handle(), self.page_window, cx);
        cx.on_release(move |_, cx| released(id, cx)).detach();
        self.keep_page_text(cx);
        self._subs.push(
            cx.observe_window_activation(window, move |this, window, cx| {
                if window.is_window_active() {
                    // "Transparency effects" may have been switched in Windows meanwhile.
                    if crate::shell::style::material_changed(cx) {
                        apply_theme(window, cx);
                    }
                    set_front(id, cx);
                    toast::use_host(&this.toasts, cx);
                    this.reload_conns(cx);
                    // The accent follows this window's Space now.
                    cx.notify();
                }
            }),
        );
        // Settings saved in one window: theme, fonts and motion in all of them.
        self._subs
            .push(cx.observe_global_in::<crate::settings::AppSettings>(
                window,
                |this, window, cx| {
                    this.reduce_motion = crate::settings::get(cx).reduce_motion;
                    apply_theme(window, cx);
                    this.refresh_grids(cx);
                    cx.notify();
                },
            ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::ui_tests::{in_window, locus, sqlite};
    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestQueryExt as _;
    use locus_core::connection::store::Env;
    // `super::*` brings GPUI's `test` macro; plain `#[test]` must stay Rust's.
    use std::prelude::v1::test;

    fn blank() -> TabData {
        serde_json::from_value(serde_json::json!({ "id": "t" })).expect("a tab")
    }

    fn window_count(cx: &mut TestAppContext) -> usize {
        cx.update(|cx| cx.windows().len())
    }

    /// The `Locus` of the other window.
    fn other_of(cx: &mut TestAppContext, me: &Entity<Locus>) -> (Entity<Locus>, AnyWindowHandle) {
        cx.update(|cx| others(me.entity_id(), cx))
            .into_iter()
            .next()
            .expect("a second window")
    }

    fn main_of(cx: &mut TestAppContext) -> (Entity<Locus>, AnyWindowHandle) {
        cx.update(main_window).expect("a main window")
    }

    /// One dev SQLite connection, its main window.
    fn demo(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Locus>) {
        locus(
            cx,
            1300.,
            vec![sqlite("d1", "demo", Env::Dev)],
            &["d1"],
            Some("d1"),
        )
    }

    /// Runs `f` on the `Locus` of window `h`, then lets what it deferred happen.
    fn act(
        cx: &mut TestAppContext,
        h: AnyWindowHandle,
        l: &Entity<Locus>,
        f: impl FnOnce(&mut Locus, &mut Window, &mut Context<Locus>),
    ) {
        in_window(cx, h, |window, cx| l.update(cx, |l, cx| f(l, window, cx)));
        cx.run_until_parked();
    }

    /// The text of the tabs of the active Space, in order.
    fn texts(cx: &mut TestAppContext, l: &Entity<Locus>) -> Vec<String> {
        l.read_with(cx, |l, cx| {
            let tabs = l.space().tabs.iter();
            tabs.map(|t| t.read(cx).data(cx).sql).collect()
        })
    }

    /// A main window with a second query tab, "SELECT 42;", moved to a page window.
    fn with_page(
        cx: &mut TestAppContext,
    ) -> (
        (AnyWindowHandle, Entity<Locus>),
        (AnyWindowHandle, Entity<Locus>),
    ) {
        let (h, a) = demo(cx);
        act(cx, h, &a, |l, window, cx| {
            l.open_sql_tab("d1".into(), "SELECT 42;".into(), false, window, cx)
        });
        act(cx, h, &a, |l, window, cx| {
            l.perform(Shortcut::NewWindow, false, window, cx);
        });
        let (b, bh) = other_of(cx, &a);
        ((h, a), (bh, b))
    }

    #[gpui_kit::test]
    fn new_window_moves_the_tab_in_front_to_a_page_window(cx: &mut TestAppContext) {
        let ((h, a), (bh, b)) = with_page(cx);
        assert_eq!(window_count(cx), 2);
        // Gone here, there in the page window, with its text and connection.
        assert_eq!(texts(cx, &a), ["SELECT 1;"]);
        assert_eq!(texts(cx, &b), ["SELECT 42;"]);
        assert!(b.read_with(cx, |l, cx| l.page_window
            && l.spaces.len() == 1
            && l.active_tab(cx).read(cx).conn_id.as_deref() == Some("d1")));
        assert!(!a.read_with(cx, |l, _| l.page_window));
        // The page window is the page: the command does nothing more there.
        act(cx, bh, &b, |l, window, cx| {
            assert!(!l.perform(Shortcut::NewWindow, false, window, cx));
        });
        // The only tab of the Space: the main window keeps a blank query tab.
        act(cx, h, &a, |l, window, cx| {
            l.perform(Shortcut::NewWindow, false, window, cx);
        });
        assert_eq!(window_count(cx), 3);
        assert_eq!(texts(cx, &a), [""]);
        // History and saved queries are one store for the app.
        assert_eq!(
            a.read_with(cx, |l, _| l.history.entity_id()),
            b.read_with(cx, |l, _| l.history.entity_id())
        );
    }

    #[gpui_kit::test]
    fn what_opens_a_tab_in_a_page_window_opens_it_in_the_main_window(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let ((_, a), (bh, b)) = with_page(cx);
        let page = b.read_with(cx, |l, cx| l.active_tab(cx).entity_id());
        // The main window is on another Space, which lacks the connection.
        let (_, mh) = main_of(cx);
        act(cx, mh, &a, |l, window, cx| {
            let n = l.push_space(window, cx);
            l.switch_space(n, window, cx);
        });
        let count = |cx: &mut TestAppContext| a.read_with(cx, |l, _| l.spaces[0].tabs.len());
        let mut tabs = count(cx);
        type Open = fn(&mut Locus, &mut Window, &mut Context<Locus>);
        let opens: [(&str, Open); 8] = [
            ("new tab", |l, w, cx| l.new_tab(w, cx)),
            ("SQL", |l, w, cx| {
                l.open_query("d1".into(), "SELECT 2".into(), w, cx)
            }),
            ("table", |l, w, cx| {
                l.open_table_view("d1".into(), "main".into(), "users".into(), w, cx)
            }),
            ("relations", |l, w, cx| {
                l.open_relations("d1".into(), "main".into(), "users".into(), w, cx)
            }),
            ("structure", |l, w, cx| {
                l.open_structure("d1".into(), "main".into(), "users".into(), w, cx)
            }),
            ("draft", |l, w, cx| {
                l.open_sql_draft("d1".into(), "SELECT 3".into(), w, cx)
            }),
            ("history", |l, w, cx| l.open_history(w, cx)),
            ("diagram SQL", |l, w, cx| {
                l.open_sql_tab("d1".into(), "SELECT 4".into(), false, w, cx)
            }),
        ];
        for (what, open) in opens {
            act(cx, bh, &b, open);
            tabs += 1;
            assert_eq!(count(cx), tabs, "{what}");
            assert_eq!(a.read_with(cx, |l, _| l.active_space), 0, "{what}");
            assert!(
                b.read_with(cx, |l, cx| l.page_window
                    && l.space().tabs.len() == 1
                    && l.active_tab(cx).entity_id() == page),
                "{what}"
            );
        }
        assert_eq!(window_count(cx), 2);
        // A connection no Space has is added to the active one.
        act(cx, mh, &a, |l, window, cx| {
            l.spaces[0].connections.clear();
            l.switch_space(1, window, cx);
        });
        act(cx, bh, &b, |l, window, cx| {
            l.open_sql_tab("d1".into(), "SELECT 5".into(), false, window, cx)
        });
        assert!(a.read_with(cx, |l, _| l.active_space == 1
            && l.space().connections == ["d1"]));
    }

    #[gpui_kit::test]
    fn a_closed_main_window_is_opened_again(cx: &mut TestAppContext) {
        let ((h, a), (bh, b)) = with_page(cx);
        act(cx, h, &a, |l, window, cx| l.close_window(window, cx));
        drop(a);
        cx.run_until_parked();
        // The page window goes on working, and stays one.
        assert_eq!(window_count(cx), 1);
        assert!(b.read_with(cx, |l, _| l.page_window && !l.saves_spaces()));
        act(cx, bh, &b, |l, window, cx| {
            l.open_sql_tab("d1".into(), "SELECT 2".into(), false, window, cx)
        });
        assert_eq!(window_count(cx), 2);
        let (m, _) = main_of(cx);
        assert!(m.read_with(cx, |l, _| !l.page_window));
        assert!(texts(cx, &m).contains(&"SELECT 2".to_string()));
        assert_eq!(texts(cx, &b), ["SELECT 42;"]);
    }

    /// With the main window closed, the page window is the last one: moving its page back must
    /// open the main window before it goes, since Locus quits when no window is left.
    #[gpui_kit::test]
    fn moving_back_to_a_closed_main_window_never_leaves_no_window(cx: &mut TestAppContext) {
        let (h, a) = demo(cx);
        act(cx, h, &a, |l, window, cx| l.pop_out_active(window, cx));
        let (b, bh) = other_of(cx, &a);
        in_window(cx, h, |window, _| window.remove_window());
        drop(a);
        cx.run_until_parked();
        let none_left = std::rc::Rc::new(std::cell::Cell::new(false));
        let seen = none_left.clone();
        cx.update(|cx| {
            cx.on_window_closed(move |cx, _| seen.set(seen.get() || cx.windows().is_empty()))
                .detach()
        });
        act(cx, bh, &b, |l, window, cx| l.move_back(window, cx));
        drop(b);
        cx.run_until_parked();
        assert!(!none_left.get(), "Locus would have quit");
        assert_eq!(window_count(cx), 1);
        main_of(cx);
    }

    #[gpui_kit::test]
    fn closing_a_page_window_keeps_its_query_in_the_main_window(cx: &mut TestAppContext) {
        let ((_, a), (bh, b)) = with_page(cx);
        let front = a.read_with(cx, |l, cx| l.active_tab(cx).entity_id());
        // Ctrl+W closes the window: it is its only tab.
        act(cx, bh, &b, |l, window, cx| {
            l.perform(Shortcut::CloseTab, false, window, cx);
        });
        drop(b);
        cx.run_until_parked();
        assert_eq!(window_count(cx), 1);
        assert_eq!(texts(cx, &a), ["SELECT 1;", "SELECT 42;"]);
        // Without taking the focus.
        assert_eq!(a.read_with(cx, |l, cx| l.active_tab(cx).entity_id()), front);
    }

    #[gpui_kit::test]
    fn closing_a_page_window_of_a_table_or_an_empty_query_adds_nothing(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (h, a) = demo(cx);
        act(cx, h, &a, |l, window, cx| {
            l.open_table_window("d1".into(), "main".into(), "users".into(), window, cx)
        });
        let (b, bh) = other_of(cx, &a);
        act(cx, bh, &b, |l, window, cx| l.close_window(window, cx));
        drop(b);
        cx.run_until_parked();
        assert_eq!(
            (window_count(cx), texts(cx, &a)),
            (1, vec!["SELECT 1;".into()])
        );
    }

    #[gpui_kit::test]
    fn ui_inspect_move_back_puts_the_tab_in_front_in_the_main_window(cx: &mut TestAppContext) {
        let ((_, a), (bh, b)) = with_page(cx);
        frames(cx, bh);
        in_window(cx, bh, |w, _| {
            dump_to_file(w, "page-window-query");
            let back = bounds(w, "move-back");
            let split = bounds(w, "run-split");
            assert_v_centers_aligned(&[("move-back", back), ("run-split", split)], 0.5);
            assert_eq!(
                f32::from(back.size.width),
                crate::shell::scale::H_CONTROL,
                "{back:?}"
            );
            assert!(has(w, "title-name") && !has(w, "space-chip") && !has(w, "rail"));
            assert!(!has(w, "toggle-sidebar") && !has(w, "panel-toggle"));
            assert!(!has(w, "status-space"), "a page window names no Space");
            assert_clean(w, "page window with a query");
        });
        act(cx, bh, &b, |l, window, cx| l.move_back(window, cx));
        drop(b);
        cx.run_until_parked();
        assert_eq!(window_count(cx), 1);
        assert_eq!(texts(cx, &a), ["SELECT 1;", "SELECT 42;"]);
        assert_eq!(
            a.read_with(cx, |l, cx| l.active_tab(cx).read(cx).data(cx).sql),
            "SELECT 42;"
        );
    }

    #[gpui_kit::test]
    fn a_running_query_or_open_transaction_stays_where_it_is(cx: &mut TestAppContext) {
        let ((_, a), (bh, b)) = with_page(cx);
        let running = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let tab = b.read(cx).active_tab(cx);
                tab.update(cx, |t, cx| {
                    t.status.update(cx, |s, cx| {
                        s.set_phase(locus_core::query::status::Phase::Running, cx);
                    });
                });
            });
        };
        running(cx);
        act(cx, bh, &b, |l, window, cx| l.move_back(window, cx));
        assert_eq!((window_count(cx), texts(cx, &a).len()), (2, 1));
        cx.update(|cx| {
            let tab = b.read(cx).active_tab(cx);
            tab.update(cx, |t, cx| {
                t.status.update(cx, |s, cx| {
                    s.set_phase(locus_core::query::status::Phase::Idle, cx);
                });
                t.tx.mode = locus_core::query::txn::TxMode::Manual;
                t.tx.open = true;
            });
        });
        act(cx, bh, &b, |l, window, cx| l.move_back(window, cx));
        assert_eq!(window_count(cx), 2);
        // Closing asks Commit / Rollback first.
        act(cx, bh, &b, |l, window, cx| l.close_window(window, cx));
        assert_eq!((window_count(cx), texts(cx, &a).len()), (2, 1));
    }

    /// What the main window writes to spaces.json holds the query text of page windows, so
    /// quitting or updating with them open loses nothing.
    #[gpui_kit::test]
    fn page_window_text_is_saved_with_the_main_windows_tabs(cx: &mut TestAppContext) {
        let ((h, a), (bh, b)) = with_page(cx);
        let saved = |cx: &mut TestAppContext| {
            let mut file = a.read_with(cx, |l, cx| l.snapshot(cx));
            cx.update(|cx| add_drafts(&mut file, cx));
            let tabs = file.spaces[0].tabs.iter();
            tabs.map(|t| t.sql.clone()).collect::<Vec<_>>()
        };
        assert_eq!(saved(cx), ["SELECT 1;", "SELECT 42;"]);
        // Edits follow.
        act(cx, bh, &b, |l, window, cx| {
            let tab = l.active_tab(cx);
            let state = tab.read(cx).editor.read(cx).state.clone();
            state.update(cx, |s, cx| s.set_value("SELECT 43;", window, cx));
            l.save_now(cx);
        });
        assert_eq!(saved(cx), ["SELECT 1;", "SELECT 43;"]);
        // A main window opened again leaves the tab to its page window.
        let mut file = a.read_with(cx, |l, cx| l.snapshot(cx));
        cx.update(|cx| {
            add_drafts(&mut file, cx);
            leave_out_drafts(&mut file, cx);
        });
        assert_eq!(file.spaces[0].tabs.len(), 1);
        // Moved back, it is a tab like the others, once.
        act(cx, bh, &b, |l, window, cx| l.move_back(window, cx));
        drop(b);
        cx.run_until_parked();
        act(cx, h, &a, |l, _, cx| l.save_now(cx));
        assert_eq!(saved(cx), ["SELECT 1;", "SELECT 43;"]);
    }

    /// With no main window the page window changes spaces.json itself.
    #[test]
    fn a_page_tab_is_put_into_the_file_it_came_from() {
        let mut data = TabData {
            conn_id: Some("c2".into()),
            sql: "SELECT 1".into(),
            ..blank()
        };
        let mut file = two_spaces();
        let shape = |f: &SpacesFile| {
            let s = f.spaces.iter();
            s.map(|s| (s.id.clone(), s.tabs.len(), s.connections.len()))
                .collect::<Vec<_>>()
        };
        // Its own Space, which gets the connection.
        put_in_file(&mut file, "two", &data, true);
        assert_eq!(shape(&file), [("one".into(), 0, 1), ("two".into(), 1, 1)]);
        // Again: over itself.
        data.sql = "SELECT 2".into();
        put_in_file(&mut file, "two", &data, true);
        assert_eq!(file.spaces[1].tabs.len(), 1);
        assert_eq!(file.spaces[1].tabs[0].sql, "SELECT 2");
        // Emptied: gone.
        put_in_file(&mut file, "two", &data, false);
        assert!(file.spaces[1].tabs.is_empty());
        // Its Space is gone: the one with the connection, else the active one.
        put_in_file(&mut file, "gone", &data, true);
        assert_eq!(file.spaces[1].tabs.len(), 1);
        data.id = "other".into();
        data.conn_id = Some("c9".into());
        put_in_file(&mut file, "gone", &data, true);
        assert_eq!(file.spaces[0].tabs.len(), 1);
    }

    #[test]
    fn only_query_text_is_kept() {
        let text = TabData {
            sql: "SELECT 1".into(),
            ..blank()
        };
        assert!(keeps_text(&text));
        assert!(!keeps_text(&blank()));
        assert!(!keeps_text(&TabData {
            page: Some(TabPage::Diff),
            ..text.clone()
        }));
        assert!(!keeps_text(&TabData {
            table_view: Some(locus_core::query::table_view::TableView::new(
                "main", "users",
            )),
            ..text
        }));
    }

    #[gpui_kit::test]
    fn a_page_window_file_keeps_the_connection_list_and_space_id(cx: &mut TestAppContext) {
        let (_, a) = locus(
            cx,
            1300.,
            vec![
                sqlite("d1", "demo", Env::Dev),
                sqlite("d2", "two", Env::Dev),
            ],
            &["d1", "d2"],
            Some("d1"),
        );
        let file = a.read_with(cx, |l, cx| {
            l.window_file(l.blank_tab(Some("d1".into()), cx), cx)
        });
        assert_eq!(file.spaces.len(), 1);
        assert_eq!(
            file.spaces[0].id,
            a.read_with(cx, |l, _| l.space().id.clone())
        );
        assert_eq!(file.spaces[0].connections, ["d1", "d2"]);
        assert_eq!(file.spaces[0].tabs.len(), 1);
    }

    fn two_spaces() -> SpacesFile {
        serde_json::from_value(serde_json::json!({
            "spaces": [
                { "id": "one", "name": "A", "color": 0, "connections": ["c1"], "tabs": [] },
                { "id": "two", "name": "B", "color": 1, "connections": [], "tabs": [] },
            ],
        }))
        .expect("two Spaces")
    }

    /// The accent is one for the app: it follows the Space of the window used last.
    #[gpui_kit::test]
    fn the_accent_follows_the_front_windows_space(cx: &mut TestAppContext) {
        use crate::shell::theme::{tokens, tokens_for};
        use gpui_kit::component::ActiveTheme as _;
        use locus_core::workspace::space_theme::PRESETS;

        let (h, a) = locus(
            cx,
            1300.,
            vec![sqlite("d1", "demo", Env::Dev)],
            &["d1"],
            Some("d1"),
        );
        let shows = |cx: &mut TestAppContext, c: usize| {
            cx.run_until_parked();
            cx.update(|cx| {
                let want = tokens_for(cx.theme().is_dark(), (PRESETS[c].h, PRESETS[c].s));
                assert_eq!(tokens(cx).acc, want.acc, "tokens, preset {c}");
                assert_eq!(tokens(cx).acc_fg, want.acc_fg);
                assert_eq!(cx.theme().colors.primary, want.acc, "kit, preset {c}");
                assert_eq!(cx.theme().colors.caret, want.acc);
            });
        };
        let paint = |cx: &mut TestAppContext, l: &Entity<Locus>, h: AnyWindowHandle, c: usize| {
            in_window(cx, h, |_, cx| {
                l.update(cx, |l, cx| {
                    l.space_mut().theme.colors = vec![PRESETS[c]];
                    cx.notify();
                })
            });
            crate::shell::ui_tests::frame(cx, h);
        };

        // Changing the Space's colour.
        paint(cx, &a, h, 7);
        shows(cx, 7);
        // Switching Spaces.
        in_window(cx, h, |window, cx| {
            a.update(cx, |l, cx| {
                let n = l.push_space(window, cx);
                l.spaces[n].theme.colors = vec![PRESETS[5]];
                l.switch_space(n, window, cx);
            })
        });
        crate::shell::ui_tests::frame(cx, h);
        shows(cx, 5);
        // A page window starts with its Space's accent, and is the front one.
        in_window(cx, h, |window, cx| {
            a.update(cx, |l, cx| l.pop_out_active(window, cx))
        });
        cx.run_until_parked();
        let (b, bh) = other_of(cx, &a);
        paint(cx, &b, bh, 8);
        shows(cx, 8);
        // The window behind does not take the accent back by repainting.
        paint(cx, &a, h, 4);
        shows(cx, 8);
        // Closing the front one hands it to the window left.
        in_window(cx, bh, |window, _| window.remove_window());
        drop(b);
        cx.run_until_parked();
        crate::shell::ui_tests::frame(cx, h);
        shows(cx, 4);
    }

    // ---- page windows of a table or diagram ------------------------------------------

    use crate::shell::ui_inspect::{assert_clean, assert_v_centers_aligned, bounds, dump_to_file};

    fn has(w: &Window, id: &str) -> bool {
        w.elements()
            .iter()
            .any(|e| e.path().last().is_some_and(|p| p.to_string() == id))
    }

    fn frames(cx: &mut TestAppContext, h: AnyWindowHandle) {
        for _ in 0..3 {
            crate::shell::ui_tests::frame(cx, h);
        }
    }

    /// The table view's header has a pop-out button in line with the other header tools;
    /// pressing it moves the table to a window of its own and leaves the first one intact.
    #[gpui_kit::test]
    fn ui_inspect_table_header_pop_out_button_opens_a_page_window(cx: &mut TestAppContext) {
        // A table view or diagram shown for the first time connects (a driver thread).
        cx.executor().allow_parking();
        let (h, a) = locus(
            cx,
            1300.,
            vec![sqlite("d1", "demo", Env::Dev)],
            &["d1"],
            Some("d1"),
        );
        // Chosen in Settings › Toolbar too: the header still has one such button.
        cx.update(|cx| {
            crate::settings::update(cx, |s| {
                s.toolbar = Some(vec!["Format".into(), "NewWindow".into()])
            })
        });
        in_window(cx, h, |window, cx| {
            a.update(cx, |l, cx| {
                l.add_table_view("d1".into(), "main".into(), "users".into(), window, cx);
            })
        });
        frames(cx, h);
        in_window(cx, h, |w, _| {
            dump_to_file(w, "table-header-pop-out");
            assert!(
                !has(w, "tool-window"),
                "the chosen button stands beside pop-out"
            );
            let pop = bounds(w, "pop-out");
            let refresh = bounds(w, "table-refresh");
            assert_v_centers_aligned(&[("pop-out", pop), ("table-refresh", refresh)], 0.5);
            assert_eq!(
                f32::from(pop.size.width),
                crate::shell::scale::H_CONTROL,
                "{pop:?}"
            );
            assert_clean(w, "table header with pop-out");
        });
        let tabs = a.read_with(cx, |l, _| l.space().tabs.len());
        in_window(cx, h, |window, cx| {
            a.update(cx, |l, cx| l.pop_out_active(window, cx))
        });
        cx.run_until_parked();
        assert_eq!(window_count(cx), 2);
        assert_eq!(a.read_with(cx, |l, _| l.space().tabs.len()), tabs - 1);
        let (b, _) = other_of(cx, &a);
        assert!(b.read_with(cx, |l, cx| l.page_window
            && l.active_tab(cx).read(cx).table_mode.is_some()));
    }

    /// A viewer shows the table and its own header only: no sidebar, rail, right panel,
    /// sidebar toggle or pop-out button. It never writes spaces.json.
    #[gpui_kit::test]
    fn ui_inspect_page_window_has_no_sidebar_or_rail(cx: &mut TestAppContext) {
        // A table view or diagram shown for the first time connects (a driver thread).
        cx.executor().allow_parking();
        let (h, a) = locus(
            cx,
            1300.,
            vec![sqlite("d1", "demo", Env::Dev)],
            &["d1"],
            Some("d1"),
        );
        in_window(cx, h, |window, cx| {
            a.update(cx, |l, cx| {
                l.open_table_window("d1".into(), "main".into(), "users".into(), window, cx)
            })
        });
        cx.run_until_parked();
        assert_eq!(window_count(cx), 2);
        let (b, bh) = other_of(cx, &a);
        // Wait deterministically for the background table query to finish before
        // inspecting the idle state, then verify the running (`stop`) state too.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            frames(cx, bh);
            let done = !b.read_with(cx, |l, cx| l.active_tab(cx).read(cx).busy(cx));
            if done || std::time::Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(
            !b.read_with(cx, |l, cx| l.active_tab(cx).read(cx).busy(cx)),
            "viewer table query did not finish within timeout"
        );
        assert!(b.read_with(cx, |l, _| l.page_window && !l.saves_spaces()));
        in_window(cx, bh, |w, _| {
            dump_to_file(w, "viewer-table");
            assert!(has(w, "table-refresh") && has(w, "move-back"));
            assert!(!has(w, "stop"));
            assert_clean(w, "viewer window");
            for gone in [
                "conns-toggle",
                "title-search",
                "space-chip",
                "rail",
                "pop-out",
                "toggle-sidebar",
            ] {
                assert!(!has(w, gone), "{gone} should not be in a viewer window");
            }
            // The name is in the title bar; the header below has the tools.
            assert!(has(w, "title-name") && !has(w, "crumb-title"));
            assert_eq!(f32::from(bounds(w, "conn-picker").left()), 8. + 1. + 8.);
            let pane = bounds(w, "table-pane");
            assert!(
                f32::from(pane.left()) < 24.,
                "the table starts at the window's left padding: {pane:?}"
            );
            assert!(
                f32::from(pane.size.width) > 1200.,
                "the table takes the whole width: {pane:?}"
            );
        });
        // Explicitly verify the running state (`stop` button with centered `Esc` hint).
        cx.update(|cx| {
            let tab = b.read(cx).active_tab(cx);
            tab.update(cx, |t, cx| {
                t.status.update(cx, |s, cx| {
                    s.set_phase(locus_core::query::status::Phase::Running, cx);
                });
            });
            b.update(cx, |_, cx| cx.notify());
        });
        crate::shell::ui_tests::frame(cx, bh);
        in_window(cx, bh, |w, _| {
            assert!(has(w, "stop"));
            assert_clean(w, "viewer window (running)");
        });
        // The first window keeps its own sidebar.
        frames(cx, h);
        in_window(cx, h, |w, _| {
            assert!(has(w, "conns-toggle") && has(w, "rail"))
        });
    }

    /// The diagram header has the pop-out button too, in line with its other tools; the
    /// viewer it opens has no sidebar or rail. (The sweep is not run on diagrams: the zoom
    /// placeholder "—" is 1.5 px off-centre there in the main window too, as before.)
    #[gpui_kit::test]
    fn ui_inspect_diagram_header_pop_out_button_and_page_window_layout(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (h, a) = locus(
            cx,
            1300.,
            vec![sqlite("d1", "demo", Env::Dev)],
            &["d1"],
            Some("d1"),
        );
        in_window(cx, h, |window, cx| {
            a.update(cx, |l, cx| {
                l.open_relations("d1".into(), "main".into(), "users".into(), window, cx)
            })
        });
        frames(cx, h);
        in_window(cx, h, |w, _| {
            dump_to_file(w, "diagram-header-pop-out");
            let pop = bounds(w, "pop-out");
            let export = bounds(w, "er-export");
            assert_v_centers_aligned(&[("pop-out", pop), ("er-export", export)], 0.5);
            assert_eq!(f32::from(pop.size.width), crate::shell::scale::H_CONTROL);
        });
        in_window(cx, h, |window, cx| {
            a.update(cx, |l, cx| l.pop_out_active(window, cx))
        });
        cx.run_until_parked();
        let (b, bh) = other_of(cx, &a);
        assert!(b.read_with(cx, |l, cx| l.page_window
            && l.active_tab(cx).read(cx).diagram.is_some()));
        frames(cx, bh);
        in_window(cx, bh, |w, _| {
            dump_to_file(w, "viewer-diagram");
            assert!(has(w, "title-name") && !has(w, "er-crumb-title"));
            assert!(has(w, "move-back"));
            let back = bounds(w, "move-back");
            let export = bounds(w, "er-export");
            assert_v_centers_aligned(&[("move-back", back), ("er-export", export)], 0.5);
            assert!(!has(w, "pop-out") && !has(w, "rail") && !has(w, "conns-toggle"));
        });
    }
}
