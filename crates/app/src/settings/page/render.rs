use super::*;
use crate::ui::input;
use crate::ui::menu::{DropdownMenu as _, new as menu_item};

impl Render for SettingsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = crate::shell::theme::tokens(cx);
        let q = self.query.trim().to_string();
        let show = if !q.is_empty() {
            Show::Search(&q)
        } else if self.changed_view {
            Show::Changed
        } else {
            Show::Page
        };
        let mut sections: Vec<AnyElement> = Vec::new();
        let mut count = 0usize;
        for (cat, ..) in CATS {
            if show == Show::Page && *cat != self.cat {
                continue;
            }
            for (n, s) in self.sections(*cat, show, cx).into_iter().enumerate() {
                count += s.len();
                sections.push(self.draw_section(*cat, n, s, show != Show::Page, cx));
            }
        }
        if sections.is_empty() {
            let text = match show {
                Show::Changed => t!("set.changed_none"),
                _ => t!("sp.no_match", q = q.clone()),
            };
            sections.push(
                div()
                    .py(px(S6))
                    .text_color(t.tx3)
                    .child(text.into_owned())
                    .into_any_element(),
            );
        }
        let head = self.render_head(show, count, cx);
        let (z, w) = (zoom(cx), self.width.get());
        let tiny = w < PAGE_TINY_W * z;
        let narrow = w < PAGE_NARROW_W * z;
        let side = px(if narrow { S6 } else { S8 });
        let search = input::search(&self.search)
            .id("settings-search")
            .cleanable(true);
        let content = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                div()
                    .id("settings-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px(side)
                    .pt(px(S6))
                    .pb(px(S8))
                    .child(
                        v_flex()
                            .id("settings-content")
                            .w_full()
                            .max_w(px(720.))
                            .mx_auto()
                            .gap(px(S7))
                            .child(head)
                            .children(sections)
                            .test_support(),
                    ),
            )
            .vertical_scrollbar(&self.scroll);
        let page = div()
            .id("settings-page")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .child(self.width_probe(cx));
        if tiny {
            page.flex_col()
                .child(
                    h_flex()
                        .flex_none()
                        .gap(px(S4))
                        .px(side)
                        .py(px(S5))
                        .border_b_1()
                        .border_color(t.ln)
                        .child(self.render_menu(show, cx))
                        .child(div().flex_1().min_w_0().child(search)),
                )
                .child(content)
        } else {
            page.child(
                v_flex()
                    .id("settings-nav")
                    .flex_none()
                    .w(px(if narrow { 152. } else { 204. } * z))
                    .h_full()
                    .border_r_1()
                    .border_color(t.ln)
                    .child(div().px(px(S4)).pt(px(S5)).pb(px(S2)).child(search))
                    .child(self.render_nav(show, cx))
                    .test_support(),
            )
            .child(content.h_full())
        }
    }
}

