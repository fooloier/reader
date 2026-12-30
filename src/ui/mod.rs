mod bookmarks;
mod empty;

pub use bookmarks::bookmark_list;
use ely_nsh_base::{
    ButtonVariant, IconGlyph, IconVariant, Size as ElySize,
    motion::{animate, duration, state_transition},
    tokens::{
        color, font, icon as icon_tokens, motion, radius, size, space, stroke, text as type_scale,
    },
};
pub use empty::{empty_message, import_button, open_book};
use nsh_core::{
    AccessibilityState, SvgPaint, TransformKind,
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
const TOOLBAR_HEIGHT: Points = px(44.);
const SIDE_PANEL_WIDTH: Points = px(316.);

pub fn hairline() -> AdaptiveColor {
    nsh_base::theme().color("divider").expect("divider")
}

pub fn tab_strip() -> AdaptiveColor {
    nsh_base::theme().color("tab-strip").expect("tab-strip")
}

fn selected_fill() -> AdaptiveColor {
    nsh_base::theme().color("selected").expect("selected")
}

pub fn section_title(title: &'static str) -> Text {
    heading_text(title)
        .line_height(type_scale::TITLE.line_height)
        .role(AccessibilityRole::Header)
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

pub fn translate_button(on_press: impl Fn() + 'static) -> nsh_base::ButtonElement {
    state_transition(nsh_base::button())
        .test_id("translate-selection")
        .accessibility_label(Some("翻译".into()))
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .rounded_md()
        .shadow_sm()
        .border(stroke::HAIRLINE)
        .border_color(color::border)
        .bg(color::popover)
        .text_color(color::popover_foreground)
        .hover(|s| {
            s.bg(|| {
                nsh_base::theme()
                    .color("action-hover")
                    .expect("action-hover")
            })
            .border_color(|| color::accent().opacity(0.45))
            .text_color(color::accent)
        })
        .active(|s| {
            s.bg(selected_fill)
                .border_color(color::accent)
                .text_color(color::accent)
        })
        .focus_visible(|s| s.outline(stroke::FOCUS).outline_color(color::ring))
        .on_press(on_press)
        .child(
            text("翻译")
                .font_family(font::GROTESK)
                .font_weight(FontWeight::MEDIUM)
                .text_size(CJK_TITLE_SIZE)
                .line_height(CJK_TITLE_LINE),
        )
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
    mono_muted(format.extension().to_uppercase())
        .px(space::S1)
        .rounded(radius::MICRO)
        .bg(color::secondary)
        .line_height(type_scale::INPUT.line_height)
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

pub fn tooltip_bubble(title: impl IntoReactive<SharedString>) -> nsh_base::TooltipElement {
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
                .border_color(color::inverse_line)
                .bg(color::inverse)
                .text_color(color::inverse_foreground),
        )
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Ely(IconGlyph),
    ChevronRight,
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
            Self::ChevronRight => Some("M8.5 5L15.5 12L8.5 19"),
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

#[derive(Clone, Copy, Default, PartialEq)]
pub struct ChapterEdge {
    pub left: f32,
    pub width: f32,
    pub hovered: bool,
    pub pressed: bool,
}

pub fn chapter_edge(edge: Signal<ChapterEdge>, forward: bool) -> impl IntoElement {
    let opacity = animated_value(0.);
    effect(move || {
        let state = edge.get();
        if state.width == 0. {
            opacity.set(0.);
        } else {
            animate(
                &opacity,
                f32::from(state.hovered),
                motion::FAST,
                motion::OUT,
            );
        }
    });
    view()
        .absolute()
        .top(space::S0)
        .left(move || relative(edge.get().left))
        .w(move || relative(edge.get().width))
        .h_full()
        .pointer_events(nsh_core::PointerEvents::None)
        .bind_opacity(&opacity)
        .items_center()
        .justify_center()
        .bg(move || color::foreground().opacity(if edge.get().pressed { 0.11 } else { 0.055 }))
        .text_color(color::muted_foreground)
        .child(
            view()
                .when(!forward, |arrow| {
                    arrow.rotate(Radians(std::f32::consts::PI))
                })
                .child(glyph_view(|| Glyph::ChevronRight, size::ICON.0)),
        )
}

pub fn tool_button(
    id: &str,
    title: impl IntoReactive<SharedString>,
    glyph: impl Fn() -> Glyph + 'static,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    let title = title.into_reactive();
    state_transition(nsh_base::button())
        .test_id(id)
        .accessibility_label(title.clone().map(Some))
        .size(size::CONTROL)
        .items_center()
        .justify_center()
        .rounded(radius::MICRO)
        .border(stroke::HAIRLINE)
        .border_color(AdaptiveColor::TRANSPARENT)
        .bg(AdaptiveColor::TRANSPARENT)
        .text_color(color::secondary_foreground)
        .hover(|s| s.bg(color::muted).text_color(color::foreground))
        .selected_style(|s| s.bg(selected_fill).text_color(color::accent))
        .active(|s| s.bg(color::border).text_color(color::foreground))
        .focus_visible(|s| s.outline(stroke::FOCUS).outline_color(color::ring))
        .disabled_style(|s| {
            s.bg(AdaptiveColor::TRANSPARENT)
                .border_color(AdaptiveColor::TRANSPARENT)
                .text_color(color::disabled)
        })
        .on_press(on_press)
        .tooltip(tooltip_bubble(title))
        .child(glyph_view(glyph, size::ICON_SMALL.0))
}

pub fn leading_group() -> View {
    toolbar_group()
        .w(size::CONTROL * 2. + space::S1)
        .flex_shrink_0()
}

pub fn brand_mark() -> View {
    leading_group()
        .child(
            canvas(|| {
                Painter::new()
                    .fill_style_from_view(SvgPaint::CurrentColor)
                    .fill_svg(
                        "M1 2.5Q4 1.5 7.3 3.5V14Q4 12 1 13ZM15 2.5Q12 1.5 8.7 3.5V14Q12 12 15 13Z",
                    )
            })
            .size(size::ICON_SMALL)
            .flex_shrink_0()
            .text_color(color::accent)
            .accessible(false),
        )
        .child(
            title_text("Reader")
                .font_weight(FontWeight::SEMIBOLD)
                .truncate(),
        )
}

pub fn tab_group(selected: impl Fn() -> bool + Copy + 'static) -> View {
    state_transition(view())
        .group()
        .flex_row()
        .items_center()
        .h(size::CONTROL)
        .rounded(|| nsh_base::theme().radius)
        .border(stroke::HAIRLINE)
        .border_color(move || {
            if selected() {
                hairline()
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
}

pub fn tab_button(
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
        .active(|s| s.bg(color::border))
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
        .hover(|s| s.bg(color::muted).text_color(color::foreground))
        .active(|s| s.bg(color::border).text_color(color::foreground))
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
        .border_color(hairline)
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

pub fn notice(
    message: impl Fn() -> SharedString + Copy + 'static,
    warning: impl Fn() -> bool + Copy + 'static,
    dismiss: impl Fn() + 'static,
) -> View {
    let offset = animated_value(0.);
    if !reduce_motion() {
        offset.keyframes(
            [Keyframe::new(-space::S3.0), Keyframe::new(0.)],
            KeyframeTiming::new(motion::BASE).easing(motion::OUT),
        );
    }
    view()
        .test_id("app-status")
        .accessible(true)
        .role(AccessibilityRole::Alert)
        .label(message)
        .flex_row()
        .items_center()
        .gap(space::S3)
        .pl(space::S4)
        .pr(space::S3)
        .py(space::S2)
        .bg(color::popover)
        .border_t(stroke::HAIRLINE)
        .border_color(hairline)
        .bind_translate_y(&offset)
        .child(
            view()
                .text_color(move || {
                    if warning() {
                        color::destructive()
                    } else {
                        color::muted_foreground()
                    }
                })
                .child(glyph_view(
                    move || {
                        Glyph::Ely(if warning() {
                            IconGlyph::Alert
                        } else {
                            IconGlyph::File
                        })
                    },
                    size::ICON_SMALL.0,
                )),
        )
        .child(body_text(message).flex_1())
        .child(tool_button(
            "dismiss-status",
            "关闭",
            || Glyph::Ely(IconGlyph::Close),
            dismiss,
        ))
}

pub fn panel_header(title: &'static str, close_id: &str, on_close: impl Fn() + 'static) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(space::S2)
        .h(size::PANEL_HEADER)
        .pl(space::S4)
        .pr(space::S2)
        .border_b(stroke::HAIRLINE)
        .border_color(hairline)
        .bg(color::card)
        .child(
            title_text(title)
                .font_weight(FontWeight::SEMIBOLD)
                .flex_1()
                .role(AccessibilityRole::Header),
        )
        .child(tool_button(
            close_id,
            "关闭",
            || Glyph::Ely(IconGlyph::Close),
            on_close,
        ))
}

pub fn side_panel(
    id: &str,
    title: &'static str,
    close_id: &str,
    right_border: bool,
    on_close: impl Fn() + 'static,
    body: impl IntoElement,
) -> View {
    view()
        .test_id(id)
        .w(SIDE_PANEL_WIDTH)
        .flex_shrink_0()
        .h_full()
        .bg(color::card)
        .border_color(hairline)
        .when(right_border, |v| v.border_r(stroke::HAIRLINE))
        .when(!right_border, |v| v.border_l(stroke::HAIRLINE))
        .child(panel_header(title, close_id, on_close))
        .child(view().flex_1().min_h(px(0.)).child(body))
}

pub fn book_card_frame(width: impl Fn() -> f32 + 'static) -> View {
    state_transition(view())
        .w(move || px(width()))
        .flex_shrink_0()
        .p(space::S3)
        .gap(space::S2)
        .rounded(move || nsh_base::theme().radius)
        .border(stroke::HAIRLINE)
        .border_color(hairline)
        .bg(color::card)
        .hover(|s| s.border_color(color::input))
}

pub fn cover_placeholder(width: f32, height: f32) -> View {
    let compact = width < 56.;
    let spine = (width / 7.).max(4.);
    view()
        .relative()
        .w(px(width))
        .h(px(height))
        .items_center()
        .justify_center()
        .rounded(radius::MICRO)
        .bg(color::muted)
        .overflow_hidden()
        .child(
            view()
                .absolute()
                .left(px(spine))
                .top_0()
                .bottom_0()
                .w(stroke::HAIRLINE)
                .bg(color::input),
        )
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
