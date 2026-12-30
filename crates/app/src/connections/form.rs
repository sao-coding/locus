//! Add / edit a saved connection in two steps inside one dialog of a constant size:
//! choose the source (search, categories, a pasted URL, a connection of another
//! Space), then fill in the form, where the less used options are folded into rows
//! that show their value. Editing opens the form directly. The form is an entity
//! shown inside a component `Dialog` and reports what happened through
//! `ConnFormEvent`.

mod pick;
mod render;
pub(crate) use render::pressable;
#[cfg(test)]
mod tests;
mod views;

use crate::shell::scale::*;
use gpui_kit::component::color_picker::{ColorPickerEvent, ColorPickerState};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Icon, IconName, Sizable as _, StyledExt as _};
use gpui_kit::*;
use locus_core::connection::engine::{self, DatabaseField};
use locus_core::connection::store::{
    DbKind, Env, McpAccess, SavedConnection, Tls, new_id, parse_url, url_tls,
};
use rust_i18n::t;
pub(super) use views::{choices, note, row};

pub enum ConnFormEvent {
    /// Saved connection plus a new password (`None` = keep the stored one).
    Saved(SavedConnection, Option<String>),
    Cancelled,
    /// Add a connection that already exists (another Space) to this Space.
    UseExisting(String),
    /// Test these settings (password `None` = use the stored one).
    Test(SavedConnection, Option<String>),
}

enum TestState {
    Running,
    Ok(String),
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Choose,
    Fields,
}

/// The options folded into a row of the form; at most one is open.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fold {
    Ssh,
    Tls,
    Mcp,
    Look,
}

/// The field a validation message belongs under.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Bad {
    Name,
    File,
    RedisIndex,
    Host,
    Port,
    User,
    Ssh,
}

gpui_kit::actions!(conn_form, [SaveConnection]);

/// Keys of the dialog. Call once, with the shell's keys.
pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-enter"
            } else {
                "ctrl-enter"
            },
            SaveConnection,
            Some("ConnForm"),
        ),
        // Enter on a focused button or row presses it; the dialog would take it otherwise.
        KeyBinding::new("enter", gpui_kit::NoAction {}, Some("ConnKey")),
    ]);
}

/// Accent palette for connections (#rrggbb).
pub const CONN_COLORS: &[&str] = &[
    "#3b82f6", "#06b6d4", "#14b8a6", "#10b981", "#84cc16", "#f59e0b", "#f97316", "#ef4444",
    "#ec4899", "#a855f7", "#8b5cf6", "#64748b",
];

/// Icons a connection can use instead of its initials (component icon set).
pub const CONN_ICONS: &[(&str, IconName)] = &[
    ("drive", IconName::HardDrive),
    ("folder", IconName::Folder),
    ("globe", IconName::Globe),
    ("network", IconName::Network),
    ("building", IconName::Building2),
    ("cpu", IconName::Cpu),
    ("inbox", IconName::Inbox),
    ("dashboard", IconName::LayoutDashboard),
    ("terminal", IconName::SquareTerminal),
    ("book", IconName::BookOpen),
    ("bot", IconName::Bot),
    ("user", IconName::User),
    ("star", IconName::Star),
    ("heart", IconName::Heart),
    ("bell", IconName::Bell),
    ("calendar", IconName::Calendar),
    ("map", IconName::Map),
    ("palette", IconName::Palette),
    ("moon", IconName::Moon),
    ("sun", IconName::Sun),
    ("search", IconName::Search),
    ("settings", IconName::Settings),
    ("file", IconName::FileText),
    ("memory", IconName::MemoryStick),
];

/// Database engine logos a connection can use too (`assets/db/`): the key `connections.json`
/// stores is the logo's name, next to the [`CONN_ICONS`] keys.
pub const CONN_DB_ICONS: &[&str] = &["mysql", "mariadb", "postgresql", "sqlite", "redis"];

pub fn conn_icon(name: &Option<String>) -> Option<Icon> {
    let n = name.as_deref()?;
    if let Some(db) = CONN_DB_ICONS.iter().find(|k| **k == n) {
        return Some(crate::shell::icons::db_logo_icon(db));
    }
    CONN_ICONS
        .iter()
        .find(|(k, _)| *k == n)
        .map(|(_, i)| Icon::new(i.clone()))
}

