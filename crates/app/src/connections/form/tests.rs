//! What the form saves, and the two steps of the dialog.
use crate::shell::ui_tests::{frame, in_window, locus, sqlite};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use locus_core::connection::store::Env;

/// A chosen icon survives editing and saving, and clearing it brings the logo back.
#[gpui_kit::test]
fn saving_keeps_the_chosen_icon_until_it_is_cleared(cx: &mut TestAppContext) {
    let (h, l) = locus(
        cx,
        1300.,
        vec![sqlite("d1", "demo", Env::Dev)],
        &["d1"],
        Some("d1"),
    );
    let save = |cx: &mut TestAppContext, pick: Option<Option<&str>>| {
        in_window(cx, h, |window, cx| {
            l.update(cx, |l, cx| {
                let c = l.conns[0].clone();
                l.open_form(Some(c), window, cx);
                let form = l.form.clone().expect("form open");
                form.update(cx, |f, cx| {
                    if let Some(icon) = pick {
                        f.icon = icon.map(str::to_string);
                    }
                    f.save(cx);
                });
            });
        });
        frame(cx, h);
        let icon = cx.update(|cx| l.read(cx).conns[0].icon.clone());
        let drawn = in_window(cx, h, |w, _| !w.find_all("own-icon").is_empty());
        assert_eq!(drawn, icon.is_some(), "the badges follow the saved choice");
        icon
    };
    assert_eq!(save(cx, Some(Some("star"))).as_deref(), Some("star"));
    // Editing something else keeps it.
    assert_eq!(save(cx, None).as_deref(), Some("star"));
    assert_eq!(save(cx, Some(None)), None);
}

// The two steps, driven as a user does: typing, keys, clicks and the clipboard.

use super::{Bad, ConnForm, Fold, Step};
use crate::shell::Locus;
use gpui_kit::component::input::InputState;
use gpui_kit::{AnyWindowHandle, App, ClipboardItem, Entity, Focusable as _, Window, px, size};
use locus_core::connection::sshcfg::{SshAuth, SshConfig};
use locus_core::connection::store::{DbKind, McpAccess, SavedConnection, Tls};

struct Dialog<'a> {
    cx: &'a mut TestAppContext,
    h: AnyWindowHandle,
    l: Entity<Locus>,
}

impl Dialog<'_> {
    /// A window with the saved `conns`, none of them in the Space, and the dialog
    /// open: on a new connection, or on `edit`.
    fn open(cx: &mut TestAppContext, conns: Vec<SavedConnection>, edit: bool) -> Dialog<'_> {
        let (h, l) = locus(cx, 1300., conns, &[], None);
        let mut d = Dialog { cx, h, l };
        d.with(|l, window, cx| {
            l.update(cx, |l, cx| {
                let editing = edit.then(|| l.conns[0].clone());
                l.open_form(editing, window, cx);
            });
        });
        d.settle();
        d
    }

    fn with<R>(&mut self, f: impl FnOnce(&Entity<Locus>, &mut Window, &mut App) -> R) -> R {
        let l = self.l.clone();
        in_window(self.cx, self.h, |w, cx| f(&l, w, cx))
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            frame(self.cx, self.h);
        }
    }

    fn form<R>(&mut self, f: impl FnOnce(&ConnForm, &Window, &App) -> R) -> R {
        self.with(|l, w, cx| {
            let form = l.read(cx).form.clone().expect("a form");
            f(form.read(cx), w, cx)
        })
    }

    fn click(&mut self, id: impl Into<gpui_kit::ElementId>) {
        let id = id.into();
        self.with(|_, w, cx| w.click(id, cx));
        self.settle();
    }

    fn press(&mut self, key: &str) {
        self.with(|_, w, cx| w.press(key, cx));
        self.settle();
    }

    fn input(&mut self, text: &str) {
        self.with(|_, w, cx| w.input(text, cx));
        self.settle();
    }

    fn paste(&mut self, text: &str) {
        self.cx
            .update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text.into())));
        self.press("ctrl-v");
    }

    fn text(&mut self, of: fn(&ConnForm) -> &Entity<InputState>) -> String {
        self.form(|f, _, cx| of(f).read(cx).value().to_string())
    }

    fn focused(&mut self, of: fn(&ConnForm) -> &Entity<InputState>) -> bool {
        self.form(|f, w, cx| of(f).read(cx).focus_handle(cx).is_focused(w))
    }

    fn kind(&mut self) -> DbKind {
        self.form(|f, _, _| f.kind)
    }

    fn on_form(&mut self) -> bool {
        self.form(|f, _, _| f.step == Step::Fields)
    }

    fn open_dialog(&mut self) -> bool {
        self.with(|_, w, cx| {
            use gpui_kit::component::WindowExt as _;
            w.has_active_dialog(cx)
        })
    }

    fn shown(&mut self, id: &'static str) -> bool {
        self.with(|_, w, _| w.try_find(id).is_some())
    }
}

