//! The buttons beside Run in a query tab's header: which there are, and the ones the user
//! chose (Settings › Toolbar, or a right-click on the header).
use super::*;
use crate::shell::keymap::with_key;

/// A command that can stand in the header.
pub(crate) struct Tool {
    pub cmd: Shortcut,
    /// Id of its button.
    pub id: &'static str,
    /// Its name in `settings.json`, that of its action.
    pub name: &'static str,
    pub icon: &'static str,
    /// Longer text for the tooltip than the command's name; empty = none.
    pub tip: &'static str,
}

const fn tool(
    cmd: Shortcut,
    id: &'static str,
    name: &'static str,
    icon: &'static str,
    tip: &'static str,
) -> Tool {
    Tool {
        cmd,
        id,
        name,
        icon,
        tip,
    }
}

/// Commands whose button is always on screen (new tab, History, the Git panel, Replace in the
/// Find bar) are not offered here; a settings file that still names one loads without it.
#[rustfmt::skip]
pub(crate) const TOOLS: &[Tool] = &[
    tool(Shortcut::Explain, "explain", "Explain", "explain", "explain.tooltip"),
    tool(Shortcut::Format, "format", "Format", "format", "format.tooltip"),
    tool(Shortcut::Find, "find", "Find", "search", "find.tooltip"),
    tool(Shortcut::Save, "header-save", "Save", "save", "shell.save"),
    tool(Shortcut::RunStatement, "tool-run-statement", "RunStatement", "play", ""),
    tool(Shortcut::OpenFile, "tool-open-file", "OpenFile", "folder", ""),
    tool(Shortcut::SaveQuery, "tool-save-query", "SaveQuery", "star", ""),
    tool(Shortcut::OpenSaved, "tool-open-saved", "OpenSaved", "query", ""),
    tool(Shortcut::ShowVariables, "tool-variables", "ShowVariables", "puzzle", ""),
    tool(Shortcut::Export, "tool-export", "Export", "download", "export.tooltip"),
    tool(Shortcut::ImportData, "tool-import", "ImportData", "arrow-up-to-line", ""),
    tool(Shortcut::OpenDiagram, "tool-diagram", "OpenDiagram", "workflow", ""),
    tool(Shortcut::ToggleZoom, "tool-zoom", "ToggleZoom", "maximize", ""),
    tool(Shortcut::NewWindow, "tool-window", "NewWindow", "external-link", ""),
];

/// Shown until the user chooses others.
const DEFAULT: [&str; 4] = ["Explain", "Format", "Find", "Save"];
/// More would leave no room for the connection's name.
pub(crate) const MAX_TOOLS: usize = 10;
/// The chosen buttons from left to right. Names this version does not know are left out.
pub(crate) fn chosen(s: &Settings) -> Vec<&'static Tool> {
    let find = |n: &str| TOOLS.iter().find(|t| t.name == n);
    let mut out: Vec<&'static Tool> = match &s.toolbar {
        None => DEFAULT.iter().filter_map(|n| find(n)).collect(),
        Some(names) => names.iter().filter_map(|n| find(n)).collect(),
    };
    let mut seen = Vec::new();
    out.retain(|t| {
        !seen.contains(&t.name) && {
            seen.push(t.name);
            true
        }
    });
    out.truncate(MAX_TOOLS);
    out
}

