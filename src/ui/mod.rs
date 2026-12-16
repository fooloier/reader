mod bookmarks;

pub use bookmarks::bookmark_list;
use ely_nsh_base::{
    BadgeVariant, ButtonVariant, IconButtonVariant, IconGlyph, IconVariant, Size as ElySize,
    motion::{animate, duration, state_transition},
    tokens::{
        color, font, icon as icon_tokens, motion, radius, size, space, stroke, text as type_scale,
    },
};
use nsh_core::{
    AccessibilityState, PointerEvents, SvgPaint, TransformKind,
    canvas::{LineCap, LineJoin},
    element::ImageSrc,
    prelude::*,
};
use reader_core::Format;

const CJK_TITLE_SIZE: Points = px(14.);
const CJK_TITLE_LINE: Points = px(20.);
const CJK_HEADING_SIZE: Points = px(15.);
const CJK_HEADING_LINE: Points = px(21.);
const CJK_BODY_LINE: Points = px(22.);
const CJK_MUTED_LINE: Points = px(17.);
const TAB_HEIGHT: Points = px(34.);
const TOOLBAR_HEIGHT: Points = px(44.);
const SIDE_PANEL_WIDTH: Points = px(316.);

pub fn hairline() -> AdaptiveColor {
    color::border().opacity(0.28)
}

pub fn title_text(value: impl IntoReactive<SharedString>) -> Text {
    text(value)
        .font_family(font::GROTESK)
        .font_weight(FontWeight::MEDIUM)
        .text_size(CJK_TITLE_SIZE)
        .line_height(CJK_TITLE_LINE)
        .text_color(color::foreground)
}

pub fn heading_text(value: impl IntoReactive<SharedString>) -> Text {
    text(value)
        .font_family(font::GROTESK)
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(CJK_HEADING_SIZE)
        .line_height(CJK_HEADING_LINE)
        .text_color(color::foreground)
}

pub fn body_text(value: impl IntoReactive<SharedString>) -> Text {
    text(value)
        .font_family(font::GROTESK)
        .font_weight(FontWeight::NORMAL)
        .text_size(CJK_TITLE_SIZE)
        .line_height(CJK_BODY_LINE)
        .text_color(color::card_foreground)
}

pub fn muted_text(value: impl IntoReactive<SharedString>) -> Text {
    text(value)
        .font_family(font::GROTESK)
        .font_weight(FontWeight::NORMAL)
        .text_size(type_scale::BODY.size)
        .line_height(CJK_MUTED_LINE)
        .text_color(color::muted_foreground)
}

pub fn mono_label(value: impl IntoReactive<SharedString>) -> Text {
    text(value)
        .font_family(type_scale::LABEL.font)
        .font_weight(FontWeight(type_scale::LABEL.weight))
        .text_size(type_scale::LABEL.size)
        .line_height(type_scale::LABEL.line_height)
        .text_color(color::foreground)
}

pub fn mono_muted(value: impl IntoReactive<SharedString>) -> Text {
    mono_label(value).text_color(color::muted_foreground)
}

pub fn micro_label(value: impl IntoReactive<SharedString>) -> Text {
    text(value)
        .font_family(type_scale::MICRO.font)
        .font_weight(FontWeight(type_scale::MICRO.weight))
        .text_size(type_scale::MICRO.size)
        .line_height(type_scale::MICRO.line_height)
        .uppercase()
        .text_color(color::muted_foreground)
}

pub fn accent_button(
    id: &str,
    title: impl Into<SharedString>,
    on_press: impl Fn() + 'static,
) -> ely_nsh_base::ButtonElement {
    ely_nsh_base::button()
        .test_id(id)
        .label(title.into())
        .variant(ButtonVariant::Accent)
        .size(ElySize::Small)
        .on_press(on_press)
}

pub fn translate_button(on_press: impl Fn() + 'static) -> ely_nsh_base::ButtonElement {
    ely_nsh_base::button()
        .test_id("translate-selection")
        .label("翻译")
        .variant(ButtonVariant::Primary)
        .size(ElySize::Small)
        .border_color(color::accent_foreground)
        .hover(|s| {
            s.bg(color::accent)
                .border_color(color::accent)
                .text_color(color::accent_foreground)
        })
        .active(|s| s.border_color(color::accent_foreground))
        .on_press(on_press)
}

pub fn outline_button(
    id: &str,
    title: impl Into<SharedString>,
    on_press: impl Fn() + 'static,
) -> ely_nsh_base::ButtonElement {
    ely_nsh_base::button()
        .test_id(id)
        .label(title.into())
        .variant(ButtonVariant::Outline)
        .size(ElySize::Small)
        .on_press(on_press)
}