fn server(id: &str, kind: DbKind) -> SavedConnection {
    SavedConnection {
        kind,
        host: "db.internal".into(),
        port: kind.default_port(),
        user: "app".into(),
        database: Some("shop".into()),
        tls: Tls::Unverified,
        ..sqlite(id, id, Env::Staging)
    }
}

#[gpui_kit::test]
fn typing_a_name_and_enter_opens_the_form(cx: &mut TestAppContext) {
    let mut d = Dialog::open(cx, Vec::new(), false);
    assert!(d.focused(|f| &f.search), "the search field has the focus");
    d.press("enter");
    assert!(!d.on_form(), "nothing is highlighted yet");
    d.input("post");
    d.press("enter");
    assert!(d.on_form());
    assert_eq!(d.kind(), DbKind::Postgres);
    assert_eq!(d.text(|f| &f.port), "5432");
    assert!(d.focused(|f| &f.name));
}

#[gpui_kit::test]
fn arrows_move_the_highlight_over_recent_kinds_first(cx: &mut TestAppContext) {
    let mut d = Dialog::open(cx, vec![sqlite("a", "a", Env::Dev)], false);
    // SQLite was used, so it leads; then the engine table: MySQL, PostgreSQL, Oracle,
    // SQL Server, Redis.
    d.press("down");
    d.press("right");
    d.press("down");
    d.press("enter");
    assert_eq!(d.kind(), DbKind::SqlServer);
}

#[gpui_kit::test]
fn escape_clears_the_search_and_then_closes(cx: &mut TestAppContext) {
    let mut d = Dialog::open(cx, Vec::new(), false);
    d.input("nothing like this");
    assert!(d.shown("conn-nothing"));
    d.press("escape");
    assert!(d.open_dialog());
    assert_eq!(d.text(|f| &f.search), "");
    d.press("escape");
    assert!(!d.open_dialog());
}

#[gpui_kit::test]
fn a_connection_of_another_space_is_added_by_choosing_it(cx: &mut TestAppContext) {
    let mut d = Dialog::open(cx, vec![sqlite("a", "warehouse", Env::Dev)], false);
    d.input("ware");
    d.press("enter");
    assert!(!d.open_dialog());
    let members = d.with(|l, _, cx| l.read(cx).spaces[0].connections.clone());
    assert_eq!(members, ["a"]);
}

#[gpui_kit::test]
fn a_pasted_url_fills_the_form_and_hides_its_password(cx: &mut TestAppContext) {
    use gpui_kit::base::test_support::texts;
    let mut d = Dialog::open(cx, Vec::new(), false);
    d.paste("postgresql://app:s3cret@db.example.com:6000/shop");
    assert!(d.on_form());
    assert_eq!(d.kind(), DbKind::Postgres);
    assert_eq!(d.text(|f| &f.host), "db.example.com");
    assert_eq!(d.text(|f| &f.port), "6000");
    assert_eq!(d.text(|f| &f.user), "app");
    assert_eq!(d.text(|f| &f.database), "shop");
    assert_eq!(d.text(|f| &f.password), "s3cret");
    assert_eq!(d.text(|f| &f.name), "db.example.com · shop");
    assert_eq!(d.text(|f| &f.search), "");
    assert!(d.form(|f, w, _| f.test_focus.is_focused(w)));
    d.with(|_, w, _| assert!(texts(w).iter().all(|t| !t.text().contains("s3cret"))));
    // Undo in the search field must not bring the URL back.
    d.click("conn-change");
    d.press("ctrl-z");
    assert_eq!(d.text(|f| &f.search), "");
    d.press("escape");
    assert!(
        d.on_form(),
        "Escape leaves the change of kind, not the dialog"
    );
    d.click("save");
    let (saved, stored) = d.with(|l, _, cx| {
        let l = l.read(cx);
        let c = l.conns[0].clone();
        let pw = l.store.password(&c.id).unwrap();
        (c, pw)
    });
    assert_eq!(stored.as_deref(), Some("s3cret"));
    assert!(!serde_json::to_string(&saved).unwrap().contains("s3cret"));
}

