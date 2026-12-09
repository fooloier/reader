use nsh_base::{button, theme};
use nsh_core::{element::ImageSrc, prelude::*};

pub fn label(value: impl IntoReactive<SharedString>) -> Text {
    text(value)
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .text_color(|| theme().foreground)
}

pub fn secondary(value: impl IntoReactive<SharedString>) -> Text {
    label(value).text_color(|| theme().muted_foreground)
}

fn button_style(
    id: &str,
    title: SharedString,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    button()
        .test_id(id)
        .accessibility_label(Some(title))
        .h_8()
        .items_center()
        .justify_center()
        .rounded(|| theme().radius)
        .selected_style(|s| s.bg(|| theme().accent))
        .hover(|s| s.bg(|| theme().muted))
        .active(|s| s.bg(|| theme().accent))
        .focus_visible(|s| s.outline(px(2.)).outline_color(|| theme().ring))
        .disabled_style(|s| s.opacity(0.45))
        .on_press(on_press)
}

pub fn action(
    id: &str,
    title: impl Into<SharedString>,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    let title = title.into();
    button_style(id, title.clone(), on_press)
        .px_3()
        .child(label(title).truncate())
}

pub fn tab(
    id: &str,
    title: impl Into<SharedString>,
    on_press: impl Fn() + 'static,
) -> nsh_base::TabElement {
    let title = title.into();
    nsh_base::tab()
        .test_id(id)
        .accessibility_label(Some(title.clone()))
        .on_press(on_press)
        .h_8()
        .max_w(px(230.))
        .px_3()
        .items_center()
        .justify_center()
        .rounded(|| theme().radius)
        .selected_style(|s| s.bg(|| theme().accent))
        .hover(|s| s.bg(|| theme().muted))
        .active(|s| s.bg(|| theme().accent))
        .focus_visible(|s| s.outline(px(2.)).outline_color(|| theme().ring))
        .child(label(title).truncate())
}

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    File,
    Folder,
    List,
    Cards,
    Contents,
    Previous,
    Next,
    Minus,
    Plus,
    FitWidth,
    FitPage,
    Moon,
    Sun,
    Settings,
    Close,
    More,
    Book,
}

impl Icon {
    fn markup(self) -> &'static str {
        match self {
            Self::File => include_str!("icons/file.svg"),
            Self::Folder => include_str!("icons/folder-open.svg"),
            Self::List => include_str!("icons/list.svg"),
            Self::Cards => include_str!("icons/layout-dashboard.svg"),
            Self::Contents => include_str!("icons/panel-left.svg"),
            Self::Previous => include_str!("icons/chevron-left.svg"),
            Self::Next => include_str!("icons/chevron-right.svg"),
            Self::Minus => include_str!("icons/minus.svg"),
            Self::Plus => include_str!("icons/plus.svg"),
            Self::FitWidth => include_str!("icons/frame.svg"),
            Self::FitPage => include_str!("icons/maximize.svg"),
            Self::Moon => include_str!("icons/moon.svg"),
            Self::Sun => include_str!("icons/sun.svg"),
            Self::Settings => include_str!("icons/settings.svg"),
            Self::Close => include_str!("icons/close.svg"),
            Self::More => include_str!("icons/ellipsis.svg"),
            Self::Book => include_str!("icons/book-open.svg"),
        }
    }
}

pub fn icon(glyph: impl Fn() -> Icon + 'static, size: f32) -> nsh_core::element::Svg {
    nsh_core::element::svg(move || ImageSrc::svg_markup(glyph().markup()))
        .w(px(size))
        .h(px(size))
        .text_color(|| theme().foreground)
}

pub fn tool(
    id: &str,
    title: impl Into<SharedString>,
    glyph: impl Fn() -> Icon + 'static,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    let title = title.into();
    button_style(id, title.clone(), on_press)
        .w_8()
        .child(icon(glyph, 17.))
        .tooltip(
            nsh_base::tooltip()
                .p_2()
                .bg(|| theme().popover)
                .rounded(|| theme().radius)
                .border_1()
                .border_color(|| theme().border)
                .child(label(title)),
        )
}

pub fn toolbar() -> View {
    view()
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .gap_1()
        .px_3()
        .py_1()
        .border_b_1()
        .border_color(|| theme().border)
}

pub fn panel() -> View {
    view()
        .w(px(310.))
        .flex_shrink_0()
        .h_full()
        .border_l_1()
        .border_color(|| theme().border)
        .bg(|| theme().card)
}

pub fn decoded_image(bytes: &[u8]) -> Option<(ImageSrc, u32, u32)> {
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    Some((ImageSrc::rgba(w, h, img.into_raw()), w, h))
}

pub mod pdf_colors {
    use nsh_core::prelude::*;

    pub fn paper() -> Hsla {
        rgb(0xffffff).into()
    }
    pub fn selection() -> Hsla {
        rgba(0x458aff65).into()
    }
}