impl SettingsPage {
    /// Measures the page; renders again only when it changes between its three layouts.
    fn width_probe(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (probe, me, z) = (self.width.clone(), cx.entity_id(), zoom(cx));
        let steps = move |w: f32| (w < PAGE_TINY_W * z, w < PAGE_NARROW_W * z);
        canvas(
            move |bounds, window, cx| {
                let w = f32::from(bounds.size.width);
                if steps(probe.replace(w)) != steps(w) {
                    // A notify while drawing is lost.
                    window.defer(cx, move |_, cx| cx.notify(me));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// The sections of one category that `show` lists.
    pub(super) fn sections(&self, cat: Cat, show: Show, cx: &mut Context<Self>) -> Vec<Section> {
        match cat {
            Cat::Shortcuts => self.shortcut_sections(show, cx),
            Cat::Spaces => self.spaces_sections(show, cx),
            Cat::Connections => self.conns_sections(show, cx),
            Cat::Mcp => self.mcp_sections(show, cx),
            Cat::About => self.about_sections(show, cx),
            _ => {
                let all = self.setting_sections(cat, show, cx);
                all.into_iter().map(|(_, s)| s).collect()
            }
        }
    }

    /// Every key binding, read only.
    fn shortcut_sections(&self, show: Show, cx: &mut Context<Self>) -> Vec<Section> {
        let t = crate::shell::theme::tokens(cx);
        let cat = Self::cat_name(Cat::Shortcuts);
        let mut out = Vec::new();
        for (group, keys) in crate::shell::shortcuts::listing(cx) {
            let title = t!(group).into_owned();
            let mut s = Section::new(title.clone());
            for (i, (label, keys)) in keys.into_iter().enumerate() {
                if !show.has(&format!("{label} {keys} {title} {cat}")) {
                    continue;
                }
                let chip = div()
                    .px(px(S4))
                    .py(px(S1))
                    .rounded(px(R_SM))
                    .bg(t.hv)
                    .font_family(crate::shell::theme::ui_mono(cx))
                    .text_size(text_rem(TX_MONO))
                    .text_color(t.tx2)
                    .child(keys);
                let row = Row::new(format!("key-{group}-{i}"), label)
                    .tight()
                    .control(chip);
                s.rows.push(self.draw(row, cx));
            }
            if !s.rows.is_empty() {
                out.push(s);
            }
        }
        out
    }

    /// Title of the page with how many settings are changed on it, or were found.
    fn render_head(&self, show: Show, count: usize, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let changed = match show {
            Show::Page => self.changed(Some(self.cat), cx).len(),
            _ => 0,
        };
        let (title, info) = match show {
            Show::Page => (
                Self::cat_name(self.cat),
                (changed > 0).then(|| t!("set.changed_n", n = changed.to_string()).into_owned()),
            ),
            Show::Search(_) => (t!("set.results").into_owned(), Some(count.to_string())),
            Show::Changed => (
                t!("set.changed_title").into_owned(),
                (count > 0).then(|| count.to_string()),
            ),
        };
        let undo = || crate::shell::icons::icon("undo");
        let button = match show {
            Show::Page if changed > 0 => Some(
                btn::ghost("reset-page")
                    .icon(undo())
                    .label(t!("set.reset_page").into_owned())
                    .on_click(cx.listener(|this, _, window, cx| this.reset_cat(window, cx))),
            ),
            Show::Changed if count > 0 => Some(
                btn::secondary("reset-all")
                    .icon(undo())
                    .label(t!("set.reset_all").into_owned())
                    .on_click(cx.listener(|this, _, window, cx| this.reset_all(window, cx))),
            ),
            _ => None,
        };
        let note = (show == Show::Page && self.cat == Cat::Shortcuts)
            .then(|| t!("set.k_note").into_owned());
        let info = info.map(|i| {
            div()
                .id("settings-count")
                .text_size(text_rem(TX_SM))
                .text_color(t.tx3)
                .child(i)
                .test_support()
        });
        v_flex()
            .gap(px(S1))
            .child(
                h_flex()
                    .id("settings-head")
                    .min_h(px(H_CONTROL))
                    .gap(px(S4))
                    .items_center()
                    .flex_wrap()
                    .child(
                        div()
                            .flex_none()
                            .text_size(text_rem(TX_LG))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.tx1)
                            .child(title),
                    )
                    // Found or listed: after the title. Changed on this page: beside "Reset".
                    .map(|d| match show {
                        Show::Page => d.child(div().flex_1()).children(info),
                        _ => d.children(info).child(div().flex_1()),
                    })
                    .children(button)
                    .test_support(),
            )
            .children(note.map(|n| div().text_size(text_rem(TX_SM)).text_color(t.tx3).child(n)))
            .into_any_element()
    }

    /// About › Updates: what the check knows and the next step. A newer release is downloaded
    /// and installed by Locus (installer, portable zip, single exe) or offers the command
    /// (Scoop owns its copy). The buttons are [`update_buttons`], in that order.
    pub(super) fn update_row(
        &self,
        u: &Entity<crate::update::Updates>,
        label: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use crate::update::Offer;
        let ur = u.read(cx);
        let checking = ur.status == crate::update::Status::Checking;
        let url = ur.available().map(|r| r.url.clone()).unwrap_or_default();
        let hinted = ur.available().is_some_and(|r| ur.state.should_hint(r));
        let offer = ur.offer();
        let mut desc = ur.summary();
        let mut ctl = h_flex().gap(px(S3)).items_center();
        let buttons = update_buttons(offer, hinted);
        #[cfg(test)]
        self.shown.borrow_mut().extend(buttons.iter().copied());
        for id in buttons {
            let u = u.clone();
            ctl = match (id, offer) {
                (UPD_COPY, Offer::Command(c)) => {
                    desc = format!("{desc} {}", t!("upd.by_command"));
                    let t = crate::shell::theme::tokens(cx);
                    ctl.child(
                        div()
                            .px(px(S4))
                            .py(px(S1))
                            .rounded(px(R_SM))
                            .bg(t.hv)
                            .font_family(crate::shell::theme::ui_mono(cx))
                            .text_size(text_rem(TX_MONO))
                            .text_color(t.tx2)
                            .child(c),
                    )
                    .child(
                        btn::secondary(UPD_COPY)
                            .label(t!("upd.copy").into_owned())
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(c.into()));
                                crate::shell::toast::show(t!("upd.copied").into_owned(), cx);
                            }),
                    )
                }
                (UPD_RESTART, _) => ctl.child(
                    btn::primary(UPD_RESTART)
                        .label(t!("upd.restart").into_owned())
                        .on_click(
                            cx.listener(|_, _, _, cx| cx.emit(SettingsPageEvent::RestartToUpdate)),
                        ),
                ),
                (UPD_GET, Offer::Download { retry }) => {
                    let label = if retry {
                        t!("upd.retry")
                    } else {
                        t!("upd.download_update")
                    };
                    ctl.child(
                        btn::primary(UPD_GET)
                            .label(label.into_owned())
                            .on_click(move |_, _, cx| u.update(cx, |u, cx| u.download(true, cx))),
                    )
                }
                // The release page: notes, and the files for doing it by hand (the main
                // action for an unsigned release).
                (UPD_OPEN, _) => {
                    let url = url.clone();
                    let open = if offer == Offer::ByHand {
                        btn::primary(UPD_OPEN)
                    } else {
                        btn::ghost(UPD_OPEN)
                    }
                    .label(t!("upd.release_page").into_owned())
                    .on_click(move |_, _, cx| cx.open_url(&url));
                    ctl.child(open)
                }
                (UPD_DISMISS, _) => ctl.child(
                    btn::ghost(UPD_DISMISS)
                        .label(t!("upd.dismiss").into_owned())
                        .on_click(move |_, _, cx| u.update(cx, |u, cx| u.dismiss(cx))),
                ),
                _ => ctl.child(
                    btn::secondary(UPD_CHECK)
                        .label(t!("upd.check_now").into_owned())
                        .disabled(checking)
                        .on_click(move |_, _, cx| u.update(cx, |u, cx| u.check(true, cx))),
                ),
            };
        }
        self.draw(Row::new("upd-row", label).desc(desc).control(ctl), cx)
    }