#[gpui_kit::test]
fn a_rediss_url_asks_for_tls(cx: &mut TestAppContext) {
    let mut d = Dialog::open(cx, Vec::new(), false);
    d.paste("rediss://:pw@cache.local/3");
    assert_eq!(d.kind(), DbKind::Redis);
    assert_eq!(d.form(|f, _, _| f.tls), Tls::Required);
    assert_eq!(d.text(|f| &f.redis_index), "3");
}

#[gpui_kit::test]
fn an_unknown_url_says_so_without_the_password(cx: &mut TestAppContext) {
    let mut d = Dialog::open(cx, Vec::new(), false);
    d.paste("mongodb://bob:s3cret@host/db");
    assert!(!d.on_form());
    assert!(d.shown("conn-nothing"));
    assert_eq!(d.text(|f| &f.search), "mongodb://host/db");
    d.click("conn-clear");
    assert_eq!(d.text(|f| &f.search), "");
    assert!(d.focused(|f| &f.search));
}

#[gpui_kit::test]
fn changing_the_kind_keeps_what_fits(cx: &mut TestAppContext) {
    let mut d = Dialog::open(cx, Vec::new(), false);
    d.click(("engine", 1usize));
    d.input("orders");
    d.with(|l, window, cx| {
        let form = l.read(cx).form.clone().unwrap();
        form.update(cx, |f, cx| {
            for (input, v) in [
                (&f.host, "db.internal"),
                (&f.user, "app"),
                (&f.password, "pw"),
                (&f.database, "shop"),
            ] {
                input.update(cx, |s, cx| s.set_value(v, window, cx));
            }
        });
    });
    let kept = |d: &mut Dialog| {
        assert_eq!(d.text(|f| &f.name), "orders");
        assert_eq!(d.text(|f| &f.host), "db.internal");
        assert_eq!(d.text(|f| &f.user), "app");
        assert_eq!(d.text(|f| &f.password), "pw");
        assert_eq!(d.text(|f| &f.database), "shop");
    };
    d.click("conn-change");
    d.click(("engine", 0usize));
    assert_eq!(d.kind(), DbKind::Mysql);
    assert_eq!(d.text(|f| &f.port), "3306");
    assert!(d.shown("conn-note"));
    kept(&mut d);
    // A file has a path of its own: the database name is not put in its place.
    d.click("conn-change");
    d.click(("engine", 4usize));
    assert_eq!(d.text(|f| &f.path), "");
    assert!(!d.shown("conn-host"));
    d.click("conn-change");
    d.click(("engine", 1usize));
    assert_eq!(d.text(|f| &f.port), "5432");
    assert_eq!(d.form(|f, _, _| f.tls), Tls::Required);
    kept(&mut d);
}