/// `#rrggbb` -> colour.
pub fn parse_hex(s: &str) -> Option<Hsla> {
    let h = s.trim().strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(Hsla::from(rgb(v)))
}

pub fn to_hex(c: Hsla) -> String {
    let r = Rgba::from(c);
    let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(r.r), b(r.g), b(r.b))
}

pub struct ConnForm {
    editing: Option<SavedConnection>,
    has_password: bool,
    step: Step,
    /// Back in step 1 from the form, to switch the kind.
    changing: bool,
    search: Entity<InputState>,
    /// Highlighted result, and whether the arrow keys put it there.
    highlight: usize,
    by_keys: bool,
    category: pick::Category,
    results_scroll: ScrollHandle,
    /// Kinds used last, newest first.
    pub recent: Vec<DbKind>,
    /// Connections of other Spaces that this one can reuse (new-connection dialog only).
    pub existing: Vec<SavedConnection>,
    name: Entity<InputState>,
    host: Entity<InputState>,
    port: Entity<InputState>,
    user: Entity<InputState>,
    password: Entity<InputState>,
    /// Database or service name. A file path and a Redis DB index have their own
    /// fields, so that switching the kind never puts one in place of another.
    database: Entity<InputState>,
    path: Entity<InputState>,
    redis_index: Entity<InputState>,
    program: Entity<InputState>,
    icon_search: Entity<InputState>,
    picker: Entity<ColorPickerState>,
    tls: Tls,
    /// The user chose `tls`: switching the kind leaves it alone.
    tls_picked: bool,
    allow_legacy_certs: bool,
    /// The choice as picked; [`ConnForm::windows_auth`] says whether it applies.
    windows_auth: bool,
    kind: DbKind,
    env: Env,
    /// MCP access; `None` = the default of `env`.
    mcp: Option<McpAccess>,
    read_only: bool,
    color: Option<String>,
    icon: Option<String>,
    fold: Option<Fold>,
    /// How high each folded row's panel was, for it to close from there.
    fold_heights: [std::rc::Rc<std::cell::Cell<Pixels>>; 4],
    body_scroll: ScrollHandle,
    /// Messages under the fields that stopped the last Test or Save.
    errors: Vec<(Bad, String)>,
    /// A failure that belongs to no field (saving, creating a file).
    error: Option<String>,
    /// What the form did on its own: filled from a URL, switched the kind.
    note: Option<String>,
    rt: tokio::runtime::Handle,
    test: Option<TestState>,
    _test_task: Option<Task<()>>,
    test_focus: FocusHandle,
    from_url: bool,
    pub(super) ssh: super::ssh::SshForm,
    /// Set when the test stopped at an unknown SSH host key: (host, port) to trust.
    trust: Option<(String, u16)>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<ConnFormEvent> for ConnForm {}

impl ConnForm {
    pub fn new(
        editing: Option<SavedConnection>,
        has_password: bool,
        rt: tokio::runtime::Handle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let e = editing.as_ref();
        let kind = e.map(|c| c.kind).unwrap_or_default();
        let field = engine::spec(kind).database_field;
        let saved_database = e.and_then(|c| c.database.clone()).unwrap_or_default();
        let of = |wanted: bool| {
            if wanted {
                saved_database.clone()
            } else {
                String::new()
            }
        };
        let (file, redis) = (
            field == DatabaseField::FilePath,
            field == DatabaseField::RedisIndex,
        );
        let mut input = |v: String, hint: String| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(v)
                    .placeholder(hint)
            })
        };
        let none = String::new;
        let name = input(
            e.map(|c| c.name.clone()).unwrap_or_default(),
            t!("conn.name_hint").into_owned(),
        );
        let host = input(
            e.map(|c| c.host.clone())
                .unwrap_or_else(|| "127.0.0.1".into()),
            none(),
        );
        let port = input(
            e.map(|c| c.port.to_string())
                .unwrap_or_else(|| kind.default_port().to_string()),
            none(),
        );
        let user = input(e.map(|c| c.user.clone()).unwrap_or_default(), none());
        let database = input(of(!file && !redis), none());
        let path = input(of(file), t!("sqlite.file_placeholder").into_owned());
        let redis_index = input(of(redis), "0–15".into());
        let program = input(
            e.and_then(|c| c.program.clone()).unwrap_or_default(),
            t!("conn.optional").into_owned(),
        );
        let search = input(none(), t!("conn.search_placeholder").into_owned());
        let icon_search = input(none(), t!("conn.icon_search").into_owned());
        let password = cx.new(|cx| InputState::new(window, cx).masked(true));
        let color = e.and_then(|c| c.color.clone());
        let picker = cx.new(|cx| {
            let s = ColorPickerState::new(window, cx);
            match color.as_deref().and_then(parse_hex) {
                Some(c) => s.default_value(c),
                None => s,
            }
        });
        let ssh = super::ssh::SshForm::new(editing.as_ref(), window, cx);
        let mut subs = Vec::new();
        subs.push(
            cx.subscribe(&search, |this: &mut Self, _, ev: &InputEvent, cx| {
                if let InputEvent::Change = ev {
                    this.highlight = 0;
                    this.by_keys = false;
                    this.results_scroll.scroll_to_item(0);
                    cx.notify();
                }
            }),
        );
        subs.push(
            cx.subscribe(&picker, |this: &mut Self, _, ev: &ColorPickerEvent, cx| {
                let ColorPickerEvent::Change(c) = ev;
                if let Some(c) = c {
                    this.color = Some(to_hex(*c));
                    cx.notify();
                }
            }),
        );
        subs.push(
            cx.subscribe(&icon_search, |_: &mut Self, _, _: &InputEvent, cx| {
                cx.notify()
            }),
        );
        // Typing answers a validation message and makes a test result stale.
        let typed = [
            (&name, Some(Bad::Name)),
            (&host, Some(Bad::Host)),
            (&port, Some(Bad::Port)),
            (&user, Some(Bad::User)),
            (&path, Some(Bad::File)),
            (&redis_index, Some(Bad::RedisIndex)),
            (&password, None),
            (&database, None),
            (&program, None),
        ]
        .into_iter()
        .chain(ssh.inputs().map(|i| (i, Some(Bad::Ssh))));
        for (inp, bad) in typed {
            subs.push(
                cx.subscribe(inp, move |this: &mut Self, _, ev: &InputEvent, cx| {
                    if let InputEvent::Change = ev {
                        this.errors.retain(|(b, _)| Some(*b) != bad);
                        this.changed(cx);
                    }
                }),
            );
        }
        Self {
            step: if editing.is_some() {
                Step::Fields
            } else {
                Step::Choose
            },
            changing: false,
            search,
            highlight: 0,
            by_keys: false,
            category: pick::Category::All,
            results_scroll: ScrollHandle::new(),
            recent: Vec::new(),
            existing: Vec::new(),
            tls: e.map(|c| c.tls).unwrap_or_default(),
            tls_picked: false,
            allow_legacy_certs: e.is_some_and(|c| c.allow_legacy_certs),
            windows_auth: e.is_some_and(|c| c.windows_auth),
            icon: e.and_then(|c| c.icon.clone()),
            env: e.map(|c| c.env).unwrap_or_default(),
            mcp: e.and_then(|c| c.mcp),
            read_only: e.is_some_and(|c| c.read_only),
            editing: editing.clone(),
            has_password,
            name,
            host,
            port,
            user,
            password,
            database,
            path,
            redis_index,
            program,
            icon_search,
            picker,
            kind,
            color,
            fold: None,
            fold_heights: Default::default(),
            body_scroll: ScrollHandle::new(),
            errors: Vec::new(),
            error: None,
            note: None,
            rt,
            test: None,
            _test_task: None,
            test_focus: cx.focus_handle().tab_stop(true),
            from_url: false,
            ssh,
            trust: None,
            _subs: subs,
        }
    }

    pub fn is_edit(&self) -> bool {
        self.editing.is_some()
    }

    /// Signs in with the Windows account: no user and no password.
    fn windows_auth(&self) -> bool {
        self.windows_auth && engine::spec(self.kind).offers_windows_auth()
    }

    pub fn first_focus(&self, cx: &App) -> FocusHandle {
        match self.step {
            Step::Choose => self.search.read(cx).focus_handle(cx),
            // Filled from a URL: testing is the next thing to do.
            Step::Fields if self.from_url => self.test_focus.clone(),
            Step::Fields => self.name.read(cx).focus_handle(cx),
        }
    }

    /// Settings changed: a test result no longer speaks for them.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.test = None;
        self._test_task = None;
        self.trust = None;
        self.error = None;
        cx.notify();
    }

    /// Takes kind, host, port, user, password and database from a connection URL
    /// and shows the form. `false` when the text is not a URL the app understands.
    pub fn apply_url(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((c, pw)) = parse_url(text) else {
            return false;
        };
        // The URL holds the password: the search field must not keep it, not even for undo.
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        self.set_kind(c.kind, window, cx);
        let spec = engine::spec(c.kind);
        let set =
            |s: &Entity<InputState>, v: String, window: &mut Window, cx: &mut Context<Self>| {
                s.update(cx, |s, cx| s.set_value(v, window, cx))
            };
        let database = c.database.clone().unwrap_or_default();
        let mut name = c.name.clone();
        if spec.uses_file_path {
            // Only the file path: host, user and password stay untouched.
            set(&self.path, database, window, cx);
        } else {
            self.windows_auth = c.windows_auth;
            set(&self.host, c.host.clone(), window, cx);
            set(&self.port, c.port.to_string(), window, cx);
            set(&self.user, c.user.clone(), window, cx);
            let db = if spec.database_field == DatabaseField::RedisIndex {
                &self.redis_index
            } else {
                &self.database
            };
            set(db, database, window, cx);
            if !pw.is_empty() {
                set(&self.password, pw, window, cx);
            }
            // Only what the URL says (`sslmode=…`, `rediss://`): else the form's choice stays.
            if let Some(tls) = url_tls(text) {
                self.tls = tls;
            }
            name = match &c.database {
                Some(db) => format!("{} · {}", c.host, db),
                None => c.host.clone(),
            };
        }
        if self.name.read(cx).value().trim().is_empty() {
            set(&self.name, name, window, cx);
        }
        self.from_url = true;
        self.show_fields(Some(t!("conn.url_filled").into_owned()), window, cx);
        true
    }

    /// A kind picked in step 1.
    pub fn choose(&mut self, kind: DbKind, window: &mut Window, cx: &mut Context<Self>) {
        let (old, old_port) = (self.kind, self.port.read(cx).value().to_string());
        self.set_kind(kind, window, cx);
        let spec = engine::spec(kind);
        let note = (self.changing && old != kind).then(|| {
            let both_servers = spec.uses_host_port && engine::spec(old).uses_host_port;
            let key = if both_servers {
                "conn.switched_server"
            } else {
                "conn.switched"
            };
            let mut note = t!(key, engine = spec.label).into_owned();
            let port = self.port.read(cx).value().to_string();
            if both_servers && port != old_port {
                note.push(' ');
                note.push_str(&t!("conn.switched_port", port = port));
            }
            note
        });
        self.from_url = false;
        self.show_fields(note, window, cx);
    }

    fn show_fields(&mut self, note: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.step = Step::Fields;
        self.changing = false;
        self.note = note;
        self.errors.clear();
        self.changed(cx);
        self.body_scroll.scroll_to_item(0);
        self.first_focus(cx).focus(window, cx);
    }

    /// Back to step 1; the fields keep what was typed.
    fn change_kind(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.step = Step::Choose;
        self.changing = true;
        self.from_url = false;
        self.category = pick::Category::All;
        self.highlight = 0;
        self.by_keys = false;
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        self.first_focus(cx).focus(window, cx);
        cx.notify();
    }

    fn back_to_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.step = Step::Fields;
        self.changing = false;
        self.first_focus(cx).focus(window, cx);
        cx.notify();
    }

    fn set_kind(&mut self, new: DbKind, window: &mut Window, cx: &mut Context<Self>) {
        if new == self.kind {
            return;
        }
        // Keep a port the user typed; replace the previous engine's default.
        let cur = self.port.read(cx).value().to_string();
        if cur.is_empty() || cur == self.kind.default_port().to_string() {
            self.port.update(cx, |s, cx| {
                s.set_value(new.default_port().to_string(), window, cx)
            });
        }
        let spec = engine::spec(new);
        if !self.tls_picked {
            self.tls = if spec.enables_tls_on_selection {
                Tls::Required
            } else {
                Tls::Disabled
            };
        }
        let gone = match self.fold {
            Some(Fold::Ssh) => !spec.supports_ssh,
            Some(Fold::Tls) => !spec.supports_tls,
            Some(Fold::Mcp) => !spec.supports_mcp,
            _ => false,
        };
        if gone {
            self.fold = None;
        }
        self.kind = new;
        self.changed(cx);
    }

    /// Enter: go on from the highlighted result, or save.
    pub(crate) fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.step {
            Step::Choose => {
                if self.by_keys || !self.query(cx).is_empty() {
                    self.activate(self.highlight, window, cx);
                }
            }
            Step::Fields => self.save(cx),
        }
    }

    /// Escape: clear the search, then leave the step. `true` closes the dialog.
    pub(crate) fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.step == Step::Fields {
            return true;
        }
        if self.by_keys || !self.query(cx).is_empty() {
            self.clear_search(window, cx);
            false
        } else if self.changing {
            self.back_to_form(window, cx);
            false
        } else {
            true
        }
    }

    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.highlight = 0;
        self.by_keys = false;
        self.search.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    /// Opens or shuts one folded row.
    fn toggle_fold(&mut self, fold: Fold, cx: &mut Context<Self>) {
        self.fold = (self.fold != Some(fold)).then_some(fold);
        if self.fold.is_some() {
            // The panel is the last thing in the body: bring it into view.
            self.body_scroll.scroll_to_bottom();
        }
        cx.notify();
    }

    /// The open panel grew: keep its end in view.
    pub(super) fn reveal_panel(&mut self) {
        self.body_scroll.scroll_to_bottom();
    }

    /// Native file picker for an existing database file.
    fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = crate::shell::file_dialog::open(
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(t!("sqlite.browse_prompt").to_string().into()),
            },
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let Some(paths) = rx.await else {
                return;
            };
            let Some(p) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| this.set_file(&p, window, cx));
        })
        .detach();
    }

    /// Native save dialog, then an empty database file is created there.
    fn new_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dir = locus_paths::documents_dir();
        let rx = crate::shell::file_dialog::save(&dir, "database.db", cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(p) = rx.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                match locus_core::connection::driver::create_sqlite_file(&p) {
                    Ok(()) => this.set_file(&p, window, cx),
                    Err(e) => {
                        this.set_error(t!("sqlite.err_create", msg = e.message).into_owned(), cx)
                    }
                }
            });
        })
        .detach();
    }

    fn set_file(&mut self, p: &std::path::Path, window: &mut Window, cx: &mut Context<Self>) {
        let path = p.to_string_lossy().into_owned();
        self.path.update(cx, |s, cx| s.set_value(path, window, cx));
        if self.name.read(cx).value().trim().is_empty() {
            let n = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.name.update(cx, |s, cx| s.set_value(n, window, cx));
            self.errors.retain(|(b, _)| *b != Bad::Name);
        }
        self.errors.retain(|(b, _)| *b != Bad::File);
        self.changed(cx);
    }

    pub(crate) fn save(&mut self, cx: &mut Context<Self>) {
        if let Some((c, pw)) = self.collect(cx) {
            cx.emit(ConnFormEvent::Saved(c, pw));
        }
    }

    fn test(&mut self, cx: &mut Context<Self>) {
        if let Some((c, pw)) = self.collect(cx) {
            cx.emit(ConnFormEvent::Test(c, pw));
        }
    }

    /// Connects with `c`, runs `SELECT VERSION()`, and shows the result.
    pub fn run_test(
        &mut self,
        c: SavedConnection,
        password: Result<String, String>,
        cx: &mut Context<Self>,
    ) {
        let password = match password {
            Ok(p) => p,
            Err(e) => {
                self.test = Some(TestState::Failed(e));
                cx.notify();
                return;
            }
        };
        self.test = Some(TestState::Running);
        self.trust = None;
        let ssh_target = c.ssh.as_ref().map(|s| (s.host.clone(), s.port));
        let rt = self.rt.clone();
        if engine::spec(c.kind).database_field == DatabaseField::RedisIndex {
            let (rt2, cfg) = (rt, locus_core::redis::redis::config(&c, password));
            self._test_task = Some(cx.spawn(async move |this, cx| {
                let t0 = std::time::Instant::now();
                let res = crate::redis::test_connection(rt2, cfg).await;
                let ms = t0.elapsed();
                let _ = this.update(cx, |f, cx| {
                    f.test = Some(match res {
                        Ok(v) => TestState::Ok(
                            t!(
                                "conn.test_ok",
                                version = format!("Redis {v}"),
                                time = locus_core::util::fmt::duration(ms)
                            )
                            .into_owned(),
                        ),
                        Err(e) => TestState::Failed(e),
                    });
                    cx.notify();
                });
            }));
            cx.notify();
            return;
        }
        let t0 = std::time::Instant::now();
        let fut = locus_core::connection::driver::DriverHandle::connect(
            &rt,
            &c,
            password,
            Default::default(),
        );
        self._test_task = Some(cx.spawn(async move |this, cx| {
            let res = match fut.await {
                Err(e) => Err(e),
                Ok(d) => {
                    use locus_core::connection::db::Driver as _;
                    let version_sql = engine::spec(c.kind).version_query;
                    let mut h = d.query(version_sql.into(), Default::default());
                    let mut version = String::new();
                    let mut err = None;
                    while let Some(ev) = h.next().await {
                        match ev {
                            locus_core::connection::db::QueryEvent::Batch(b) if b.rows() > 0 => {
                                if let locus_core::connection::db::Cell::Text(v) = b.cell(0, 0) {
                                    // @@VERSION is several lines; the first one names the release.
                                    version =
                                        v.lines().next().unwrap_or_default().trim().to_string();
                                }
                            }
                            locus_core::connection::db::QueryEvent::Finished(
                                locus_core::connection::db::Outcome::Failed(e),
                            ) => err = Some(e),
                            _ => {}
                        }
                    }
                    // Keep the driver alive until the query is done, then close it.
                    drop(d);
                    match err {
                        Some(e) => Err(e),
                        None => Ok(version),
                    }
                }
            };
            let ms = t0.elapsed();
            let _ = this.update(cx, |f, cx| {
                f.test = Some(match res {
                    Ok(v) => TestState::Ok(
                        t!(
                            "conn.test_ok",
                            version = v,
                            time = locus_core::util::fmt::duration(ms)
                        )
                        .into_owned(),
                    ),
                    Err(e) => {
                        if e.code == Some(locus_core::connection::tunnel::CODE_HOST_UNKNOWN) {
                            f.trust = ssh_target.clone();
                        }
                        let detail = match e.code {
                            Some(code) if code > -9000 => format!("[{code}] {}", e.message),
                            _ => e.message.clone(),
                        };
                        TestState::Failed(format!(
                            "{}: {detail}",
                            locus_core::query::status::error_title(e.kind)
                        ))
                    }
                });
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn collect(&mut self, cx: &mut Context<Self>) -> Option<(SavedConnection, Option<String>)> {
        let v = |s: &Entity<InputState>, cx: &App| s.read(cx).value().trim().to_string();
        let spec = engine::spec(self.kind);
        let file_path = spec.uses_file_path;
        let redis = spec.database_field == DatabaseField::RedisIndex;
        let name = v(&self.name, cx);
        let host = v(&self.host, cx);
        let user = v(&self.user, cx);
        let db = match spec.database_field {
            DatabaseField::FilePath => v(&self.path, cx),
            DatabaseField::RedisIndex => v(&self.redis_index, cx),
            _ => v(&self.database, cx),
        };
        let program = v(&self.program, cx);
        let port: Option<u16> = v(&self.port, cx).parse().ok().filter(|p| *p > 0);
        let windows_auth = self.windows_auth();

        let mut errors = Vec::new();
        let mut bad = |b: Bad, msg: std::borrow::Cow<'_, str>| errors.push((b, msg.into_owned()));
        if name.is_empty() {
            bad(Bad::Name, t!("conn.err_name"));
        }
        if file_path && db.is_empty() {
            bad(Bad::File, t!("sqlite.err_file"));
        }
        if redis && !db.is_empty() && db.parse::<u8>().map_or(true, |d| d > 15) {
            bad(Bad::RedisIndex, t!("redis.err_db"));
        }
        if spec.uses_host_port && host.is_empty() {
            bad(Bad::Host, t!("conn.err_host"));
        }
        if spec.uses_host_port && port.is_none() {
            bad(Bad::Port, t!("conn.err_port"));
        }
        if spec.requires_user && !windows_auth && user.is_empty() {
            bad(Bad::User, t!("conn.err_user"));
        }
        let ssh = match spec.supports_ssh.then(|| self.ssh.collect(cx)) {
            Some(Ok(s)) => s,
            Some(Err(e)) => {
                errors.push((Bad::Ssh, e));
                self.fold = Some(Fold::Ssh);
                None
            }
            None => None,
        };
        self.errors = errors;
        self.error = None;
        if let Some(&(first, _)) = self.errors.first() {
            // The first field to correct, so that typing goes there.
            let input = match first {
                Bad::Name => Some(&self.name),
                Bad::File => Some(&self.path),
                Bad::RedisIndex => Some(&self.redis_index),
                Bad::Host => Some(&self.host),
                Bad::Port => Some(&self.port),
                Bad::User => Some(&self.user),
                Bad::Ssh => None,
            };
            match input {
                Some(i) => {
                    self.body_scroll.scroll_to_item(0);
                    let handle = i.read(cx).focus_handle(cx);
                    cx.defer(move |cx| {
                        if let Some(w) = cx.active_window() {
                            let _ = w.update(cx, |_, window, cx| handle.focus(window, cx));
                        }
                    });
                }
                None => self.body_scroll.scroll_to_bottom(),
            }
            cx.notify();
            return None;
        }
        let pw = self.password.read(cx).value().to_string();
        // A SQLite file and the Windows account have no password: nothing is typed,
        // nothing is stored.
        let password = if !spec.has_password || windows_auth || (pw.is_empty() && self.has_password)
        {
            None
        } else {
            Some(pw)
        };
        // A saved Redis connection without a DB index stays without one.
        let no_index = self
            .editing
            .as_ref()
            .is_some_and(|c| c.kind == DbKind::Redis && c.database.is_none());
        let c = SavedConnection {
            id: self
                .editing
                .as_ref()
                .map(|c| c.id.clone())
                .unwrap_or_else(new_id),
            name,
            host: if spec.uses_file_path {
                String::new()
            } else {
                host
            },
            port: if spec.uses_file_path {
                0
            } else {
                port.unwrap_or_default()
            },
            user: if spec.has_user && !windows_auth {
                user
            } else {
                String::new()
            },
            database: if redis && db.is_empty() {
                (!no_index).then(|| "0".into())
            } else {
                (!db.is_empty()).then_some(db)
            },
            tls: self.tls,
            allow_legacy_certs: spec.supports_legacy_certificates && self.allow_legacy_certs,
            program: (spec.supports_program_name && !program.is_empty()).then_some(program),
            windows_auth,
            kind: self.kind,
            color: self.color.clone(),
            icon: self.icon.clone(),
            env: self.env,
            read_only: spec.uses_file_path && self.read_only,
            ssh,
            mcp: self.mcp,
        };
        cx.notify();
        Some((c, password))
    }

    pub fn set_error(&mut self, msg: String, cx: &mut Context<Self>) {
        self.error = Some(msg);
        cx.notify();
    }

    /// Opens the MCP row (Settings › MCP › Edit).
    pub fn show_mcp(&mut self, cx: &mut Context<Self>) {
        if engine::spec(self.kind).supports_mcp {
            self.fold = Some(Fold::Mcp);
            self.body_scroll.scroll_to_bottom();
            cx.notify();
        }
    }
}

/// Badge for a connection: its icon or initials on its accent colour.
pub fn badge(name: &str, color: Hsla, icon: Option<Icon>, size: f32) -> Div {
    let initial: String = name
        .chars()
        .find(|c| !c.is_whitespace())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default();
    div()
        .flex_none()
        .size(px(size))
        .rounded(px(R_CONTROL))
        .flex()
        .items_center()
        .justify_center()
        .text_size(text_rem(TX_XS))
        .font_semibold()
        .text_color(gpui_kit::white())
        .bg(color)
        .child(match icon {
            Some(i) => i.small().text_color(gpui_kit::white()).into_any_element(),
            None => initial.into_any_element(),
        })
}