    /// Category list on the left, in groups, with the number of changed settings of each.
    fn render_nav(&self, show: Show, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = crate::shell::theme::tokens(cx);
        let mut nav = v_flex()
            .id("settings-cats")
            .role(Role::TabList)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(S4))
            .pb(px(S5));
        let mut group = "";
        for (cat, key, icon, g) in CATS {
            if *g != group {
                group = g;
                nav = nav.child(
                    div()
                        .flex_none()
                        .px(px(S4))
                        .pt(px(S5))
                        .pb(px(S2))
                        .text_size(text_rem(TX_XS))
                        .text_color(t.tx3)
                        .children((!g.is_empty()).then(|| t!(*g).into_owned())),
                );
            }
            let cat = *cat;
            let on = show == Show::Page && cat == self.cat;
            let changed = self.changed(Some(cat), cx).len();
            nav = nav.child(
                h_flex()
                    .id(SharedString::from(format!("cat-{cat:?}")))
                    .role(Role::Tab)
                    .aria_selected(on)
                    .flex_none()
                    .h(px(H_ROW))
                    .px(px(S4))
                    .gap(px(S4))
                    .items_center()
                    .rounded(px(R_MD))
                    .cursor_pointer()
                    .text_color(if on { t.tx1 } else { t.tx2 })
                    .when(on, |r| r.bg(t.on))
                    .when(!on, |r| r.hover(|r| r.bg(t.hv)))
                    .child(
                        crate::shell::icons::icon(icon)
                            .flex_none()
                            .size(px(14.))
                            .text_color(t.tx3),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(t!(*key).into_owned()),
                    )
                    .children((changed > 0).then(|| {
                        div()
                            .flex_none()
                            .text_size(text_rem(TX_SM))
                            .text_color(t.acc_text)
                            .child(changed.to_string())
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.show_cat(cat, window, cx);
                    }))
                    .test_support(),
            );
        }
        nav
    }

    /// The category list as a menu, for a page too narrow for a list beside it.
    fn render_menu(&self, show: Show, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let me = cx.entity().downgrade();
        let cur = (show == Show::Page).then_some(self.cat);
        let counts: Vec<usize> = CATS
            .iter()
            .map(|c| self.changed(Some(c.0), cx).len())
            .collect();
        btn::secondary("settings-cat-menu")
            .label(Self::cat_name(self.cat))
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                let mut group = CATS[0].3;
                for ((cat, key, icon, g), n) in CATS.iter().zip(&counts) {
                    if *g != group {
                        group = g;
                        menu = menu.separator();
                    }
                    let (me, cat) = (me.clone(), *cat);
                    menu = menu.item(
                        menu_item(t!(*key))
                            .icon(crate::shell::icons::icon(icon))
                            .meta((*n > 0).then(|| n.to_string()))
                            .checked(cur == Some(cat))
                            .on_click(move |_, window, cx| {
                                let _ = me.update(cx, |p, cx| p.show_cat(cat, window, cx));
                            }),
                    );
                }
                menu
            })
    }
}

