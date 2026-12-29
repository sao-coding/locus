//! The dialog around both steps: its header, its footer and its constant size.

use super::*;
use crate::shell::windows::frame;
use crate::ui::{btn, motion};
use gpui_kit::base::ObservedElement;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;

/// How far a step comes from the side.
const STEP_TRAVEL: f32 = 24.;
/// What a dialog leaves free above and below itself, with its border.
const DIALOG_ROOM: f32 = 48.;
/// The height of both steps; a lower window shrinks it and the middle scrolls.
pub(super) const DIALOG_H: f32 = 560.;

/// Around buttons and checkboxes: Enter presses the focused one instead of saving.
pub(super) fn enter_presses() -> Div {
    div().key_context("ConnKey")
}

/// A row or tile of the dialog that Tab reaches and Enter or Space presses.
pub(super) fn pressable(
    id: impl Into<ElementId>,
    window: &mut Window,
    cx: &mut App,
) -> ObservedElement<Stateful<Div>> {
    let id = id.into();
    let focus = window
        .use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle().tab_stop(true))
        .read(cx)
        .clone();
    let ring = crate::shell::theme::tokens(cx).focus;
    // Observed before `track_focus`, so that the tests can ask what has the focus.
    div()
        .id(id)
        .test_support()
        .flex()
        .items_center()
        .rounded(px(R_CONTROL))
        .border_1()
        .border_color(gpui_kit::transparent_black())
        .cursor_pointer()
        .key_context("ConnKey")
        .track_focus(&focus)
        .focus_visible(move |s| s.border_color(ring))
        // A click leaves the focus where it was.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}

impl Render for ConnForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let room = frame(window).size.height - px(DIALOG_ROOM);
        let form = v_flex()
            .id("conn-form")
            .key_context("ConnForm")
            .on_action(cx.listener(|this, _: &SaveConnection, _, cx| {
                if this.step == Step::Fields {
                    this.save(cx);
                }
            }))
            .w_full()
            // The same in both steps, so that nothing moves between them.
            .h(room.min(px(DIALOG_H)).max(px(200.)))
            .child(self.render_header(cx));
        // 0 = step 1, 1 = step 2, between them while one slides to the other.
        let fields = self.step == Step::Fields;
        let v = motion::progress("conn-step", fields, motion::NORMAL, window, cx);
        // The step switched to is drawn from the first frame on: it has the focus.
        let form = if !fields && v <= 0.0 {
            form.children(self.render_choose(window, cx))
        } else if fields && v >= 1.0 {
            form.children(self.render_fields(window, cx))
        } else {
            // Step 2 comes from the right and leaves to it, step 1 the other side.
            let layer = |x: f32, opacity: f32| {
                v_flex()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .w_full()
                    .left(px(x))
                    .opacity(opacity)
            };
            let choose = layer(-STEP_TRAVEL * v, 1.0 - v).children(self.render_choose(window, cx));
            let filled = layer(STEP_TRAVEL * (1.0 - v), v).children(self.render_fields(window, cx));
            let (leaving, coming) = if fields {
                (choose, filled)
            } else {
                (filled, choose)
            };
            form.child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(leaving)
                    // What is leaving no longer answers.
                    .child(div().absolute().top_0().bottom_0().w_full().occlude())
                    .child(coming),
            )
        };
        form.child(self.render_footer(cx)).test_support()
    }
}

impl ConnForm {
    /// Step 2 between the header and the footer.
    fn render_fields(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        [self.render_kind_bar(cx), self.render_body(window, cx)]
            .into_iter()
            .chain(self.render_failure(cx))
            .collect()
    }

