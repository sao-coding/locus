//! Spaces: switch, create, delete, rename (tab and Space), Space menu.
use super::*;

impl Locus {
    // ---- spaces -----------------------------------------------------------

    pub(crate) fn switch_space(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i != self.active_space {
            let dir = if i > self.active_space { 1.0 } else { -1.0 };
            self.bump_anim(dir);
            // Not there while a Space is being deleted.
            if let Some(s) = self.spaces.get(self.active_space) {
                let id = s.id.clone();
                self.left_spaces.retain(|s| *s != id);
                self.left_spaces.insert(0, id);
            }
        }
        self.active_space = i;
        self.renaming = None;
        self.sync_git(cx);
        self.focus_editor(window, cx);
        self.schedule_save(cx);
        cx.notify();
    }

    /// The Spaces to go to, the one used last first; those not visited since the start follow
    /// in their order, and the active one is last.
    pub(crate) fn spaces_by_use(&self) -> Vec<usize> {
        let used = self
            .left_spaces
            .iter()
            .filter_map(|id| self.spaces.iter().position(|s| s.id == *id));
        let mut out: Vec<usize> = Vec::new();
        for i in used.chain(0..self.spaces.len()) {
            if i != self.active_space && !out.contains(&i) {
                out.push(i);
            }
        }
        out.push(self.active_space);
        out
    }

    /// Adds a Space (one blank tab) without switching to it; returns its index.
    pub(crate) fn push_space(&mut self, window: &mut Window, cx: &mut Context<Self>) -> usize {
        let n = self.spaces.len();
        let data = self.blank_tab(None, cx);
        let tab = self.make_tab(&data, window, cx);
        self.spaces.push(Space {
            id: locus_core::connection::store::new_id(),
            name: t!("space.new_name", n = (n + 1).to_string()).into_owned(),
            color: n % SPACE_HUES.len(),
            icon: None,
            theme: locus_core::workspace::space_theme::SpaceTheme::of(
                n % SPACE_HUES.len(),
                None,
                None,
            ),
            connections: Vec::new(),
            tabs: vec![tab],
            layout: Layout::Tab(data.id),
            groups: Groups::default(),
            focused: 0,
            view: SidebarView::Tabs,
            folder: None,
            seen_front: None,
        });
        n
    }

    pub(crate) fn new_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.push_space(window, cx);
        self.switch_space(n, window, cx);
        // v3: no Space header in the sidebar; name it in the Space popover.
        let at = window.mouse_position();
        self.open_space_popover(n, at, window, cx);
    }

    pub(crate) fn delete_space(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.spaces.len() < 2 {
            return;
        }
        let s = self.spaces.remove(i);
        for t in &s.tabs {
            t.update(cx, |t, cx| t.cancel(cx));
        }
        let ids: Vec<String> = s.tabs.iter().map(|t| t.read(cx).id.clone()).collect();
        self.tab_subs.retain(|(t, _)| !ids.contains(t));
        drop(s);
        self.active_space = self.active_space.min(self.spaces.len() - 1);
        self.switch_space(self.active_space, window, cx);
    }

    pub(crate) fn start_rename(
        &mut self,
        what: Rename,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = match &what {
            Rename::Tab(id) => self
                .space()
                .tab(id, cx)
                .map(|t| t.read(cx).display_title(cx))
                .unwrap_or_default(),
        };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(current));
        let sub = cx.subscribe_in(
            &input,
            window,
            |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } | InputEvent::Blur => this.commit_rename(window, cx),
                _ => {}
            },
        );
        input.update(cx, |s, cx| s.focus(window, cx));
        self.renaming = Some((what, input, sub));
        cx.notify();
    }

    pub(crate) fn commit_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((what, input, _)) = self.renaming.take() else {
            return;
        };
        let v = input.read(cx).value().trim().to_string();
        match what {
            Rename::Tab(id) => {
                if let Some(t) = self.space().tab(&id, cx) {
                    t.update(cx, |t, cx| {
                        t.title = (!v.is_empty()).then_some(v);
                        cx.notify();
                    });
                }
            }
        }
        self.focus_editor(window, cx);
        self.schedule_save(cx);
        cx.notify();
    }

    pub(crate) fn confirm_delete_space(
        &mut self,
        i: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self.spaces[i].name.clone();
        let me = cx.entity().downgrade();
        window.open_pop_dialog(cx, move |dialog, _, _| {
            let me = me.clone();
            dialog
                .title(t!("space.delete_title", name = name.clone()).to_string())
                .w(px(scale::W_DLG_S))
                .child(
                    v_flex()
                        .gap_3()
                        .child(
                            div()
                                .text_size(crate::shell::scale::text_rem(
                                    crate::shell::scale::TX_SM,
                                ))
                                .whitespace_normal()
                                .child(t!("space.delete_body").to_string()),
                        )
                        .child(
                            h_flex()
                                .gap(px(scale::S4))
                                .items_center()
                                .child(div().flex_1())
                                .child(
                                    btn::secondary("delete-space-cancel")
                                        .label(t!("common.cancel").to_string())
                                        .on_click(|_, window, cx| window.close_dialog(cx)),
                                )
                                .child(
                                    btn::danger("delete-space-confirm")
                                        .icon(trash_icon())
                                        .label(t!("space.delete").to_string())
                                        .on_click(move |_, window, cx| {
                                            window.close_dialog(cx);
                                            let _ = me.update(cx, |this, cx| {
                                                this.delete_space(i, window, cx)
                                            });
                                        }),
                                ),
                        ),
                )
        });
    }
}
