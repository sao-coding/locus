//! The Settings tab ("Strata v3" settings page): a search box and categories
//! on the left, on the right boxes of rows "label / description / control" (`parts`).
//! `defs` lists the settings; the other categories bring their own rows. Every change is
//! saved and applied at once, marked while it differs from the default, and can be reset.
use crate::shell::scale::*;
use crate::shell::seg::{SegItem, seg};
use crate::shell::*;
use crate::ui::toggle;
use std::cell::Cell;
use std::rc::Rc;

mod about;
mod cards;
mod controls;
mod defs;
pub(crate) mod fonts;
mod keys;
mod manage;
mod parts;
mod paths;
mod preview;
mod render;
mod reset;
mod tools;
pub(crate) use defs::{CATS, Cat};
use defs::{Ctl, DEFS, Def, def};
pub(crate) use manage::ManageEvent;
pub(crate) use parts::{Row, Section, Show};

/// Page widths (at the default interface size) below which the category list gets narrower,
/// then moves into a menu above the page.
const PAGE_NARROW_W: f32 = 660.0;
const PAGE_TINY_W: f32 = 480.0;
/// Values of the Space tint, weakest first.
const TINTS: [f32; 5] = [0.0, 0.5, 1.0, 1.5, 2.0];

/// The interface font size against the default one.
fn zoom(cx: &App) -> f32 {
    f32::from(cx.theme().font_size) / TX_BASE
}