pub fn format_badge(format: Format) -> impl IntoElement {
    let variant = match format {
        Format::Pdf => BadgeVariant::Ink,
        Format::Epub => BadgeVariant::Outline,
    };
    ely_nsh_base::badge()
        .label(format.extension().to_uppercase())
        .variant(variant)
        .size(ElySize::Large)
}

pub fn readout_pill(id: &str, value: impl IntoReactive<SharedString>) -> View {
    view()
        .h(size::CONTROL)
        .px(space::S2)
        .items_center()
        .justify_center()
        .rounded(radius::MICRO)
        .border(stroke::HAIRLINE)
        .border_color(hairline)
        .bg(color::background)
        .child(mono_label(value).test_id(id))
}

pub fn tooltip_bubble(title: SharedString) -> nsh_base::TooltipElement {
    let Easing::Bezier(x1, y1, x2, y2) = motion::OUT else {
        unreachable!()
    };
    nsh_base::tooltip()
        .offset(space::S2)
        .starting_class(Some(SharedString::from("opacity-0 translate-y-1")))
        .ending_class(Some(SharedString::from("opacity-0")))
        .transition()
        .duration(duration(motion::FAST))
        .ease_bezier(x1, y1, x2, y2)
        .items_center()
        .child(
            mono_label(title)
                .px(space::S2)
                .py(space::S1)
                .rounded(radius::KEY)
                .border(stroke::HAIRLINE)
                .border_color(color::foreground)
                .bg(color::inverse)
                .text_color(color::inverse_foreground),
        )
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Ely(IconGlyph),
    Sidebar,
    FitWidth,
    Moon,
    Sun,
    Book,
}

impl Glyph {
    fn custom_path(self) -> Option<&'static str> {
        match self {
            Self::Ely(_) => None,
            Self::Sidebar => Some("M4 5H20V19H4ZM9.5 5V19"),
            Self::FitWidth => {
                Some("M4 6V18M20 6V18M8 12H16M10.5 9.5L8 12L10.5 14.5M13.5 9.5L16 12L13.5 14.5")
            }
            Self::Moon => Some("M18.5 14.2A7 7 0 0 1 9.8 5.5A7.5 7.5 0 1 0 18.5 14.2Z"),
            Self::Sun => Some(
                "M8.5 12A3.5 3.5 0 1 0 15.5 12A3.5 3.5 0 1 0 8.5 12ZM12 3.5V5.5M12 18.5V20.5M3.5 12H5.5M18.5 12H20.5M6 6L7.4 7.4M16.6 16.6L18 18M18 6L16.6 7.4M7.4 16.6L6 18",
            ),
            Self::Book => Some(
                "M4 6.5C6.5 5.5 9.5 5.5 12 7C14.5 5.5 17.5 5.5 20 6.5V18.5C17.5 17.5 14.5 17.5 12 19C9.5 17.5 6.5 17.5 4 18.5ZM12 7V19",
            ),
        }
    }
}

pub fn glyph_view(glyph: impl Fn() -> Glyph + 'static, side: f32) -> impl IntoElement {
    let side = px(side);
    dynamic(move || match glyph() {
        Glyph::Ely(g) => ely_nsh_base::icon()
            .glyph(g)
            .size(if side.0 <= 16. {
                ElySize::Small
            } else if side.0 <= 20. {
                ElySize::Default
            } else {
                ElySize::Large
            })
            .into_element(),
        custom => canvas(move || {
            let scale = side.0 / icon_tokens::GRID.0;
            Painter::new()
                .scale(scale, scale)
                .line_width(stroke::ICON.0 / scale)
                .line_cap(LineCap::Round)
                .line_join(LineJoin::Round)
                .stroke_style_from_view(SvgPaint::CurrentColor)
                .stroke_svg(custom.custom_path().unwrap())
        })
        .size(side)
        .flex_shrink_0()
        .into_element(),
    })
}

