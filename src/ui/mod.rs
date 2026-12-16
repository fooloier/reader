use nsh_base::{button, theme};
use nsh_core::{element::ImageSrc, prelude::*};
use reader_core::Format;

pub fn rule() -> AdaptiveColor {
    theme().foreground.opacity(0.16)
}

fn hover_fill() -> AdaptiveColor {
    theme().foreground.opacity(0.07)
}

fn selected_fill() -> AdaptiveColor {
    theme().accent.opacity(0.14)
}

pub fn label(value: impl IntoReactive<SharedString>) -> Text {
    text(value)
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .text_color(|| theme().foreground)
}

pub fn secondary(value: impl IntoReactive<SharedString>) -> Text {
    label(value).text_color(|| theme().muted_foreground)
}

pub fn heading(value: impl IntoReactive<SharedString>) -> Text {
    label(value).text_base().font_weight(FontWeight::SEMIBOLD)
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
        .rounded_md()
        .selected_style(|s| {
            s.bg(selected_fill)
                .border_b_1()
                .border_color(|| theme().accent)
        })
        .hover(|s| s.bg(hover_fill))
        .active(|s| s.bg(selected_fill))
        .focus_visible(|s| s.outline(px(2.)).outline_color(|| theme().ring))
        .disabled_style(|s| s.opacity(0.45))
        .transition_colors()
        .duration(ely_nsh_base::motion::duration(
            ely_nsh_base::tokens::motion::FAST,
        ))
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

pub fn book_title(
    id: &str,
    title: SharedString,
    prominent: bool,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    button_style(id, title.clone(), on_press)
        .items_start()
        .child(
            if prominent {
                heading(title)
            } else {
                label(title)
            }
            .truncate(),
        )
}

pub fn primary_button(
    id: &str,
    title: &'static str,
    on_press: impl Fn() + 'static,
) -> ely_nsh_base::ButtonElement {
    outline_button(id, title, on_press).variant(ely_nsh_base::ButtonVariant::Accent)
}

pub fn outline_button(
    id: &str,
    title: &'static str,
    on_press: impl Fn() + 'static,
) -> ely_nsh_base::ButtonElement {
    ely_nsh_base::button()
        .test_id(id)
        .label(title)
        .size(ely_nsh_base::Size::Small)
        .on_press(on_press)
}

pub fn appearance_switch(
    dark: impl Fn() -> bool + 'static,
    on_change: impl Fn(&bool) + 'static,
) -> impl IntoElement {
    ely_nsh_base::switch()
        .test_id("settings-theme")
        .label("深色模式")
        .on("深色")
        .off("浅色")
        .checked(dark)
        .on_change(on_change)
}

pub fn format_badge(format: Format) -> impl IntoElement {
    ely_nsh_base::badge()
        .label(format.extension().to_uppercase())
        .variant(ely_nsh_base::BadgeVariant::Outline)
        .size(ely_nsh_base::Size::Large)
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
        .rounded_md()
        .active(|s| s.bg(selected_fill))
        .focus_visible(|s| s.outline(px(2.)).outline_color(|| theme().ring))
        .child(label(title).truncate())
}

pub fn tab_group(selected: impl Fn() -> bool + Copy + 'static) -> View {
    view()
        .group()
        .flex_row()
        .items_center()
        .rounded_md()
        .border_1()
        .border_color(move || {
            if selected() {
                theme().accent
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .bg(move || {
            if selected() {
                selected_fill()
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(hover_fill))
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

pub fn cover_placeholder(width: f32, height: f32, glyph_size: f32) -> View {
    view()
        .w(px(width))
        .h(px(height))
        .items_center()
        .justify_center()
        .rounded_md()
        .border_1()
        .border_color(rule)
        .bg(|| theme().card)
        .child(
            view()
                .absolute()
                .left(px(width / 7.))
                .top_0()
                .bottom_0()
                .w(px(1.))
                .bg(rule),
        )
        .child(icon(|| Icon::Book, glyph_size).text_color(|| theme().muted_foreground))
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
                .rounded_md()
                .border_1()
                .border_color(rule)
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
        .border_color(rule)
        .bg(|| theme().card)
}

pub fn toolbar_group() -> View {
    view().flex_row().items_center().gap_1()
}

pub fn toolbar_divider() -> View {
    view()
        .absolute()
        .left(px(-2.))
        .top(px(7.))
        .h(px(18.))
        .w(px(1.))
        .bg(rule)
}

pub fn panel() -> View {
    view()
        .w(px(310.))
        .flex_shrink_0()
        .h_full()
        .border_color(rule)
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
