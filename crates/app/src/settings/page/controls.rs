use super::*;
use crate::ui::input;

impl SettingsPage {
    fn choice(id: String, label: String, on: bool, f: impl Fn(&mut Settings) + 'static) -> Choice {
        Choice {
            id,
            label,
            on,
            lang: None,
            apply: Rc::new(f),
        }
    }

    /// The [on, off] pair of a switch whose setting stores a plain bool.
    fn on_off(id: &str, on: bool, set: fn(&mut Settings, bool)) -> Vec<Choice> {
        vec![
            Self::choice(
                format!("{id}-on"),
                t!("settings.count_on").into_owned(),
                on,
                move |s| set(s, true),
            ),
            Self::choice(
                format!("{id}-off"),
                t!("settings.count_off").into_owned(),
                !on,
                move |s| set(s, false),
            ),
        ]
    }

    /// What `ctl` can be set to, the one `s` has marked. Empty: it is typed or stepped.
    pub(super) fn choices(&self, ctl: Ctl, s: &Settings) -> Vec<Choice> {
        macro_rules! c {
            ($id:expr, $label:expr, $on:expr, $f:expr) => {
                Self::choice($id, $label, $on, $f)
            };
        }
        match ctl {
            Ctl::Language => {
                let cur = ctl.value(s);
                locus_settings::LANGUAGES
                    .iter()
                    .copied()
                    .map(|code| Choice {
                        id: format!("lang-{code}"),
                        label: {
                            let k = format!("lang.{code}");
                            t!(&k).into_owned()
                        },
                        on: cur == code,
                        lang: Some(code),
                        apply: Rc::new(|_| {}),
                    })
                    .collect()
            }
            Ctl::Theme => {
                let cur = ctl.value(s);
                [
                    ("system", "settings.theme_system"),
                    ("light", "settings.theme_light"),
                    ("dark", "settings.theme_dark"),
                ]
                .into_iter()
                .map(|(v, k)| {
                    c!(
                        format!("theme-{v}"),
                        t!(k).into_owned(),
                        cur == v,
                        move |s: &mut Settings| s.theme = Some(v.into())
                    )
                })
                .collect()
            }
            Ctl::Ligatures => Self::on_off("ligatures", s.editor_ligatures(), |s, on| {
                s.editor_ligatures = Some(on)
            }),
            Ctl::Motion => Self::on_off("motion", !s.reduce_motion, |s, on| s.reduce_motion = !on),
            Ctl::TabsSide => {
                let right = s.tabs_right;
                vec![
                    c!(
                        "side-left".into(),
                        t!("set.tabs_left").into_owned(),
                        !right,
                        |s: &mut Settings| s.tabs_right = false
                    ),
                    c!(
                        "side-right".into(),
                        t!("set.tabs_right").into_owned(),
                        right,
                        |s: &mut Settings| s.tabs_right = true
                    ),
                ]
            }
            Ctl::NewTabPos => {
                let top = s.new_tabs_on_top();
                vec![
                    c!(
                        "newtab-bottom".into(),
                        t!("sp.new_tab_bottom").into_owned(),
                        !top,
                        |s: &mut Settings| s.new_tab_position = None
                    ),
                    c!(
                        "newtab-top".into(),
                        t!("sp.new_tab_top").into_owned(),
                        top,
                        |s: &mut Settings| s.new_tab_position = Some("top".into())
                    ),
                ]
            }
            Ctl::GridStripes => {
                let on = s.grid_stripes();
                vec![
                    c!(
                        "stripes-on".into(),
                        t!("settings.count_on").into_owned(),
                        on,
                        |s: &mut Settings| s.grid_stripes = Some(true)
                    ),
                    c!(
                        "stripes-off".into(),
                        t!("settings.count_off").into_owned(),
                        !on,
                        |s: &mut Settings| s.grid_stripes = Some(false)
                    ),
                ]
            }
            Ctl::Material => {
                let supported = crate::shell::glass::materials();
                let cur = crate::shell::glass::pick(s.material.as_deref(), supported);
                supported
                    .iter()
                    .copied()
                    .map(|v| {
                        let k = match v {
                            "mica" => "settings.mat_mica",
                            "mica_alt" => "settings.mat_mica_alt",
                            "blur" => "settings.mat_blur",
                            _ => "settings.mat_opaque",
                        };
                        c!(
                            format!("mat-{v}"),
                            t!(k).into_owned(),
                            cur == v,
                            move |s: &mut Settings| s.material = Some(v.into())
                        )
                    })
                    .collect()
            }
            Ctl::Translucency => {
                let cur = s.translucency_value();
                locus_settings::TRANSLUCENCY_CHOICES
                    .into_iter()
                    .enumerate()
                    .map(|(i, v)| {
                        c!(
                            format!("tr-{i}"),
                            if i == 0 {
                                t!("t0.tr_default").into_owned()
                            } else {
                                format!("+{}%", (v * 100.0).round())
                            },
                            (cur - v).abs() < 0.01,
                            move |s: &mut Settings| s.translucency = Some(v)
                        )
                    })
                    .collect()
            }
            Ctl::SpaceTint => {
                let cur = s.space_tint();
                TINTS
                    .into_iter()
                    .enumerate()
                    .map(|(i, v)| {
                        c!(
                            format!("st-{i}"),
                            {
                                let k = format!("set.tint_{i}");
                                t!(&k).into_owned()
                            },
                            (cur - v).abs() < 0.01,
                            move |s: &mut Settings| s.space_tint = Some(v)
                        )
                    })
                    .collect()
            }
            Ctl::RowLimit => {
                let cur = s.row_limit.unwrap_or(locus_settings::DEFAULT_ROW_LIMIT);
                [1_000u64, 10_000, 100_000, 1_000_000, 0]
                    .into_iter()
                    .map(|n| {
                        let label = if n == 0 {
                            t!("limit.unlimited").into_owned()
                        } else {
                            locus_core::util::fmt::count(n)
                        };
                        c!(
                            format!("limit-{n}"),
                            label,
                            cur == n,
                            move |s: &mut Settings| s.row_limit = Some(n)
                        )
                    })
                    .collect()
            }
            Ctl::RowsCap => {
                let cur = s.max_rows.unwrap_or(1_000_000);
                [100_000u64, 1_000_000, 5_000_000, 0]
                    .into_iter()
                    .map(|n| {
                        let label = if n == 0 {
                            t!("settings.no_cap").into_owned()
                        } else {
                            locus_core::util::fmt::count(n)
                        };
                        c!(
                            format!("cap-{n}"),
                            label,
                            cur == n,
                            move |s: &mut Settings| s.max_rows = Some(n)
                        )
                    })
                    .collect()
            }
            Ctl::PageIdle => {
                let cur = s.page_idle_minutes.unwrap_or(10);
                [2u64, 10, 30, 60]
                    .into_iter()
                    .map(|m| {
                        c!(
                            format!("idle-{m}"),
                            t!("settings.minutes", n = m.to_string()).into_owned(),
                            cur == m,
                            move |s: &mut Settings| s.page_idle_minutes = Some(m)
                        )
                    })
                    .collect()
            }
            Ctl::UpdateCheck => {
                let on = s.update_check();
                vec![
                    c!(
                        "upd-on".into(),
                        t!("settings.count_on").into_owned(),
                        on,
                        |s: &mut Settings| s.update_check = None
                    ),
                    c!(
                        "upd-off".into(),
                        t!("settings.count_off").into_owned(),
                        !on,
                        |s: &mut Settings| s.update_check = Some(false)
                    ),
                ]
            }
            Ctl::UpdateDownload => {
                let on = s.update_download();
                vec![
                    c!(
                        "upd-dl-on".into(),
                        t!("settings.count_on").into_owned(),
                        on,
                        |s: &mut Settings| s.update_download = None
                    ),
                    c!(
                        "upd-dl-off".into(),
                        t!("settings.count_off").into_owned(),
                        !on,
                        |s: &mut Settings| s.update_download = Some(false)
                    ),
                ]
            }
            // Stored either way: the default depends on the build (on for an RC).
            Ctl::UpdateBeta => {
                let on = s.update_beta(locus_core::update::update::current_is_prerelease());
                vec![
                    c!(
                        "upd-beta-on".into(),
                        t!("settings.count_on").into_owned(),
                        on,
                        |s: &mut Settings| s.update_beta = Some(true)
                    ),
                    c!(
                        "upd-beta-off".into(),
                        t!("settings.count_off").into_owned(),
                        !on,
                        |s: &mut Settings| s.update_beta = Some(false)
                    ),
                ]
            }
            Ctl::ParamEnabled => Self::on_off(
                "pe",
                locus_core::query::params::ParamOpts::from(s).enabled,
                |s, v| s.param_enabled = Some(v),
            ),
            Ctl::ParamColon => Self::on_off(
                "pc",
                locus_core::query::params::ParamOpts::from(s).colon,
                |s, v| s.param_colon = Some(v),
            ),
            Ctl::ParamAt => Self::on_off(
                "pa",
                locus_core::query::params::ParamOpts::from(s).at,
                |s, v| s.param_at = Some(v),
            ),
            Ctl::ParamDollar => Self::on_off(
                "pd",
                locus_core::query::params::ParamOpts::from(s).dollar,
                |s, v| s.param_dollar = Some(v),
            ),
            Ctl::ParamAnon => Self::on_off(
                "pq",
                locus_core::query::params::ParamOpts::from(s).anon,
                |s, v| s.param_anon = Some(v),
            ),
            Ctl::Count => {
                let nc = s.no_count;
                vec![
                    c!(
                        "count-on".into(),
                        t!("settings.count_on").into_owned(),
                        !nc,
                        |s: &mut Settings| s.no_count = false
                    ),
                    c!(
                        "count-off".into(),
                        t!("settings.count_off").into_owned(),
                        nc,
                        |s: &mut Settings| s.no_count = true
                    ),
                ]
            }
            Ctl::AutoPlan => {
                let off = s.no_auto_plan;
                vec![
                    c!(
                        "plan-on".into(),
                        t!("settings.count_on").into_owned(),
                        !off,
                        |s: &mut Settings| s.no_auto_plan = false
                    ),
                    c!(
                        "plan-off".into(),
                        t!("settings.count_off").into_owned(),
                        off,
                        |s: &mut Settings| s.no_auto_plan = true
                    ),
                ]
            }
            Ctl::ConfirmNonprod => {
                let cn = s.confirm_nonprod();
                vec![
                    c!(
                        "cn-on".into(),
                        t!("prod.on").into_owned(),
                        cn,
                        |s: &mut Settings| s.confirm_nonprod_writes = Some(true)
                    ),
                    c!(
                        "cn-off".into(),
                        t!("prod.off").into_owned(),
                        !cn,
                        |s: &mut Settings| s.confirm_nonprod_writes = Some(false)
                    ),
                ]
            }
            Ctl::ProdManualTx => {
                let on = s.prod_manual_tx();
                vec![
                    c!(
                        "pmt-on".into(),
                        t!("prod.on").into_owned(),
                        on,
                        |s: &mut Settings| s.prod_manual_tx = Some(true)
                    ),
                    c!(
                        "pmt-off".into(),
                        t!("prod.off").into_owned(),
                        !on,
                        |s: &mut Settings| s.prod_manual_tx = Some(false)
                    ),
                ]
            }
            Ctl::TxIdle => {
                let cur = s.tx_idle_minutes.unwrap_or(10);
                [0u64, 5, 10, 30]
                    .into_iter()
                    .map(|m| {
                        let label = if m == 0 {
                            t!("txn.idle_never").into_owned()
                        } else {
                            t!("settings.minutes", n = m.to_string()).into_owned()
                        };
                        c!(
                            format!("txidle-{m}"),
                            label,
                            cur == m,
                            move |s: &mut Settings| s.tx_idle_minutes = Some(m)
                        )
                    })
                    .collect()
            }
            Ctl::FormatCase => {
                let up = locus_core::config_adapter::format_options(s).uppercase_keywords;
                vec![
                    c!(
                        "fmt-upper".into(),
                        t!("format.upper").into_owned(),
                        up,
                        |s: &mut Settings| s.format_uppercase = Some(true)
                    ),
                    c!(
                        "fmt-asis".into(),
                        t!("format.as_typed").into_owned(),
                        !up,
                        |s: &mut Settings| s.format_uppercase = Some(false)
                    ),
                ]
            }
            Ctl::GitPath | Ctl::McpPort | Ctl::FontFamily(_) | Ctl::FontSize(_) | Ctl::Toolbar => {
                Vec::new()
            }
            Ctl::Mcp => Self::on_off("mcp", s.mcp_enabled, |s, on| s.mcp_enabled = on),
            Ctl::GitPull => {
                let cur = s.git_pull();
                [
                    ("ff-only", "git.pull_ff"),
                    ("rebase", "git.pull_rebase"),
                    ("merge", "git.pull_merge"),
                ]
                .into_iter()
                .map(|(v, k)| {
                    c!(
                        format!("gitpull-{v}"),
                        t!(k).into_owned(),
                        cur == v,
                        move |s: &mut Settings| s.git_mut().pull = Some(v.into())
                    )
                })
                .collect()
            }
            Ctl::GitAutoFetch => {
                let cur = s.git_auto_fetch_minutes();
                [0u64, 5, 15, 30]
                    .into_iter()
                    .map(|m| {
                        let label = if m == 0 {
                            t!("git.fetch_off").into_owned()
                        } else {
                            t!("settings.minutes", n = m.to_string()).into_owned()
                        };
                        c!(
                            format!("gitfetch-{m}"),
                            label,
                            cur == m,
                            move |s: &mut Settings| s.git_mut().auto_fetch_minutes = Some(m)
                        )
                    })
                    .collect()
            }
            Ctl::GitSecretScan => {
                let on = s.git_secret_scan();
                vec![
                    c!(
                        "gitscan-on".into(),
                        t!("prod.on").into_owned(),
                        on,
                        |s: &mut Settings| s.git_mut().secret_scan = Some(true)
                    ),
                    c!(
                        "gitscan-off".into(),
                        t!("prod.off").into_owned(),
                        !on,
                        |s: &mut Settings| s.git_mut().secret_scan = Some(false)
                    ),
                ]
            }
            Ctl::FormatIndent => {
                let n = locus_core::config_adapter::format_options(s).indent;
                vec![
                    c!("fmt-i2".into(), "2".into(), n == 2, |s: &mut Settings| s
                        .format_indent =
                        Some(2)),
                    c!("fmt-i4".into(), "4".into(), n == 4, |s: &mut Settings| s
                        .format_indent =
                        Some(4)),
                ]
            }
        }
    }