pub fn tool_button(
    id: &str,
    title: impl Into<SharedString>,
    glyph: impl Fn() -> Glyph + 'static,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    let title = title.into();
    let base = state_transition(nsh_base::button())
        .test_id(id)
        .accessibility_label(Some(title.clone()))
        .size(size::CONTROL)
        .items_center()
        .justify_center()
        .rounded(radius::MICRO)
        .border(stroke::HAIRLINE)
        .border_color(AdaptiveColor::TRANSPARENT)
        .bg(AdaptiveColor::TRANSPARENT)
        .text_color(color::foreground)
        .hover(|s| s.bg(color::muted).border_color(color::border))
        .active(|s| {
            s.bg(color::primary)
                .border_color(color::primary)
                .text_color(color::primary_foreground)
        })
        .selected_style(|s| {
            s.bg(color::primary)
                .border_color(color::primary)
                .text_color(color::primary_foreground)
        })
        .focus_visible(|s| s.border(stroke::FOCUS).border_color(color::ring))
        .disabled_style(|s| {
            s.bg(AdaptiveColor::TRANSPARENT)
                .border_color(AdaptiveColor::TRANSPARENT)
                .text_color(color::disabled)
        })
        .on_press(on_press)
        .tooltip(tooltip_bubble(title))
        .child(glyph_view(glyph, 16.));
    base
}

pub fn brand_mark() -> View {
    view()
        .flex_row()
        .items_center()
        .gap(space::S2)
        .px(space::S3)
        .h_full()
        .border_r(stroke::HAIRLINE)
        .border_color(hairline)
        .child(
            view()
                .size(space::S2)
                .rounded(radius::PILL)
                .bg(color::accent),
        )
        .child(
            text("READER")
                .font_family(font::DOT)
                .font_weight(FontWeight(900))
                .text_size(px(14.))
                .line_height(px(16.))
                .text_color(color::foreground),
        )
}