    fn render_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let fields = self.step == Step::Fields;
        let title = if self.changing {
            t!("conn.change_title")
        } else if self.is_edit() {
            t!("conn.edit_title")
        } else {
            t!("conn.add_title")
        };
        let prod = fields && self.env == Env::Prod;
        let tag = fields.then(|| {
            let (bg, fg) = crate::shell::theme::env_colors(self.env, cx);
            let label = match self.env {
                Env::Local => t!("prod.env_local"),
                Env::Dev => t!("prod.env_dev"),
                Env::Staging => t!("prod.env_staging"),
                Env::Team => t!("prod.env_team"),
                Env::Prod => t!("conn.prod_tag"),
            };
            div()
                .id("conn-env-tag")
                .flex_none()
                .px(px(S3))
                .rounded(px(R_TAG))
                .bg(bg)
                .text_color(fg)
                .text_size(text_rem(TX_TINY))
                .font_semibold()
                .child(label.to_string())
                .test_support()
        });
        h_flex()
            .id("conn-header")
            .flex_none()
            .h(px(H_TAB))
            .pl(px(S6))
            .pr(px(S4))
            .gap(px(S4))
            .items_center()
            .border_b_1()
            .border_color(if prod { t.red } else { t.ln })
            .when(self.changing, |d| {
                d.child(
                    enter_presses().child(
                        btn::ghost("conn-back")
                            .icon(IconName::ChevronLeft)
                            .label(t!("conn.back_to_form").to_string())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.back_to_form(window, cx)),
                            ),
                    ),
                )
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_semibold()
                    .text_color(t.tx1)
                    .child(title.to_string()),
            )
            .when(!fields && !self.changing, |d| {
                d.child(
                    div()
                        .text_size(text_rem(TX_XS))
                        .text_color(t.tx4)
                        .child(t!("conn.choose_kind").to_string()),
                )
            })
            .children(tag)
            .child(div().flex_1())
            .child(
                enter_presses().child(
                    btn::icon("conn-close", IconName::Close)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(ConnFormEvent::Cancelled))),
                ),
            )
            .test_support()
            .into_any_element()
    }

    /// The failed test or save, above the buttons.
    fn render_failure(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = crate::shell::theme::tokens(cx);
        let message = match (&self.error, &self.test) {
            (Some(e), _) => e.clone(),
            (None, Some(TestState::Failed(m))) => m.clone(),
            _ => return None,
        };
        let trust = self.trust.clone().map(|(host, port)| {
            btn::secondary("ssh-trust")
                .label(t!("ssh.trust", host = host).to_string())
                .on_click(cx.listener(move |this, _, _, cx| {
                    let path = locus_paths::known_hosts_file().unwrap_or_default();
                    match locus_core::connection::tunnel::trust_pending(&path, &host, port) {
                        Ok(_) => {
                            this.trust = None;
                            this.test(cx);
                        }
                        Err(e) => this.test = Some(TestState::Failed(e)),
                    }
                    cx.notify();
                }))
        });
        Some(
            h_flex()
                .id("conn-failure")
                .flex_none()
                .mx(px(S6))
                .mb(px(S4))
                .px(px(S5))
                .py(px(S4))
                .gap(px(S4))
                .items_start()
                .rounded(px(R_CONTROL))
                .bg(t.red.opacity(0.14))
                .text_size(text_rem(TX_XS))
                .child(
                    Icon::new(IconName::TriangleAlert)
                        .flex_none()
                        .mt_0p5()
                        .text_color(t.red_text),
                )
                .child(
                    // A long server message scrolls instead of pushing the form away.
                    div()
                        .id("conn-failure-text")
                        .flex_1()
                        .min_w_0()
                        .max_h(px(64.))
                        .overflow_y_scroll()
                        .whitespace_normal()
                        .child(message),
                )
                .children(trust.map(|b| enter_presses().flex_none().child(b)))
                .test_support()
                .into_any_element(),
        )
    }

    /// Spinner or tick of the last test, next to its button.
    fn render_status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let t = crate::shell::theme::tokens(cx);
        let (icon, text, color): (AnyElement, String, Hsla) = match self.test.as_ref()? {
            TestState::Running => (
                gpui_kit::component::spinner::Spinner::new()
                    .small()
                    .color(t.tx3)
                    .into_any_element(),
                t!("conn.testing").into_owned(),
                t.tx2,
            ),
            TestState::Ok(m) => (
                Icon::new(IconName::CircleCheck)
                    .text_color(theme.success)
                    .into_any_element(),
                m.clone(),
                t.tx,
            ),
            TestState::Failed(_) => (
                Icon::new(IconName::CircleX)
                    .text_color(theme.danger)
                    .into_any_element(),
                t!("conn.test_failed").into_owned(),
                t.red_text,
            ),
        };
        let tip = text.clone();
        Some(
            h_flex()
                .id("test-result")
                .min_w_0()
                .gap(px(S3))
                .items_center()
                .text_size(text_rem(TX_XS))
                .text_color(color)
                .child(div().flex_none().child(icon))
                .child(div().min_w_0().truncate().child(text))
                .tooltip(move |w, cx| crate::shell::style::Tip::new(tip.clone()).build(w, cx))
                .test_support()
                .into_any_element(),
        )
    }

    /// Step 1: the keys and Cancel. Step 2: Test and its result, Cancel, Save.
    fn render_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let fields = self.step == Step::Fields;
        let running = matches!(self.test, Some(TestState::Running));
        let left = if fields {
            h_flex()
                .flex_1()
                .min_w_0()
                .gap(px(S4))
                .items_center()
                .child(
                    btn::secondary("test")
                        .label(t!("conn.test").to_string())
                        .track_focus(&self.test_focus)
                        .loading(running)
                        .disabled(running)
                        .on_click(cx.listener(|this, _, _, cx| this.test(cx))),
                )
                .children(self.render_status(cx))
        } else {
            h_flex().flex_1().min_w_0().child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(text_rem(TX_XS))
                    .text_color(t.tx4)
                    .child(t!("conn.step1_hint").to_string()),
            )
        };
        enter_presses()
            .flex_none()
            .child(
                h_flex()
                    .id("conn-footer")
                    .h(px(H_TAB + S2))
                    .pl(px(S6))
                    .pr(px(S4))
                    .gap(px(S4))
                    .items_center()
                    .border_t_1()
                    .border_color(t.ln)
                    .child(left)
                    .child(
                        btn::ghost("cancel")
                            .label(t!("common.cancel").to_string())
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(ConnFormEvent::Cancelled))),
                    )
                    .when(fields, |d| {
                        d.child(
                            btn::primary("save")
                                .label(t!("common.save").to_string())
                                .child(div().text_size(text_rem(TX_TINY)).opacity(0.6).child(
                                    if cfg!(target_os = "macos") {
                                        "⌘ ↵"
                                    } else {
                                        "Ctrl ↵"
                                    },
                                ))
                                .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                        )
                    })
                    .test_support(),
            )
            .into_any_element()
    }
}