pub(crate) enum SettingsPageEvent {
    Language(&'static str),
    /// A setting was saved: re-apply theme, material, motion.
    Changed,
    /// "Restart and update" in About.
    RestartToUpdate,
    /// MCP access summary: open this connection's dialog.
    EditConnection(String),
    /// Settings › Spaces / Connections asks the app to act.
    Manage(ManageEvent),
}

impl EventEmitter<SettingsPageEvent> for SettingsPage {}

/// Every word of `query` appears in `hay` (case-insensitive). Empty matches all.
pub(crate) fn matches_query(hay: &str, query: &str) -> bool {
    let hay = hay.to_lowercase();
    query
        .split_whitespace()
        .all(|w| hay.contains(&w.to_lowercase()))
}

type Apply = Rc<dyn Fn(&mut Settings)>;

struct Choice {
    id: String,
    label: String,
    on: bool,
    lang: Option<&'static str>,
    apply: Apply,
}

pub(crate) struct SettingsPage {
    s: Settings,
    search: Entity<InputState>,
    cat: Cat,
    query: String,
    /// The settings that differ from their defaults are shown instead of `cat`.
    changed_view: bool,
    /// Settings whose long explanation is open.
    more: Vec<Ctl>,
    /// Width of the page in the last frame.
    width: Rc<Cell<f32>>,
    /// Settings › Fonts: the list of each of [`fonts::PLACES`].
    fonts: [fonts::FontPicker; 3],
    /// Settings › Git: path of the git executable.
    git_path: Entity<InputState>,
    scroll: ScrollHandle,
    /// The release notes card in About.
    notes_scroll: ScrollHandle,
    /// Settings › Shortcuts: the command a new key is awaited for.
    recording: Option<keys::Recording>,
    record_focus: FocusHandle,
    /// Page focus target: the search box is not focused when the tab opens (audit S2).
    focus: FocusHandle,
    _git_sub: Subscription,
    _sub: Subscription,
    /// Re-renders About when the update check changes state.
    _upd: Option<Subscription>,
    /// MCP port box (Settings › MCP).
    pub(crate) mcp_port: Entity<InputState>,
    /// Re-renders MCP when the server state changes.
    _mcp: Option<Subscription>,
    _mcp_port: Subscription,
    /// The app listed by Spaces and Connections (`manage`); `None` in tests.
    host: Option<WeakEntity<Locus>>,
    _host: Option<Subscription>,
    /// What the last render of About › Updates showed (button ids, optional rows), for tests.
    #[cfg(test)]
    pub(crate) shown: std::cell::RefCell<Vec<&'static str>>,
}

impl SettingsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("sp.search").to_string()));
        let sub = cx.subscribe(&search, |this: &mut Self, input, ev: &InputEvent, cx| {
            if let InputEvent::Change = ev {
                this.query = input.read(cx).value().to_string();
                this.stop_recording(cx);
                this.scroll.set_offset(Default::default());
                cx.notify();
            }
        });
        let mcp_port = cx.new(|cx| {
            let mut i = InputState::new(window, cx);
            i.set_value(crate::mcp::Mcp::port(cx).to_string(), window, cx);
            i
        });
        let mcp_sub = cx.subscribe_in(
            &mcp_port,
            window,
            |this: &mut Self, _, ev: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    this.apply_mcp_port(window, cx);
                }
            },
        );
        let git_path = cx.new(|cx| {
            let mut i =
                InputState::new(window, cx).placeholder(t!("git.set_path_placeholder").to_string());
            i.set_value(crate::settings::get(cx).git_path(), window, cx);
            i
        });
        let git_sub = cx.subscribe(&git_path, |this: &mut Self, input, ev: &InputEvent, cx| {
            if let InputEvent::Change = ev {
                let v = input.read(cx).value().trim().to_string();
                crate::settings::update(cx, |s| s.git_mut().path = (!v.is_empty()).then_some(v));
                this.s = crate::settings::get(cx).clone();
                cx.emit(SettingsPageEvent::Changed);
            }
        });
        // Also changed elsewhere (the new-tab position in the sidebar, another window).
        cx.observe_global::<crate::settings::AppSettings>(|this, cx| {
            this.s = crate::settings::get(cx).clone();
            cx.notify();
        })
        .detach();
        let fonts = fonts::PLACES.map(|p| fonts::FontPicker::new(p, window, cx));
        Self {
            s: crate::settings::get(cx).clone(),
            fonts,
            search,
            git_path,
            _git_sub: git_sub,
            cat: Cat::General,
            query: String::new(),
            changed_view: false,
            more: Vec::new(),
            // Wide until measured.
            width: Rc::new(Cell::new(f32::MAX)),
            scroll: ScrollHandle::new(),
            notes_scroll: ScrollHandle::new(),
            recording: None,
            record_focus: cx.focus_handle(),
            focus: cx.focus_handle(),
            _sub: sub,
            _upd: crate::update::entity(cx).map(|u| cx.observe(&u, |_, _, cx| cx.notify())),
            mcp_port,
            _mcp: crate::mcp::entity(cx).map(|m| cx.observe(&m, |_, _, cx| cx.notify())),
            _mcp_port: mcp_sub,
            host: None,
            _host: None,
            #[cfg(test)]
            shown: Default::default(),
        }
    }

    /// Switches to `cat` (clears the search).
    pub(crate) fn show_cat(&mut self, cat: Cat, window: &mut Window, cx: &mut Context<Self>) {
        self.cat = cat;
        self.stop_recording(cx);
        self.changed_view = false;
        self.scroll.set_offset(Default::default());
        self.query.clear();
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        self.entered(cat, cx);
        cx.notify();
    }

    /// `cat` was opened: About asks GitHub for the release notes when none are kept yet.
    fn entered(&self, cat: Cat, cx: &mut App) {
        if cat == Cat::About
            && let Some(u) = crate::update::entity(cx)
        {
            u.update(cx, |u, cx| u.ensure_notes(cx));
        }
    }

    /// The page as after typing `q` in its search box.
    #[cfg(test)]
    pub(crate) fn search_for(&mut self, q: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |s, cx| s.set_value(q.to_string(), window, cx));
        self.query = q.into();
        cx.notify();
    }

    pub fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn search_matches_every_word_in_any_order() {
        assert!(matches_query(
            "Row limit of new tabs Existing tabs keep their own limit",
            "limit"
        ));
        assert!(matches_query("Row limit of new tabs", "TABS row"));
        assert!(!matches_query("Row limit of new tabs", "row cap"));
        assert!(matches_query("anything", "   "));
    }
}

/// Settings › About › Updates per kind of copy, rendered for real: the buttons
/// ([`render::update_buttons`]) and the rows a copy that updates itself gets.
#[cfg(test)]
mod about_update_tests {
    use super::*;
    use crate::update::{Dl, Offer, Updates};
    use gpui_kit::TestAppContext;
    use locus_core::update::update::Install;
    use locus_core::update::update_install::DlError;
    use std::path::PathBuf;
    // `super::*` brings GPUI's `test` macro; plain `#[test]` must stay Rust's.
    use std::prelude::v1::test;

    const NEWER: &str = "99.0.0";

    fn ready() -> Dl {
        Dl::Ready {
            version: NEWER.into(),
            path: PathBuf::from("x"),
        }
    }

    fn unsigned() -> Dl {
        Dl::Failed {
            version: NEWER.into(),
            err: DlError::Unsigned,
        }
    }