const UPD_COPY: &str = "upd-copy";
const UPD_RESTART: &str = "upd-restart";
const UPD_GET: &str = "upd-get";
const UPD_OPEN: &str = "upd-open";
const UPD_DISMISS: &str = "upd-dismiss";
const UPD_CHECK: &str = "upd-check";

/// The buttons About › Updates shows, in order, for `offer`; `hinted`: the status bar points
/// at this release, so it can be dismissed. "Check now" is always last.
///
/// - Scoop: the command and "Copy".
/// - Installer, portable zip, single exe: "Download and update" / "Retry", or "Restart and
///   update" once it is ready (nothing while it downloads); then the release page, the main
///   action when the release is unsigned.
pub(super) fn update_buttons(offer: crate::update::Offer, hinted: bool) -> Vec<&'static str> {
    use crate::update::Offer;
    let mut b = match offer {
        Offer::Nothing => return vec![UPD_CHECK],
        Offer::Command(_) => vec![UPD_COPY],
        Offer::Restart => vec![UPD_RESTART, UPD_OPEN],
        Offer::Download { .. } => vec![UPD_GET, UPD_OPEN],
        Offer::Downloading | Offer::ByHand => vec![UPD_OPEN],
    };
    if hinted {
        b.push(UPD_DISMISS);
    }
    b.push(UPD_CHECK);
    b
}