    pub(super) fn cat_name(c: Cat) -> String {
        let k = CATS.iter().find(|x| x.0 == c).map(|x| x.1).unwrap_or("");
        t!(k).into_owned()
    }

    /// Re-reads the settings after a change made elsewhere on the page.
    pub(crate) fn reload_settings(&mut self, cx: &App) {
        self.s = crate::settings::get(cx).clone();
    }

    /// Saves a change and applies it.
    pub(super) fn change(&mut self, f: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        crate::settings::update(cx, f);
        self.s = crate::settings::get(cx).clone();
        cx.emit(SettingsPageEvent::Changed);
        cx.notify();
    }

    /// What sets `ctl`, beside its text ([`Ctl::is_picture`] ones go below it).
    fn control(&self, ctl: Ctl, cx: &mut Context<Self>) -> AnyElement {
        match ctl {
            Ctl::GitPath => {
                return div()
                    .w(px(200.))
                    .child(input::field(&self.git_path))
                    .into_any_element();
            }
            Ctl::McpPort => return self.mcp_port_field(cx),
            Ctl::FontFamily(p) => return self.font_button(p, cx),
            Ctl::FontSize(p) => return self.size_stepper(p, cx),
            _ if ctl.is_toggle() => return self.switch(ctl, cx),
            _ => {}
        }
        let mut items = Vec::new();
        for ch in self.choices(ctl, &self.s) {
            let (apply, lang) = (ch.apply.clone(), ch.lang);
            let l = cx.listener(move |this, _: &ClickEvent, _, cx| match lang {
                Some(l) => {
                    cx.emit(SettingsPageEvent::Language(l));
                    cx.notify();
                }
                None => this.change(|s| apply(s), cx),
            });
            items.push(SegItem::new(
                ch.id,
                ch.label,
                ch.on,
                Rc::new(move |e, w, cx| l(e, w, cx)),
            ));
        }
        seg(items, cx)
    }