/// Changes the chosen buttons.
pub(crate) fn change(s: &mut Settings, f: impl FnOnce(&mut Vec<&'static str>)) {
    let mut names = chosen(s).iter().map(|t| t.name).collect();
    f(&mut names);
    s.toolbar = (names != DEFAULT).then(|| names.iter().map(|n| n.to_string()).collect());
}

/// Adds `name` at the right end, or takes it away.
pub(crate) fn toggle(s: &mut Settings, name: &'static str) {
    change(s, |v| match v.iter().position(|n| *n == name) {
        Some(i) => {
            v.remove(i);
        }
        None if v.len() < MAX_TOOLS => v.push(name),
        None => {}
    });
}

impl Tool {
    pub(crate) fn label(&self) -> String {
        crate::shell::shortcuts::command_name(self.cmd)
    }

    fn tooltip(&self, cx: &App) -> String {
        let text = match self.tip {
            "" => self.label(),
            k => t!(k).into_owned(),
        };
        with_key(text, self.cmd, cx)
    }
}

impl Locus {
    /// Whether this header has a button for `cmd`: Explain needs a plan, and a page window has
    /// no use for what only the main window has. A table view or diagram has its own
    /// "Open in new window" button, so the chosen one would stand there twice.
    pub(crate) fn offers(&self, cmd: Shortcut, can_explain: bool, cx: &App) -> bool {
        (cmd != Shortcut::Explain || can_explain)
            && !(self.page_window && crate::shell::windows::main_only(cmd))
            && !(cmd == Shortcut::NewWindow && {
                let t = self.active_tab(cx).read(cx);
                t.table_mode.is_some() || t.diagram.is_some()
            })
    }

    /// The chosen buttons, those beyond `room` in a menu. Explain also needs an engine with
    /// plans. A header without room for the transaction mode (`tx_menu`: whether it is
    /// manual) offers it in that menu too.
    pub(crate) fn header_tools(
        &self,
        can_explain: bool,
        room: usize,
        tx_menu: Option<bool>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut tools = chosen(crate::settings::get(cx));
        tools.retain(|t| self.offers(t.cmd, can_explain, cx));
        let rest = match tools.len() > room {
            // The menu's button takes a place too.
            true => tools.split_off(room.saturating_sub(1)),
            false => Vec::new(),
        };
        let more = (!rest.is_empty() || tx_menu.is_some()).then(|| {
            let me = cx.entity().downgrade();
            btn::icon("tools-rest", crate::shell::icons::icon("more"))
                .tooltip(t!("tools.more").into_owned())
                .dropdown_menu(move |mut menu, _, cx| {
                    if let Some(manual) = tx_menu {
                        for (label, want) in
                            [(t!("txn.mode_auto"), false), (t!("txn.mode_manual"), true)]
                        {
                            let me = me.clone();
                            menu = menu.item(
                                crate::ui::menu::new(label.into_owned())
                                    .checked(manual == want)
                                    .on_click(move |_, window, cx| {
                                        if manual != want {
                                            let _ = me.update(cx, |this, cx| {
                                                this.tx_toggle_mode(window, cx)
                                            });
                                        }
                                    }),
                            );
                        }
                        if !rest.is_empty() {
                            menu = menu.separator();
                        }
                    }
                    for t in &rest {
                        let (me, cmd) = (me.clone(), t.cmd);
                        let key = crate::shell::keymap::menu_key(cmd, cx);
                        menu = menu.item(crate::ui::menu::row(
                            t.label(),
                            Some(t.icon),
                            key,
                            false,
                            move |window, cx| {
                                let _ = me.update(cx, |this, cx| {
                                    this.perform(cmd, false, window, cx);
                                });
                            },
                        ));
                    }
                    menu
                })
                .into_any_element()
        });
        tools
            .into_iter()
            .map(|t| {
                let cmd = t.cmd;
                let icon = crate::shell::icons::icon(t.icon);
                btn::icon(t.id, icon)
                    .tooltip(t.tooltip(cx))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.perform(cmd, false, window, cx);
                    }))
                    .into_any_element()
            })
            .chain(more)
            .collect()
    }

    /// Right-click on the header's buttons: each one on or off, and the page to sort them.
    pub(crate) fn toolbar_menu(
        cx: &mut Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let me = cx.entity().downgrade();
        move |mut menu, _, cx| {
            let on: Vec<&str> = chosen(crate::settings::get(cx))
                .iter()
                .map(|t| t.name)
                .collect();
            for t in TOOLS {
                let (name, shown) = (t.name, on.contains(&t.name));
                menu = menu.item(
                    crate::ui::menu::new(t.label())
                        .checked(shown)
                        .disabled(!shown && on.len() >= MAX_TOOLS)
                        .on_click(move |_, _, cx| {
                            crate::settings::update(cx, |s| toggle(s, name));
                            cx.refresh_windows();
                        }),
                );
            }
            let me = me.clone();
            menu.separator().item(crate::ui::menu::item(
                t!("tools.customize").into_owned(),
                Some("gear"),
                move |window, cx| {
                    let _ = me.update(cx, |this, cx| {
                        this.open_settings_cat(crate::settings::page::Cat::Toolbar, window, cx)
                    });
                },
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    fn names(s: &Settings) -> Vec<&'static str> {
        chosen(s).iter().map(|t| t.name).collect()
    }

    #[test]
    fn the_names_are_those_of_the_actions() {
        for t in TOOLS {
            assert_eq!(t.cmd.name(), t.name);
            assert_eq!(TOOLS.iter().filter(|o| o.id == t.id).count(), 1);
            assert_ne!(t.label(), "", "{}", t.name);
        }
    }

    #[test]
    fn buttons_are_added_and_taken_away() {
        let mut s = Settings::default();
        assert_eq!(names(&s), DEFAULT);
        toggle(&mut s, "OpenSaved");
        assert_eq!(
            names(&s),
            ["Explain", "Format", "Find", "Save", "OpenSaved"]
        );
        toggle(&mut s, "OpenSaved");
        assert_eq!(s.toolbar, None, "the default is not written down");
        for t in TOOLS {
            if !DEFAULT.contains(&t.name) {
                toggle(&mut s, t.name);
            }
        }
        assert_eq!(names(&s).len(), MAX_TOOLS);
        change(&mut s, |v| v.clear());
        assert_eq!(names(&s), Vec::<&str>::new());
        assert_eq!(s.toolbar, Some(Vec::new()), "none is a choice too");
    }

    #[test]
    fn settings_naming_a_removed_button_still_load() {
        let s: Settings = serde_json::from_str(
            r#"{ "toolbar": ["NewTab", "History", "Save", "ToggleGit", "Replace"] }"#,
        )
        .expect("settings");
        assert_eq!(names(&s), ["Save"]);
    }

    #[test]
    fn unknown_and_repeated_names_are_left_out() {
        let s = Settings {
            toolbar: Some(
                ["Save", "Teleport", "Save", "Find"]
                    .map(String::from)
                    .into(),
            ),
            ..Default::default()
        };
        assert_eq!(names(&s), ["Save", "Find"]);
    }
}