#[gpui_kit::test]
fn editing_opens_the_form_and_saving_it_unchanged_changes_nothing(cx: &mut TestAppContext) {
    let tunnel = SshConfig {
        host: "jump".into(),
        port: 2222,
        user: "ops".into(),
        auth: SshAuth::Password,
        key_path: None,
        secret: None,
    };
    let cases = [
        SavedConnection {
            ssh: Some(tunnel),
            mcp: Some(McpAccess::Off),
            color: Some("#10b981".into()),
            icon: Some("star".into()),
            ..server("pg", DbKind::Postgres)
        },
        SavedConnection {
            program: Some("sqlplus.exe".into()),
            tls: Tls::Disabled,
            ..server("ora", DbKind::Oracle)
        },
        SavedConnection {
            allow_legacy_certs: true,
            ..server("ms", DbKind::SqlServer)
        },
        SavedConnection {
            database: None,
            user: String::new(),
            ..server("redis", DbKind::Redis)
        },
        SavedConnection {
            read_only: true,
            ..sqlite("lite", "lite", Env::Prod)
        },
    ];
    for saved in cases {
        let mut d = Dialog::open(cx, vec![saved.clone()], true);
        assert!(d.on_form(), "{}: straight to the form", saved.id);
        d.click("save");
        assert!(!d.open_dialog(), "{}", saved.id);
        let now = d.with(|l, _, cx| l.read(cx).conns[0].clone());
        assert_eq!(
            serde_json::to_value(&now).unwrap(),
            serde_json::to_value(&saved).unwrap()
        );
    }
}

#[gpui_kit::test]
fn what_is_missing_is_said_under_its_field(cx: &mut TestAppContext) {
    let mut d = Dialog::open(cx, Vec::new(), false);
    d.click(("engine", 1usize));
    d.click("test");
    let bad = d.form(|f, _, _| f.errors.iter().map(|(b, _)| *b).collect::<Vec<_>>());
    assert!(bad == [Bad::Name, Bad::User]);
    assert!(d.focused(|f| &f.name));
    d.input("orders");
    let bad = d.form(|f, _, _| f.errors.iter().map(|(b, _)| *b).collect::<Vec<_>>());
    assert!(bad == [Bad::User], "typing answers the name");
    assert!(d.open_dialog());
}

#[gpui_kit::test]
fn folded_rows_show_their_value(cx: &mut TestAppContext) {
    use rust_i18n::t;
    let mut d = Dialog::open(cx, Vec::new(), false);
    d.click(("engine", 1usize));
    let value = |d: &mut Dialog, fold: Fold| d.form(move |f, _, cx| f.fold_value(fold, cx));
    assert_eq!(value(&mut d, Fold::Ssh), t!("conn.off"));
    assert_eq!(value(&mut d, Fold::Tls), t!("conn.tls_required"));
    assert_eq!(value(&mut d, Fold::Look), t!("conn.icon_initials"));
    d.click("conn-fold-tls");
    d.click("tls-disabled");
    assert_eq!(value(&mut d, Fold::Tls), t!("conn.off"));
    assert!(d.shown("tls-warning"));
    let read_write = value(&mut d, Fold::Mcp);
    d.click("conn-env-4");
    assert_ne!(
        value(&mut d, Fold::Mcp),
        read_write,
        "Production is read-only"
    );
    d.click("conn-fold-ssh");
    assert!(!d.shown("tls-disabled"), "one row open at a time");
    d.click("ssh-on-label");
    d.click("ssh-host");
    d.input("jump.local");
    assert_eq!(value(&mut d, Fold::Ssh), "jump.local");
}

#[gpui_kit::test]
fn tab_reaches_the_fields_and_rows_in_order_and_enter_presses_them(cx: &mut TestAppContext) {
    let mut d = Dialog::open(cx, Vec::new(), false);
    let focused = |d: &mut Dialog, id: gpui_kit::ElementId| {
        d.with(move |_, w, _| w.find(id).focused() == Some(true))
    };
    // Step 1: from the search on to the categories and the tiles; Enter chooses.
    for _ in 0..12 {
        d.press("tab");
        if focused(&mut d, ("engine", 1usize).into()) {
            break;
        }
    }
    assert!(focused(&mut d, ("engine", 1usize).into()));
    d.press("enter");
    assert_eq!(d.kind(), DbKind::Postgres);
    assert!(d.focused(|f| &f.name));
    // One stop for the whole environment choice, on the one picked.
    let env = d.form(|f, _, _| f.env);
    d.press("tab");
    assert!((0..5).any(|i| focused(&mut d, format!("conn-env-{i}").into())));
    assert!(d.form(|f, _, _| f.env) == env);
    let order: [fn(&ConnForm) -> &Entity<InputState>; 4] =
        [|f| &f.host, |f| &f.port, |f| &f.user, |f| &f.password];
    for field in order {
        d.press("tab");
        assert!(d.focused(field));
    }
    for _ in 0..4 {
        d.press("tab");
        if focused(&mut d, "conn-fold-ssh".into()) {
            break;
        }
    }
    assert!(focused(&mut d, "conn-fold-ssh".into()));
    d.press("enter");
    assert!(
        d.shown("ssh-on-label"),
        "Enter opens the row, it does not save"
    );
    assert!(d.open_dialog());
    assert!(d.form(|f, _, _| f.errors.is_empty()));
    d.press("tab");
    assert!(focused(&mut d, "conn-fold-tls".into()));
}