    /// An on/off setting as a switch: `choices` gives [on, off], in that order.
    fn switch(&self, ctl: Ctl, cx: &mut Context<Self>) -> AnyElement {
        let mut ch = self.choices(ctl, &self.s).into_iter();
        let (Some(on), Some(off)) = (ch.next(), ch.next()) else {
            return div().into_any_element();
        };
        let (set_on, set_off) = (on.apply, off.apply);
        let me = cx.entity().downgrade();
        toggle::switch(SharedString::from(format!("sw-{ctl:?}")))
            .checked(on.on)
            .on_change(move |next, _, cx| {
                let apply = if *next { &set_on } else { &set_off }.clone();
                let _ = me.update(cx, |this, cx| this.change(|s| apply(s), cx));
            })
            .into_any_element()
    }

    /// The row of one setting.
    pub(super) fn setting(&self, d: &Def, show: Show, cx: &mut Context<Self>) -> AnyElement {
        let text = |k: &'static str| match k {
            "" => String::new(),
            _ => t!(k).into_owned(),
        };
        let ctl = d.ctl;
        let page = show == Show::Page;
        let why = (!ctl.has_effect(&self.s)).then(|| match ctl.parent().and_then(def) {
            Some(p) if p.ctl != Ctl::Material => t!("set.needs", name = t!(p.label)).into_owned(),
            _ => t!("set.needs_glass").into_owned(),
        });
        let mut row = Row::new(format!("set-{ctl:?}"), text(d.label))
            .desc(text(d.desc))
            .more(text(d.more))
            .ctl(ctl)
            .child(page && ctl.parent().is_some())
            .why(why)
            .notes(self.notes_of(ctl, cx));
        row = if ctl == Ctl::Toolbar {
            row.below(self.tools_editor(cx))
        } else if ctl.is_picture() {
            row.below(self.cards(ctl, cx))
        } else {
            row.control(self.control(ctl, cx))
        };
        if ctl == Ctl::GridStripes && page {
            row = row.below(self.stripes_preview(cx));
        }
        self.draw(row, cx)
    }

    /// Why the window does not look the way `ctl` says, if so.
    fn notes_of(&self, ctl: Ctl, cx: &App) -> Option<String> {
        use locus_core::workspace::space_theme::Appearance;
        match ctl {
            Ctl::Theme => {
                let host = self.host.as_ref()?.upgrade()?;
                let space = host.read(cx).space();
                let key = match space.theme.appearance {
                    Appearance::Light => "set.pin_light",
                    Appearance::Dark => "set.pin_dark",
                    _ => return None,
                };
                Some(t!(key, space = space.name.clone()).into_owned())
            }
            Ctl::Material => (ctl.value(&self.s) != "opaque"
                && !crate::shell::glass::transparency_on())
            .then(|| t!("set.glass_off").into_owned()),
            Ctl::FontFamily(p) => self.missing_font(p, cx),
            _ => None,
        }
    }

    /// Whether the search finds `d`: by its texts, those of its choices, its section and
    /// its category.
    fn matches(&self, d: &Def, q: &str) -> bool {
        let mut hay = format!("{} {}", d.words, Self::cat_name(d.cat));
        let keys = [d.label, d.desc, d.more, d.sec];
        let choices = if d.ctl.is_toggle() {
            // "On" and "Off" would find every switch.
            Vec::new()
        } else {
            self.choices(d.ctl, &self.s)
        };
        for text in keys
            .into_iter()
            .filter(|k| !k.is_empty())
            .map(|k| t!(k).into_owned())
            .chain(choices.into_iter().map(|c| c.label))
        {
            hay.push(' ');
            hay.push_str(&text);
        }
        matches_query(&hay, q)
    }

    /// The settings of `cat` that `show` lists, a section per title.
    pub(super) fn setting_sections(
        &self,
        cat: Cat,
        show: Show,
        cx: &mut Context<Self>,
    ) -> Vec<(&'static str, Section)> {
        let mut out: Vec<(&'static str, Section)> = Vec::new();
        for d in DEFS.iter().filter(|d| d.cat == cat) {
            let listed = d.ctl.available(cx)
                && match show {
                    Show::Page => d.ctl.has_effect(&self.s),
                    Show::Search(q) => self.matches(d, q),
                    Show::Changed => self.differs(d.ctl, cx),
                };
            if !listed {
                continue;
            }
            #[cfg(test)]
            match d.ctl {
                Ctl::UpdateDownload => self.shown.borrow_mut().push("row-auto-download"),
                Ctl::UpdateBeta => self.shown.borrow_mut().push("row-beta"),
                _ => {}
            }
            let row = self.setting(d, show, cx);
            match out.last_mut() {
                Some((sec, s)) if *sec == d.sec => s.rows.push(row),
                _ => {
                    let title = match d.sec {
                        "" => String::new(),
                        k => t!(k).into_owned(),
                    };
                    let mut s = Section::new(title);
                    if d.sec == "set.s_paging" {
                        s.note = t!("set.s_paging_d").into_owned();
                    }
                    s.rows.push(row);
                    out.push((d.sec, s));
                }
            }
        }
        if show == Show::Page {
            self.add_previews(cat, &mut out, cx);
        }
        out
    }

    /// [`Self::setting_sections`] of a category that adds rows of its own.
    pub(crate) fn setting_rows(
        &self,
        cat: Cat,
        show: Show,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        self.setting_sections(cat, show, cx)
            .into_iter()
            .flat_map(|(_, s)| s.rows)
            .collect()
    }

    /// What the settings of a section come to, as its last row.
    fn add_previews(
        &self,
        cat: Cat,
        out: &mut Vec<(&'static str, Section)>,
        cx: &mut Context<Self>,
    ) {
        let framed = |el: AnyElement| div().p(px(S6)).child(el).into_any_element();
        for (sec, s) in out.iter_mut() {
            let el = match *sec {
                "set.s_format" => self.format_preview(cx),
                "set.s_params" => self.param_preview(cx),
                "font.editor_name" => self.preview(fonts::Place::Editor, cx),
                "font.grid_name" => self.preview(fonts::Place::Grid, cx),
                "font.ui_name" => self.preview(fonts::Place::Ui, cx),
                _ => continue,
            };
            s.rows.push(framed(el));
        }
        if cat == Cat::Production {
            let mut s = Section::new(t!("set.s_guard"));
            s.rows.push(self.guard_table(cx));
            out.push(("set.s_guard", s));
        }
    }
}
