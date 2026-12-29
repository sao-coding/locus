//! A choice group, or in too little room the dropdown that stands for it ([`crate::seg`]).
//!
//! Which one is drawn follows from the width the layout gave, and that width never
//! depends on the choice made here: the same sizes are reported whichever form is drawn (the
//! group's as the widest wanted, a cut-down dropdown's as the least). So the two cannot take turns, and the
//! answer is right in the first frame.
use crate::btn;
use crate::capsule::RING;
use crate::menu::{self, DropdownMenu as _};
use crate::scale::*;
use crate::seg::{SegItem, group};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, ClickEvent, Element, ElementId, FontWeight,
    GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels, SharedString, Style,
    Styled as _, TextRun, Window, font, px, relative, size,
};

/// The label room below which an equal segment is no longer worth showing, in text sizes:
/// about four CJK characters or six Latin ones.
const FEW: f32 = 4.0;
/// The caret of a dropdown button.
const CARET: f32 = 12.0;

/// The widths of the two forms.
#[derive(Clone, Copy)]
struct Widths {
    /// The least the group can be drawn in.
    needs: f32,
    /// What the group takes when nothing limits it.
    wants: f32,
    /// The dropdown, wide enough for its longest choice (so choosing moves nothing).
    dropdown: f32,
    /// The least the dropdown is squeezed to, its label cut.
    floor: f32,
}

pub(crate) struct Adaptive {
    items: Vec<SegItem>,
    fill: bool,
    widths: Widths,
}

impl Adaptive {
    pub(crate) fn new(items: Vec<SegItem>, fill: bool) -> Self {
        let widths = Widths {
            needs: 0.,
            wants: 0.,
            dropdown: 0.,
            floor: 0.,
        };
        Self {
            items,
            fill,
            widths,
        }
    }

    fn measure(&self, window: &mut Window, cx: &App) -> Widths {
        let zoom = f32::from(cx.theme().font_size) / TX_BASE;
        let mut face = font(cx.theme().font_family.clone());
        face.weight = FontWeight::MEDIUM;
        let text = |label: &str, size: f32| {
            let run = TextRun {
                len: label.len(),
                font: face.clone(),
                color: Default::default(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window
                .text_system()
                .layout_line(label, px(size * zoom), &[run], None);
            f32::from(line.width).ceil()
        };
        let labels: Vec<f32> = self.items.iter().map(|i| text(&i.label, TX_SM)).collect();
        let n = labels.len() as f32;
        // The outline and its padding, and the gaps.
        let frame = 4.0 + S1 * (n - 1.0).max(0.0);
        let widest = labels.iter().copied().fold(0.0, f32::max);
        let (needs, wants) = if self.fill {
            let few = widest.min((FEW * TX_SM * zoom).ceil());
            (
                frame + n * (few + 2.0 * RING),
                frame + n * (widest + 2.0 * S5),
            )
        } else {
            let all = frame + labels.iter().map(|w| w + 2.0 * S5).sum::<f32>();
            (all, all)
        };
        let button = self.items.iter().map(|i| text(&i.label, TX_BASE));
        // Label, gap, caret, side padding and the border.
        let chrome = S3 + CARET + 2.0 * S5 + 2.0;
        let dropdown = (button.fold(0.0, f32::max) + chrome).min(wants);
        let floor = (FEW * TX_BASE * zoom + chrome).min(dropdown);
        Widths {
            needs,
            wants,
            dropdown,
            floor,
        }
    }

    /// One button showing the current choice; the menu has all of them.
    fn dropdown(&self, width: Pixels) -> AnyElement {
        let id = self.items.first().map(|i| format!("{}-dd", i.id));
        let on = self.items.iter().find(|i| i.on);
        let choices: Vec<(SharedString, bool, bool, crate::seg::SegClick)> = self
            .items
            .iter()
            .map(|i| (i.label.clone().into(), i.on, i.danger, i.click.clone()))
            .collect();
        let button = btn::secondary(SharedString::from(id.unwrap_or_default()))
            .label(on.map(|i| i.label.clone()).unwrap_or_default())
            .dropdown_caret(true)
            .filled(on.is_some_and(|i| i.danger))
            .w(width);
        button
            .dropdown_menu(move |mut menu, _, _| {
                for (label, on, danger, click) in choices.clone() {
                    menu = menu.item(
                        menu::new(label.to_string())
                            .checked(on)
                            .danger(danger)
                            .on_click(move |_, w, cx| click(&ClickEvent::default(), w, cx)),
                    );
                }
                menu
            })
            .into_any_element()
    }
}

impl IntoElement for Adaptive {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Adaptive {
    type RequestLayoutState = ();
    type PrepaintState = AnyElement;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let widths = self.measure(window, cx);
        self.widths = widths;
        let mut style = Style::default();
        if self.fill {
            style.size.width = relative(1.).into();
        }
        let id = window.request_measured_layout(style, move |known, room, _, _| {
            let width = known.width.unwrap_or(match room.width {
                AvailableSpace::MinContent => px(widths.floor),
                AvailableSpace::MaxContent => px(widths.wants),
                AvailableSpace::Definite(w) => w.min(px(widths.wants)).max(px(widths.floor)),
            });
            size(width, px(H_CONTROL))
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        // Half a pixel of rounding is not "too narrow".
        let fits = f32::from(bounds.size.width) + 0.5 >= self.widths.needs;
        let mut child = if fits {
            group(std::mem::take(&mut self.items), self.fill, window, cx)
        } else if self.fill {
            self.dropdown(bounds.size.width)
        } else {
            self.dropdown(bounds.size.width.min(px(self.widths.dropdown)))
        };
        // A filled group takes the width it was given; the others their own.
        let room = if fits && self.fill {
            AvailableSpace::Definite(bounds.size.width)
        } else {
            AvailableSpace::MaxContent
        };
        let height = AvailableSpace::Definite(bounds.size.height);
        child.layout_as_root(size(room, height), window, cx);
        child.prepaint_at(bounds.origin, window, cx);
        child
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        child: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        child.paint(window, cx);
    }
}