#[gpui_kit::test]
fn ctrl_enter_saves(cx: &mut TestAppContext) {
    let mut d = Dialog::open(cx, vec![server("pg", DbKind::Postgres)], true);
    d.press("ctrl-enter");
    assert!(!d.open_dialog());
}

#[gpui_kit::test]
fn both_steps_are_the_same_size_also_in_a_small_window(cx: &mut TestAppContext) {
    for (w, h) in [(1300., 800.), (800., 600.), (560., 420.)] {
        let mut d = Dialog::open(cx, Vec::new(), false);
        d.cx.simulate_window_resize(d.h, size(px(w), px(h)));
        d.settle();
        let first = d.with(|_, w, _| w.find("conn-form").bounds());
        d.click(("engine", 1usize));
        let second = d.with(|_, w, _| w.find("conn-form").bounds());
        assert_eq!(first, second, "{w} x {h}");
        assert!(second.right() <= px(w) && second.bottom() <= px(h));
    }
}

// "Copy connection string": what the menu copies, and the string pasted back into the form.

const SECRET: &str = "p@ss:w/r?d#1% ü";

impl Dialog<'_> {
    /// The app with `c` saved in the Space, and `pw` as its password.
    fn saved<'a>(cx: &'a mut TestAppContext, c: SavedConnection, pw: Option<&str>) -> Dialog<'a> {
        let id = c.id.clone();
        let (h, l) = locus(cx, 1300., vec![c], &[&id], None);
        let mut d = Dialog { cx, h, l };
        d.with(|l, _, cx| {
            l.update(cx, |l, _| {
                if let Some(pw) = pw {
                    l.store.set_password(&l.conns[0], Some(pw)).unwrap();
                }
            });
        });
        d.settle();
        d
    }

    fn copy(&mut self) -> String {
        self.with(|l, _, cx| {
            l.update(cx, |l, cx| {
                let id = l.conns[0].id.clone();
                l.copy_connection_string(&id, cx)
            })
        });
        self.settle();
        self.clipboard()
    }

    fn clipboard(&mut self) -> String {
        self.cx
            .read_from_clipboard()
            .and_then(|c| c.text())
            .unwrap_or_default()
    }

    fn sees(&mut self, text: &str) -> bool {
        use gpui_kit::base::test_support::texts;
        self.with(|_, w, _| texts(w).iter().any(|t| t.text().contains(text)))
    }

    /// The newest toast.
    fn said(&mut self) -> String {
        self.with(|l, _, cx| {
            l.read(cx)
                .toasts
                .read(cx)
                .newest()
                .unwrap_or("")
                .to_string()
        })
    }

    /// Opens the row's menu and presses the entry called `key`.
    fn choose(&mut self, key: &str) {
        use gpui_kit::{MouseButton, test::TestEventExt as _};
        self.with(|_, w, cx| w.right_click(("conn", 0usize), cx));
        self.settle();
        let label = rust_i18n::t!(key).into_owned();
        self.with(|_, w, cx| {
            use gpui_kit::base::test_support::texts;
            let at = texts(w)
                .iter()
                .find(|t| t.text() == label)
                .unwrap_or_else(|| panic!("no {label}"))
                .bounds()
                .center();
            w.pointer_move(at, None, cx);
            w.pointer_down(at, MouseButton::Left, cx);
            w.pointer_up(at, MouseButton::Left, cx);
        });
        self.settle();
    }
}

fn pg(env: Env) -> SavedConnection {
    SavedConnection {
        env,
        tls: Tls::Required,
        ..server("c1", DbKind::Postgres)
    }
}

