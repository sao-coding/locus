//! Tooltips that stay away while a menu is open, so one never lies on top of a menu:
//! [`tip`] and [`Tip`] wrap gpui-component's tooltip; [`watch_menus`] keeps track of the menus.
use crate::menu::PopupMenu;
use crate::scale::R_SURFACE;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::menu::PopupMenu as KitMenu;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    AnyView, App, AppContext as _, Context, Global, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, WeakEntity, Window, div, px,
};

/// The widest a tooltip's text gets before it wraps.
const W_TIP: f32 = 420.0;

/// The menus made so far that still exist; see [`watch_menus`].
#[derive(Default)]
struct Menus {
    own: Vec<WeakEntity<PopupMenu>>,
    kit: Vec<WeakEntity<KitMenu>>,
}

impl Global for Menus {}

/// Keeps track of the menus (Locus's own and the kit's, e.g. a text input's) so that tooltips
/// can stay away while one is open.
pub fn watch_menus(cx: &mut App) {
    cx.observe_new(|_: &mut PopupMenu, _, cx| {
        let menu = cx.weak_entity();
        let menus = &mut cx.default_global::<Menus>().own;
        menus.retain(|m| m.is_upgradable());
        menus.push(menu);
    })
    .detach();
    cx.observe_new(|_: &mut KitMenu, _, cx| {
        let menu = cx.weak_entity();
        let menus = &mut cx.default_global::<Menus>().kit;
        menus.retain(|m| m.is_upgradable());
        menus.push(menu);
    })
    .detach();
}

/// Whether a menu is open. A menu is dropped when it closes, so one that exists is open, except
/// an empty one: that is never shown (the kit's table makes one at every right click).
fn menu_open(cx: &App) -> bool {
    cx.try_global::<Menus>().is_some_and(|menus| {
        let mut own = menus.own.iter().filter_map(|m| m.upgrade());
        let mut kit = menus.kit.iter().filter_map(|m| m.upgrade());
        own.any(|m| !m.read(cx).is_empty()) || kit.any(|m| !m.read(cx).is_empty())
    })
}

/// A tooltip that draws nothing while a menu is open, so it never lies on top of one.
struct Quiet(AnyView);

impl Render for Quiet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if menu_open(cx) {
            div().into_any_element()
        } else {
            div()
                .id("tip")
                .test_support()
                .child(self.0.clone())
                .into_any_element()
        }
    }
}

/// A tooltip builder for `Element::tooltip`.
pub fn tip(text: String) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |window, cx| {
        let inner = tooltip(text.clone().into()).build(window, cx);
        cx.new(|_| Quiet(inner)).into()
    }
}

/// The kit's tooltip: a single line has the theme's control radius; several lines make it a
/// surface.
fn tooltip(text: SharedString) -> Tooltip {
    let lines = text.contains('\n');
    // Bounded, so that a long name or path wraps instead of running out of the window.
    let tip = Tooltip::element(move |_, _| {
        div()
            .id("tip-text")
            .max_w(px(W_TIP))
            .child(text.clone())
            .test_support()
    });
    if lines {
        tip.rounded(px(R_SURFACE))
    } else {
        tip
    }
}

/// Drop-in for the kit's `Tooltip::new(text).build(window, cx)` that stays quiet while a menu
/// is open.
pub struct Tip(SharedString);

impl Tip {
    /// A tooltip with this text.
    pub fn new(text: impl Into<SharedString>) -> Self {
        Tip(text.into())
    }

    /// The tooltip view.
    pub fn build(self, window: &mut Window, cx: &mut App) -> AnyView {
        let inner = tooltip(self.0).build(window, cx);
        cx.new(|_| Quiet(inner)).into()
    }
}
