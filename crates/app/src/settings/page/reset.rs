//! Which settings differ from their defaults, and putting them back (with "Undo").
use super::*;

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

    /// How many settings differ from their defaults.
    pub(crate) fn changed_count(&self, cx: &App) -> usize {
        self.changed(None, cx).len()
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

    /// Puts `ctls` back to their defaults and offers to undo it.
    pub(super) fn reset(&mut self, ctls: Vec<Ctl>, window: &mut Window, cx: &mut Context<Self>) {
        let old = self.s.clone();
        self.put(&ctls, &Settings::default(), window, cx);
        let text = match ctls[..] {
            [] => return,
            [one] => t!("set.reset_one", name = Self::full_name(one)),
            _ => t!("set.reset_many", n = ctls.len().to_string()),
        }
        .into_owned();
        let me = cx.entity().downgrade();
        crate::shell::toast::show_action(
            text,
            t!("set.undo"),
            move |window, cx| {
                let _ = me.update(cx, |this, cx| this.put(&ctls, &old, window, cx));
            },
            cx,
        );
    }

    /// Everything on the open category, also what is hidden while it has no effect.
    pub(super) fn reset_cat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ctls = self.changed(Some(self.cat), cx);
        self.reset(self.with_children(ctls), window, cx);
    }

    pub(super) fn reset_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ctls = self.changed(None, cx);
        self.reset(self.with_children(ctls), window, cx);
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