#[gpui_kit::test]
fn the_menu_copies_the_string_with_its_password_at_once(cx: &mut TestAppContext) {
    let mut d = Dialog::saved(cx, pg(Env::Dev), Some(SECRET));
    d.choose("conn.share_menu_password");
    assert!(!d.open_dialog());
    let (c, password) = locus_core::connection::store::parse_url(&d.clipboard()).unwrap();
    assert_eq!((password.as_str(), c.tls), (SECRET, Tls::Required));
    assert_eq!(d.said(), rust_i18n::t!("conn.share_copied"));
    assert!(!d.sees("p@ss"), "the password is never on screen");
}

/// Pasted it becomes a Development connection: the one who hands it on is told.
#[gpui_kit::test]
fn copying_says_what_the_string_does_not_carry(cx: &mut TestAppContext) {
    let c = SavedConnection {
        ssh: Some(SshConfig::new()),
        ..pg(Env::Prod)
    };
    let mut d = Dialog::saved(cx, c, None);
    d.copy();
    let (env, ssh) = (
        rust_i18n::t!("conn.share_env"),
        rust_i18n::t!("conn.share_ssh"),
    );
    let said = d.said();
    assert!(said.contains(&*env) && said.contains(&*ssh), "{said}");
}

#[gpui_kit::test]
fn without_a_saved_password_the_rest_is_copied_and_it_is_said(cx: &mut TestAppContext) {
    let mut d = Dialog::saved(cx, pg(Env::Dev), None);
    assert_eq!(
        d.copy(),
        "postgresql://app@db.internal:5432/shop?sslmode=verify-full"
    );
    assert!(d.said().contains(&*rust_i18n::t!("conn.share_password")));
}

#[gpui_kit::test]
fn the_menu_names_the_password_only_where_there_can_be_one(cx: &mut TestAppContext) {
    use crate::connections::share::can_have_password;
    let mut d = Dialog::saved(cx, sqlite("s1", "demo", Env::Dev), None);
    d.with(|_, w, cx| w.right_click(("conn", 0usize), cx));
    d.settle();
    assert!(d.sees(&rust_i18n::t!("conn.share_menu")));
    assert!(!d.sees(&rust_i18n::t!("conn.share_menu_password")));
    let windows = SavedConnection {
        windows_auth: true,
        ..server("c1", DbKind::SqlServer)
    };
    assert!(!can_have_password(&windows));
}

#[gpui_kit::test]
fn a_copied_string_fills_a_new_connection_with_the_same_fields(cx: &mut TestAppContext) {
    let saved = [
        (DbKind::Mysql, Tls::Disabled, "db.internal", "shop"),
        (DbKind::Mysql, Tls::Required, "db.internal", "shop"),
        (DbKind::Postgres, Tls::Unverified, "::1", "my db/1"),
        (DbKind::Oracle, Tls::Required, "db.internal", "ORCL"),
        (DbKind::Oracle, Tls::Disabled, "db.internal", "ORCL"),
        (DbKind::SqlServer, Tls::Unverified, "db.internal", "shop"),
        (DbKind::SqlServer, Tls::Disabled, "db.internal", "shop"),
        (DbKind::Redis, Tls::Unverified, "cache.internal", "3"),
        (DbKind::Redis, Tls::Disabled, "cache.internal", "3"),
    ];
    for (kind, tls, host, database) in saved {
        let c = SavedConnection {
            tls,
            host: host.into(),
            port: 7001,
            user: "a@b:c".into(),
            database: Some(database.into()),
            ..server("c1", kind)
        };
        let mut d = Dialog::saved(cx, c, Some(SECRET));
        let url = d.copy();
        d.with(|l, w, cx| l.update(cx, |l, cx| l.open_form(None, w, cx)));
        d.settle();
        d.paste(&url);
        assert_eq!(d.kind(), kind, "{url}");
        assert_eq!(d.form(|f, _, _| f.tls), tls, "{url}");
        assert_eq!(d.text(|f| &f.host), host, "{url}");
        assert_eq!(d.text(|f| &f.port), "7001", "{url}");
        assert_eq!(d.text(|f| &f.user), "a@b:c", "{url}");
        assert_eq!(d.text(|f| &f.password), SECRET, "{url}");
        let field = if kind == DbKind::Redis {
            d.text(|f| &f.redis_index)
        } else {
            d.text(|f| &f.database)
        };
        assert_eq!(field, database, "{url}");
    }

    let file = SavedConnection {
        database: Some(r"C:\data\my app #1.db".into()),
        ..sqlite("s1", "demo", Env::Dev)
    };
    let mut d = Dialog::saved(cx, file, None);
    let url = d.copy();
    d.with(|l, w, cx| l.update(cx, |l, cx| l.open_form(None, w, cx)));
    d.settle();
    d.paste(&url);
    assert_eq!(d.kind(), DbKind::Sqlite);
    assert_eq!(d.text(|f| &f.path), "C:/data/my app #1.db");
}