    /// Renders About with `u` as the app's updates; what it showed.
    fn shown(cx: &mut TestAppContext, u: Updates) -> Vec<&'static str> {
        cx.update(|cx| {
            gpui_kit::init(cx);
            u.set_global_for_test(cx);
        });
        let (page, vcx) = cx.add_window_view(SettingsPage::new);
        vcx.update(|window, cx| page.update(cx, |p, cx| p.show_cat(Cat::About, window, cx)));
        vcx.run_until_parked();
        vcx.update(|_, cx| page.read(cx).shown.borrow().clone())
    }

    const SELF_UPDATING: [Install; 3] =
        [Install::SingleExe, Install::PortableZip, Install::Installer];

    #[gpui_kit::test]
    fn up_to_date_shows_only_check_now(cx: &mut TestAppContext) {
        for k in SELF_UPDATING {
            let s = shown(cx, Updates::for_test(k, None, Dl::Idle));
            assert_eq!(s, ["upd-check", "row-auto-download", "row-beta"], "{k:?}");
        }
        let s = shown(cx, Updates::for_test(Install::Scoop, None, Dl::Idle));
        assert_eq!(s, ["upd-check"]);
    }

    #[gpui_kit::test]
    fn scoop_gets_the_command_and_no_download_rows(cx: &mut TestAppContext) {
        let s = shown(cx, Updates::for_test(Install::Scoop, Some(NEWER), ready()));
        assert_eq!(s, ["upd-copy", "upd-dismiss", "upd-check"]);
    }

    #[gpui_kit::test]
    fn installer_zip_and_single_exe_get_download_then_restart(cx: &mut TestAppContext) {
        for k in SELF_UPDATING {
            let rows = ["row-auto-download", "row-beta"];
            let s = shown(cx, Updates::for_test(k, Some(NEWER), Dl::Idle));
            assert_eq!(
                s,
                [
                    &["upd-get", "upd-open", "upd-dismiss", "upd-check"][..],
                    &rows
                ]
                .concat(),
                "{k:?}"
            );
            let s = shown(cx, Updates::for_test(k, Some(NEWER), ready()));
            assert_eq!(
                s,
                [
                    &["upd-restart", "upd-open", "upd-dismiss", "upd-check"][..],
                    &rows
                ]
                .concat(),
                "{k:?}"
            );
            let s = shown(cx, Updates::for_test(k, Some(NEWER), unsigned()));
            assert_eq!(
                s,
                [&["upd-open", "upd-dismiss", "upd-check"][..], &rows].concat(),
                "{k:?}"
            );
        }
    }

    /// The hero, support row and notes answer to "about", "star", "github" and "version"; the
    /// update rows to their own words.
    #[gpui_kit::test]
    fn about_search_finds_hero_support_and_notes(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            Updates::for_test(Install::Installer, None, Dl::Idle).set_global_for_test(cx);
        });
        let (page, vcx) = cx.add_window_view(SettingsPage::new);
        // (bare rows: hero, support row, notes; rows of the update box)
        let found = |q: &str, cx: &mut gpui_kit::VisualTestContext| {
            let all = cx.update(|_, cx| {
                page.update(cx, |p, cx| p.sections(Cat::About, Show::Search(q), cx))
            });
            let rows = |bare: bool| {
                all.iter()
                    .filter(|s| s.bare == bare)
                    .map(|s| s.rows.len())
                    .sum::<usize>()
            };
            (rows(true), rows(false))
        };
        for q in ["about", "star", "github", "version", "issue", "STAR GitHub"] {
            assert_eq!(found(q, vcx).0, 3, "{q:?} finds the hero and support row");
        }
        assert_eq!(found("beta", vcx), (0, 1), "only its row");
        assert_eq!(found("zzz-nothing", vcx), (0, 0));
    }

    #[test]
    fn buttons_per_offer() {
        use render::update_buttons as b;
        assert_eq!(b(Offer::Nothing, true), ["upd-check"]);
        assert_eq!(
            b(Offer::Command("scoop update locus"), false),
            ["upd-copy", "upd-check"]
        );
        assert_eq!(
            b(Offer::Download { retry: true }, false),
            ["upd-get", "upd-open", "upd-check"]
        );
        assert_eq!(b(Offer::Downloading, false), ["upd-open", "upd-check"]);
        assert_eq!(
            b(Offer::Restart, true),
            ["upd-restart", "upd-open", "upd-dismiss", "upd-check"]
        );
        assert_eq!(b(Offer::ByHand, false), ["upd-open", "upd-check"]);
    }
}
