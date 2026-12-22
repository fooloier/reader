use super::{Glyph, glyph_view, muted_text};
use ely_nsh_base::{
    IconGlyph,
    motion::state_transition,
    tokens::{color, font, size, space, stroke, text as type_scale},
};
use nsh_core::{
    canvas::{LineCap, LineJoin},
    prelude::*,
};

pub fn open_book() -> impl IntoElement {
    canvas(|| {
        let paint = nsh_core::prelude::color;
        let pages = "M64 44Q46 30 16 35V92Q45 87 64 101Q83 87 112 92V35Q82 30 64 44Z";
        Painter::new()
            .line_cap(LineCap::Round)
            .line_join(LineJoin::Round)
            .line_width(stroke::ICON.0)
            .fill_color(paint(color::muted()))
            .fill_svg("M10 42L118 42V100Q84 96 64 105Q44 96 10 100Z")
            .stroke_color(paint(color::input()))
            .stroke_svg("M10 42V100Q44 96 64 105Q84 96 118 100V42")
            .fill_color(paint(color::card()))
            .fill_svg(pages)
            .stroke_color(paint(color::muted_foreground()))
            .stroke_svg(pages)
            .stroke_svg("M64 44V101")
            .stroke_color(paint(color::border()))
            .stroke_svg("M26 49Q42 48 54 54M26 59Q42 58 54 64M26 69Q38 68 47 72M74 64Q86 58 102 59M74 74Q86 68 102 69")
            .fill_color(paint(color::accent()))
            .fill_svg("M89 34Q94 33 100 33V56L94.5 52L89 57Z")
    })
    .size(space::S9 * 2.)
    .accessible(false)
}

pub fn empty_message(title: &'static str, description: &'static str) -> View {
    view()
        .items_center()
        .gap(space::S2)
        .child(
            text(title)
                .role(AccessibilityRole::Header)
                .font_family(font::GROTESK)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(type_scale::H2.size)
                .line_height(type_scale::H2.line_height)
                .text_color(color::foreground),
        )
        .child(muted_text(description))
}

pub fn import_button(folder: bool, on_press: impl Fn() + 'static) -> nsh_base::ButtonElement {
    let modifier = if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl"
    };
    let (id, title, icon, shortcut) = if folder {
        (
            "empty-import-folder",
            "导入文件夹…",
            IconGlyph::Folder,
            format!("{modifier}+Shift+O"),
        )
    } else {
        (
            "empty-import",
            "导入文件…",
            IconGlyph::File,
            format!("{modifier}+O"),
        )
    };
    let button = state_transition(nsh_base::button())
        .test_id(id)
        .accessibility_label(Some(title.into()))
        .on_press(on_press)
        .flex_row()
        .items_center()
        .gap(space::S2)
        .px(space::S4)
        .border(stroke::HAIRLINE)
        .border_color(AdaptiveColor::TRANSPARENT)
        .w(space::S9 * 4.)
        .min_h(size::CONTROL_LARGE)
        .rounded(|| nsh_base::theme().radius)
        .focus_visible(|s| s.outline(stroke::FOCUS).outline_color(color::ring))
        .disabled_style(|s| s.opacity(0.5));
    let button = if folder {
        button
            .bg(color::card)
            .text_color(color::card_foreground)
            .border_color(color::border)
            .hover(|s| s.bg(color::secondary))
            .active(|s| s.bg(color::muted))
    } else {
        button
            .bg(color::accent)
            .text_color(color::accent_foreground)
            .hover(|s| s.opacity(0.9))
            .active(|s| s.opacity(0.78))
    };
    button
        .child(glyph_view(move || Glyph::Ely(icon), size::ICON_SMALL.0))
        .child(
            text(title)
                .flex_1()
                .font_family(font::GROTESK)
                .text_size(type_scale::INPUT.size)
                .font_weight(FontWeight::MEDIUM),
        )
        .child(
            text(shortcut)
                .font_family(font::MONO)
                .text_size(type_scale::LABEL.size),
        )
}