#[gpui_kit::test]
fn custom_color_picker_switches_tabs_picks_swatch_and_closes_on_escape(cx: &mut TestAppContext) {
    let mut d = Dialog::open(cx, Vec::new(), false);
    d.click(("engine", 1usize));
    d.click("conn-fold-look");
    assert!(d.shown("conn-color-custom"));

    // Preset swatches and the custom trigger stay on one row at the default dialog width.
    let (first_swatch, trigger) = d.with(|_, w, _| {
        (
            w.find(("conn-color", 0usize)).bounds(),
            w.find("conn-color-custom").bounds(),
        )
    });
    assert!(
        (first_swatch.center().y - trigger.center().y).abs() < px(1.0),
        "custom trigger should align on the swatch row: {first_swatch:?} vs {trigger:?}"
    );
    assert!(trigger.left() > first_swatch.right());

    // Opening the popover shows the custom SV pad and hue bar.
    d.click("conn-color-custom");
    assert!(d.shown("conn-color-panel"));
    assert!(d.shown("conn-color-pad"));
    assert!(d.shown("conn-color-hue"));
    let custom_h = d.with(|_, w, _| w.find("conn-color-panel").bounds().size.height);

    // Switching to the swatch grid keeps the popover height steady.
    d.click("conn-color-tab-swatches");
    assert!(d.shown("conn-color-grid"));
    let swatches_h = d.with(|_, w, _| w.find("conn-color-panel").bounds().size.height);
    assert!(
        (custom_h - swatches_h).abs() < px(1.0),
        "popover height should not jump between tabs: {custom_h:?} vs {swatches_h:?}"
    );

    // Escape closes the popover without closing the dialog.
    d.press("escape");
    assert!(!d.shown("conn-color-panel"));
    assert!(d.open_dialog());

    // Clicking a swatch commits it and closes the popover.
    d.click("conn-color-custom");
    d.click(("conn-palette-swatch", 4usize));
    assert!(!d.shown("conn-color-panel"));
    let expected = super::color::SWATCH_GRID[0][4];
    assert_eq!(d.form(|f, _, _| f.color.clone()).as_deref(), Some(expected));
    assert!(super::color::is_custom_color(
        &d.form(|f, _, _| f.color.clone())
    ));

    // Clicking a preset swatch updates the colour back to a preset.
    d.click(("conn-color", 0usize));
    assert_eq!(
        d.form(|f, _, _| f.color.clone()).as_deref(),
        Some(super::CONN_COLORS[0])
    );
    assert!(!super::color::is_custom_color(
        &d.form(|f, _, _| f.color.clone())
    ));
}

#[gpui_kit::test]
fn custom_color_picker_accepts_typed_hex_and_commits_on_enter(cx: &mut TestAppContext) {
    let mut d = Dialog::open(cx, Vec::new(), false);
    d.click(("engine", 1usize));
    d.click("conn-fold-look");
    d.click("conn-color-custom");
    d.click("conn-color-hex");
    d.press("ctrl-a");
    d.input("#1a2b3c");
    assert_eq!(
        d.form(|f, _, _| f.color.clone()).as_deref(),
        Some("#1a2b3c")
    );
    d.press("enter");
    assert!(!d.shown("conn-color-panel"));
    assert!(d.open_dialog());
}
