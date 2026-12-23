//! Which settings differ from their defaults, and putting them back (with "Undo").
use super::*;
use locus_core::util::keymap::edit::KeymapFile;

impl SettingsPage {
    /// Marked as changed: another value than the default, and one that has an effect.
    pub(super) fn differs(&self, ctl: Ctl, cx: &App) -> bool {
        ctl.is_changed(&self.s) && ctl.has_effect(&self.s) && ctl.available(cx)
    }

    /// The changed settings, of one category or all.
    pub(super) fn changed(&self, cat: Option<Cat>, cx: &App) -> Vec<Ctl> {
        DEFS.iter()
            .filter(|d| cat.is_none_or(|c| d.cat == c) && self.differs(d.ctl, cx))
            .map(|d| d.ctl)
            .collect()
    }

    /// How many settings of `cat` differ from their defaults.
    pub(super) fn changed_in(&self, cat: Cat, cx: &App) -> usize {
        match cat {
            Cat::Shortcuts => self.changed_keys(cx).len(),
            _ => self.changed(Some(cat), cx).len(),
        }
    }

    /// How many settings differ from their defaults.
    pub(crate) fn changed_count(&self, cx: &App) -> usize {
        self.changed(None, cx).len() + self.changed_keys(cx).len()
    }

    /// What "Reset" does to the keys of `cmd`.
    pub(super) fn default_keys_text(cmd: Shortcut) -> String {
        let all = locus_core::util::keymap::workspace_defaults();
        let mine = all.iter().rev().filter(|(_, a)| a == cmd.name());
        let keys: Vec<String> = mine
            .map(|(k, _)| crate::shell::keymap::keys_label(k))
            .collect();
        match keys.is_empty() {
            true => t!("set.k_reset_none").into_owned(),
            false => t!("set.reset_to", v = keys.join(" / ")).into_owned(),
        }
    }

    pub(crate) fn shows_changed(&self) -> bool {
        self.changed_view && self.query.trim().is_empty()
    }

    /// Opens the list of changed settings, or goes back to the category.
    pub(crate) fn toggle_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = !self.shows_changed();
        self.show_cat(self.cat, window, cx);
        self.changed_view = open;
    }

    /// Its default, as its control writes it.
    pub(super) fn default_text(&self, ctl: Ctl, cx: &App) -> String {
        // From the settings with only this one reset: a font size follows the interface's.
        let mut s = self.s.clone();
        ctl.copy(&Settings::default(), &mut s);
        match ctl {
            Ctl::FontFamily(p) => Self::font_label(p, &s, cx),
            Ctl::FontSize(p) => format!("{} px", p.size(&s).0),
            Ctl::GitPath | Ctl::McpPort => ctl.value(&s),
            _ => self
                .choices(ctl, &s)
                .into_iter()
                .find(|c| c.on)
                .map_or_else(|| ctl.value(&s), |c| c.label),
        }
    }

    /// Its name in a sentence; the three fonts say whose they are.
    fn full_name(ctl: Ctl) -> String {
        match (ctl, def(ctl)) {
            (Ctl::FontFamily(_) | Ctl::FontSize(_), Some(d)) => {
                format!("{} · {}", t!(d.sec), t!(d.label))
            }
            (_, Some(d)) => t!(d.label).into_owned(),
            _ => String::new(),
        }
    }

    /// Puts `ctls` and the keys of `cmds` back to their defaults and offers to undo it.
    pub(super) fn reset(
        &mut self,
        ctls: Vec<Ctl>,
        cmds: Vec<Shortcut>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::shell::keymap;
        use crate::shell::shortcuts::command_name;
        self.stop_recording(cx);
        let old = self.s.clone();
        let old_keys = match cmds.is_empty() {
            true => None,
            false => {
                let every = cmds.len() == self.changed_keys(cx).len();
                let old = keymap::edit(cx, |f| match every {
                    true => f.reset_all(),
                    false => cmds.iter().for_each(|c| f.reset(c.name())),
                });
                if old.is_none() && ctls.is_empty() {
                    return;
                }
                old
            }
        };
        if !ctls.is_empty() {
            self.put(&ctls, &Settings::default(), window, cx);
        }
        cx.notify();
        let text = match (&ctls[..], &cmds[..]) {
            ([], []) => return,
            ([one], []) => t!("set.reset_one", name = Self::full_name(*one)),
            ([], [one]) => t!("set.reset_one", name = command_name(*one)),
            _ => t!("set.reset_many", n = (ctls.len() + cmds.len()).to_string()),
        }
        .into_owned();
        let me = cx.entity().downgrade();
        crate::shell::toast::show_action(
            text,
            t!("set.undo"),
            move |window, cx| {
                if let Some(keys) = old_keys.as_deref().and_then(|t| KeymapFile::parse(t).ok()) {
                    keymap::edit(cx, |f| *f = keys);
                }
                let _ = me.update(cx, |this, cx| {
                    if !ctls.is_empty() {
                        this.put(&ctls, &old, window, cx);
                    }
                    cx.notify();
                });
            },
            cx,
        );
    }

    /// Everything on the open category, also what is hidden while it has no effect.
    pub(super) fn reset_cat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ctls = self.changed(Some(self.cat), cx);
        let keys = match self.cat {
            Cat::Shortcuts => self.changed_keys(cx),
            _ => Vec::new(),
        };
        self.reset(self.with_children(ctls), keys, window, cx);
    }

    pub(super) fn reset_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ctls = self.changed(None, cx);
        let keys = self.changed_keys(cx);
        self.reset(self.with_children(ctls), keys, window, cx);
    }

    /// `ctls` and the changed settings that would come back into effect with them.
    fn with_children(&self, mut ctls: Vec<Ctl>) -> Vec<Ctl> {
        for d in DEFS {
            if d.ctl.parent().is_some_and(|p| ctls.contains(&p))
                && d.ctl.is_changed(&self.s)
                && !ctls.contains(&d.ctl)
            {
                ctls.push(d.ctl);
            }
        }
        ctls
    }

    /// Gives `ctls` the values they have in `from`.
    fn put(&mut self, ctls: &[Ctl], from: &Settings, window: &mut Window, cx: &mut Context<Self>) {
        crate::settings::update(cx, |s| {
            for c in ctls {
                c.copy(from, s);
            }
        });
        self.s = crate::settings::get(cx).clone();
        if ctls.contains(&Ctl::GitPath) {
            let v = self.s.git_path();
            self.git_path.update(cx, |i, cx| i.set_value(v, window, cx));
        }
        if ctls.contains(&Ctl::McpPort) {
            let v = Ctl::McpPort.value(&self.s);
            self.mcp_port.update(cx, |i, cx| i.set_value(v, window, cx));
        }
        cx.emit(SettingsPageEvent::Changed);
        if ctls.contains(&Ctl::Language) {
            let v = Ctl::Language.value(&self.s);
            if let Some(l) = locus_settings::LANGUAGES.iter().find(|l| **l == v) {
                cx.emit(SettingsPageEvent::Language(l));
            }
        }
        cx.notify();
    }
}
