//! Text fields and text areas: the one place that decides how they look.
//!
//! A styled layer over the kit's `Input` / `Textarea`. Editing, focus, IME and the states
//! (`InputState`, `TextareaState`, `InputEvent`) are the kit's and callers use them directly.
//!
//! - [`field`]: the boxed one-line field, 28 px high; `.compact()` is the 24 px one for rows.
//! - [`search`]: a `field` with the search icon.
//! - [`bare`]: no frame, no padding, for a field inside a frame the caller draws.
//! - [`area`]: the multi-line box with the same frame; the caller sets its height.
//!
//! `Styled` calls on any of them (width, height, padding, text size, font) win over the look.
use crate::shell::icons::icon;
use crate::shell::scale::{H_COMPACT, H_CONTROL, R_SM, S4, TX_SM};
use crate::shell::theme;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ElementId, Entity, IntoElement, RenderOnce, StyleRefinement, Styled, Window, px,
};

/// The boxed one-line field.
pub(crate) fn field(state: &Entity<InputState>) -> Field {
    Field {
        input: Input::new(state),
        style: StyleRefinement::default(),
        frame: Frame::Boxed,
        search: false,
        disabled: false,
    }
}

/// A [`field`] with the search icon in front.
pub(crate) fn search(state: &Entity<InputState>) -> Field {
    Field {
        search: true,
        ..field(state)
    }
}

/// A field without a frame or padding, as high as its text and as wide as its parent.
pub(crate) fn bare(state: &Entity<InputState>) -> Field {
    Field {
        frame: Frame::Bare,
        ..field(state)
    }
}

/// The boxed multi-line field.
pub(crate) fn area(state: &Entity<TextareaState>) -> Area {
    Area(Textarea::new(state))
}

#[derive(Clone, Copy, PartialEq)]
enum Frame {
    Boxed,
    Compact,
    Bare,
}

#[derive(IntoElement)]
pub(crate) struct Field {
    input: Input,
    style: StyleRefinement,
    frame: Frame,
    search: bool,
    disabled: bool,
}

impl Field {
    pub(crate) fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.input = self.input.id(id);
        self
    }

    /// The 24 px box with small text, for a field inside a row.
    pub(crate) fn compact(mut self) -> Self {
        self.frame = Frame::Compact;
        self
    }

    pub(crate) fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Show a clear button while there is text.
    pub(crate) fn cleanable(mut self, cleanable: bool) -> Self {
        self.input = self.input.cleanable(cleanable);
        self
    }

    pub(crate) fn prefix(mut self, prefix: impl IntoElement) -> Self {
        self.input = self.input.prefix(prefix);
        self
    }

    /// Show the button that reveals a masked (password) value.
    pub(crate) fn mask_toggle(mut self) -> Self {
        self.input = self.input.mask_toggle();
        self
    }
}

impl Styled for Field {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Fill, border and radius shared by the boxed fields. The kit tints the border with the
/// theme's focus colour while the field has focus.
fn frame<T: Styled>(element: T, cx: &App) -> T {
    let t = theme::tokens(cx);
    element
        .bg(t.hv)
        .border_1()
        .border_color(t.ln2)
        .rounded(px(R_SM))
}

impl RenderOnce for Field {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut input = self.input.disabled(self.disabled);
        if self.search {
            input = input.prefix(
                icon("search")
                    .size(px(14.))
                    .text_color(theme::tokens(cx).tx3),
            );
        }
        // `Styled::h`, not the kit's inherent `Input::h`, which only sizes multi-line fields.
        let mut input = match self.frame {
            Frame::Boxed => Styled::h(frame(input, cx), px(H_CONTROL)).px(px(S4)).py_0(),
            Frame::Compact => Styled::h(frame(input, cx), px(H_COMPACT))
                .px(px(S4))
                .py_0()
                .text_size(px(TX_SM)),
            Frame::Bare => input
                .appearance(false)
                .bordered(false)
                .focus_bordered(false)
                .p_0()
                .h_auto()
                .w_full(),
        };
        // The fill above replaces the kit's disabled fill.
        input = input.when(self.disabled && self.frame != Frame::Bare, |this| {
            this.opacity(0.45)
        });
        input.refine_style(&self.style)
    }
}

#[derive(IntoElement)]
pub(crate) struct Area(Textarea);

impl Area {
    pub(crate) fn readonly(mut self, readonly: bool) -> Self {
        self.0 = self.0.readonly(readonly);
        self
    }
}

impl Styled for Area {
    fn style(&mut self) -> &mut StyleRefinement {
        self.0.style()
    }
}

impl RenderOnce for Area {
    fn render(mut self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        // Under the caller's own styles.
        let own = std::mem::take(self.0.style());
        frame(self.0, cx).refine_style(&own)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    /// Text fields are built here, so that they all look the same.
    #[test]
    fn kit_text_fields_are_only_built_in_ui() {
        fn scan(dir: &Path, ui: &Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).expect("read source folder") {
                let path = entry.expect("read source entry").path();
                if path.is_dir() {
                    if path != ui {
                        scan(&path, ui, found);
                    }
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let text = std::fs::read_to_string(&path).expect("read source file");
                    for (n, line) in text.lines().enumerate() {
                        if line.contains("Input::new(") || line.contains("Textarea::new(") {
                            found.push(format!("{}:{}", path.display(), n + 1));
                        }
                    }
                }
            }
        }
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut found = Vec::new();
        scan(&src, &src.join("ui"), &mut found);
        assert!(found.is_empty(), "use crate::ui::input instead: {found:#?}");
    }
}