pub fn folder_tab_group(selected: impl Fn() -> bool + Copy + 'static) -> View {
    let on = animated_value(if untracked(selected) { 1.0 } else { 0.0 });
    effect(move || {
        animate(
            &on,
            if selected() { 1.0 } else { 0.0 },
            motion::BASE,
            motion::OUT,
        )
    });
    state_transition(view())
        .group()
        .relative()
        .flex_row()
        .items_center()
        .h(TAB_HEIGHT)
        .rounded_t(radius::KEY)
        .border_t(stroke::HAIRLINE)
        .border_l(stroke::HAIRLINE)
        .border_r(stroke::HAIRLINE)
        .border_color(move || {
            if selected() {
                color::foreground()
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .bg(move || {
            if selected() {
                color::card()
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if selected() {
                    color::card()
                } else {
                    color::muted()
                }
            })
        })
        .overflow_hidden()
        .child(
            view()
                .absolute()
                .left(space::S0)
                .right(space::S0)
                .top(space::S0)
                .h(stroke::BORDER)
                .bg(color::accent)
                .origin_left()
                .bind_transform(TransformKind::ScaleX, &on)
                .pointer_events(PointerEvents::None),
        )
}

pub fn folder_tab_button(
    id: &str,
    title: impl Into<SharedString>,
    selected: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> nsh_base::TabElement {
    let title = title.into();
    state_transition(nsh_base::tab())
        .test_id(id)
        .selected(selected)
        .accessibility_label(Some(title.clone()))
        .on_press(on_press)
        .h_full()
        .max_w(px(210.))
        .px(space::S3)
        .items_center()
        .justify_center()
        .focus_visible(|s| s.outline(stroke::FOCUS).outline_color(color::ring))
        .child(
            title_text(title)
                .text_color(move || {
                    if selected() {
                        color::foreground()
                    } else {
                        color::muted_foreground()
                    }
                })
                .truncate(),
        )
}

pub fn tab_close_button(
    id: &str,
    title: impl Into<SharedString>,
    selected: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    let title = title.into();
    state_transition(nsh_base::button())
        .test_id(id)
        .accessibility_label(Some(title.clone()))
        .on_press(on_press)
        .size(size::CONTROL_SMALL)
        .mr(space::S1)
        .items_center()
        .justify_center()
        .rounded(radius::KEY)
        .text_color(color::muted_foreground)
        .hover(|s| s.bg(color::accent).text_color(color::accent_foreground))
        .active(|s| s.bg(color::primary).text_color(color::primary_foreground))
        .focus_visible(|s| {
            s.opacity(1.)
                .border(stroke::FOCUS)
                .border_color(color::ring)
        })
        .opacity(move || f32::from(selected()))
        .group_hover(|s| s.opacity(1.))
        .tooltip(tooltip_bubble(title))
        .child(
            ely_nsh_base::icon()
                .glyph(IconGlyph::Close)
                .size(ElySize::Small),
        )
}

pub fn toolbar_strip() -> View {
    view()
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .gap(space::S2)
        .h(TOOLBAR_HEIGHT)
        .px(space::S3)
        .border_b(stroke::HAIRLINE)
        .border_color(color::foreground)
        .bg(color::card)
}

pub fn toolbar_group() -> View {
    view().flex_row().items_center().gap(space::S1)
}

pub fn toolbar_divider() -> impl IntoElement {
    ely_nsh_base::divider()
        .variant(ely_nsh_base::DividerVariant::Vertical)
        .my(space::S2)
}

pub fn side_panel(
    id: &str,
    title: &'static str,
    close_id: &str,
    right_border: bool,
    on_close: impl Fn() + 'static,
    body: impl IntoElement,
) -> View {
    let header = view()
        .flex_row()
        .items_center()
        .gap(space::S2)
        .h(size::PANEL_HEADER)
        .pl(space::S4)
        .pr(space::S2)
        .border_b(stroke::BORDER)
        .border_color(color::foreground)
        .bg(color::card)
        .child(view().w(stroke::FOCUS).h(space::S4).bg(color::accent))
        .child(
            title_text(title)
                .font_weight(FontWeight::SEMIBOLD)
                .flex_1()
                .role(AccessibilityRole::Header),
        )
        .child(
            ely_nsh_base::icon_button()
                .test_id(close_id)
                .glyph(IconGlyph::Close)
                .label("关闭")
                .variant(IconButtonVariant::Quiet)
                .size(ElySize::Small)
                .on_press(on_close),
        );
    view()
        .test_id(id)
        .w(SIDE_PANEL_WIDTH)
        .flex_shrink_0()
        .h_full()
        .bg(color::card)
        .border_color(color::foreground)
        .when(right_border, |v| v.border_r(stroke::BORDER))
        .when(!right_border, |v| v.border_l(stroke::BORDER))
        .child(header)
        .child(view().flex_1().min_h(px(0.)).child(body))
}

fn corner_bracket(top: bool, left: bool, near: &AnimatedValue) -> View {
    let (dx, dy) = (
        if left { -space::S2.0 } else { space::S2.0 },
        if top { -space::S2.0 } else { space::S2.0 },
    );
    let base = view()
        .absolute()
        .size(space::S3)
        .pointer_events(PointerEvents::None);
    let base = if top {
        base.top(-stroke::BORDER).border_t(stroke::BORDER)
    } else {
        base.bottom(-stroke::BORDER).border_b(stroke::BORDER)
    };
    let base = if left {
        base.left(-stroke::BORDER).border_l(stroke::BORDER)
    } else {
        base.right(-stroke::BORDER).border_r(stroke::BORDER)
    };
    base.border_color(color::accent)
        .bind_opacity(near)
        .bind_transform(
            TransformKind::TranslateX,
            &near.interpolate(&[0.0, 1.0], &[dx, 0.0]),
        )
        .bind_transform(
            TransformKind::TranslateY,
            &near.interpolate(&[0.0, 1.0], &[dy, 0.0]),
        )
}

pub fn book_card_frame(width: impl Fn() -> f32 + 'static) -> View {
    let near = animated_value(0.0);
    view()
        .relative()
        .w(move || px(width()))
        .flex_shrink_0()
        .p(space::S3)
        .gap(space::S2)
        .rounded(radius::MICRO)
        .border(stroke::HAIRLINE)
        .border_color(color::foreground)
        .bg(color::card)
        .on_mouse_enter({
            let near = near.clone();
            move |_: &MouseEvent| animate(&near, 1.0, motion::BASE, motion::OUT)
        })
        .on_mouse_leave({
            let near = near.clone();
            move |_: &MouseEvent| animate(&near, 0.0, motion::BASE, motion::OUT)
        })
        .child(corner_bracket(true, true, &near))
        .child(corner_bracket(true, false, &near))
        .child(corner_bracket(false, true, &near))
        .child(corner_bracket(false, false, &near))
}

pub fn cover_placeholder(width: f32, height: f32, format: Option<Format>) -> View {
    let compact = width < 56.;
    let spine = (width / 7.).max(4.);
    view()
        .relative()
        .w(px(width))
        .h(px(height))
        .items_center()
        .justify_center()
        .rounded(radius::KEY)
        .border(stroke::HAIRLINE)
        .border_color(color::foreground)
        .bg(color::card)
        .overflow_hidden()
        .child(
            view()
                .absolute()
                .left(px(spine))
                .top_0()
                .bottom_0()
                .w(stroke::HAIRLINE)
                .bg(hairline),
        )
        .when(!compact, |v| {
            v.child(
                view()
                    .absolute()
                    .left(px(spine + 6.))
                    .right(space::S2)
                    .top(space::S3)
                    .h(stroke::HAIRLINE)
                    .bg(hairline),
            )
            .child(
                view()
                    .absolute()
                    .left(px(spine + 6.))
                    .bottom(space::S2)
                    .size(px(5.))
                    .rounded(radius::PILL)
                    .bg(color::accent),
            )
            .when_some(format, |v, fmt| {
                v.child(
                    micro_label(fmt.extension().to_uppercase())
                        .absolute()
                        .right(space::S2)
                        .bottom(space::S2),
                )
            })
        })
        .child(
            view()
                .pl(px(spine / 2.))
                .text_color(color::muted_foreground)
                .child(glyph_view(|| Glyph::Book, if compact { 15. } else { 28. })),
        )
}

pub fn book_title_button(
    id: &str,
    title: SharedString,
    prominent: bool,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    state_transition(nsh_base::button())
        .test_id(id)
        .accessibility_label(Some(title.clone()))
        .on_press(on_press)
        .h(size::CONTROL)
        .items_start()
        .justify_center()
        .rounded(radius::KEY)
        .hover(|s| s.text_color(color::accent))
        .active(|s| s.opacity(0.75))
        .focus_visible(|s| s.outline(stroke::FOCUS).outline_color(color::ring))
        .child(
            if prominent {
                heading_text(title)
            } else {
                title_text(title)
            }
            .truncate(),
        )
}

pub fn auto_focus_text_field(
    id: &str,
    label_text: &'static str,
    value: Signal<String>,
    invalid: Signal<bool>,
    hint_text: impl Fn() -> SharedString + 'static,
    on_change: impl Fn(&str) + 'static,
    on_submit: impl Fn(&str) + 'static,
) -> View {
    let focused = signal(false);
    let mark = animated_value(0.0);
    effect(move || {
        animate(
            &mark,
            if focused.get() { 1.0 } else { 0.0 },
            motion::FAST,
            motion::OUT,
        )
    });
    let offset = animated_value(0.0);
    effect(move || {
        if invalid.get() && !reduce_motion() {
            let d = space::S1.0;
            offset.keyframes(
                [
                    Keyframe::new(0.0),
                    Keyframe::new(-d),
                    Keyframe::new(d),
                    Keyframe::new(-d / 2.0),
                    Keyframe::new(0.0),
                ],
                KeyframeTiming::new(motion::SLOW).easing(motion::OUT),
            );
        }
    });
    let field = nsh_base::input()
        .test_id(id)
        .label(label_text)
        .auto_focus(true)
        .value(value)
        .accessibility_state(move || AccessibilityState {
            invalid: invalid.get(),
            ..AccessibilityState::default()
        })
        .flex_grow(1.0)
        .flex_shrink(1.0)
        .min_w(space::S0)
        .h_full()
        .font_family(type_scale::INPUT.font)
        .font_weight(FontWeight(type_scale::INPUT.weight))
        .text_size(type_scale::INPUT.size)
        .text_color(color::card_foreground)
        .caret_color(move || nsh_core::prelude::color(color::ring()))
        .on_focus(move || focused.set(true))
        .on_blur(move || focused.set(false))
        .on_change(on_change)
        .on_submit(on_submit);
    view()
        .gap(space::S1)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(space::S2)
                .child(mono_label(label_text).uppercase())
                .child(
                    view()
                        .size(space::S2)
                        .rounded(radius::PILL)
                        .bg(color::accent)
                        .bind_transform(TransformKind::Scale, &mark),
                ),
        )
        .child(
            state_transition(view())
                .flex_row()
                .items_center()
                .gap(space::S2)
                .h(size::CONTROL)
                .px(space::S3)
                .rounded(radius::MICRO)
                .border(stroke::BORDER)
                .bg(color::card)
                .border_color(move || {
                    if invalid.get() {
                        color::destructive()
                    } else {
                        color::input()
                    }
                })
                .focus_within(|s| s.border_color(color::ring))
                .bind_transform(TransformKind::TranslateX, &offset)
                .child(field)
                .child(dynamic(move || {
                    invalid.get().then(|| {
                        ely_nsh_base::icon()
                            .glyph(IconGlyph::Alert)
                            .variant(IconVariant::Accent)
                            .size(ElySize::Small)
                    })
                })),
        )
        .child(dynamic(move || {
            let msg = hint_text();
            (!msg.is_empty()).then(|| {
                muted_text(msg).text_color(move || {
                    if invalid.get() {
                        color::destructive()
                    } else {
                        color::muted_foreground()
                    }
                })
            })
        }))
}

pub fn zoom_percent(zoom: f32) -> i32 {
    (zoom * 100.0).round() as i32
}

pub fn zoom_ratio(zoom: f32) -> f64 {
    f64::from(zoom_percent(zoom)) / 100.0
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
