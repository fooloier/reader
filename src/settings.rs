use crate::{
    app::{Panel, State},
    reading::Reading,
    ui,
};
use ely_nsh_base::{
    HeadingVariant, IconButtonVariant, IconGlyph, NumberFieldVariant, NumberRange,
    SegmentedControlVariant, SelectItem, Size as ElySize, StatusDotVariant,
    tokens::{color, size, space, stroke},
};
use nsh_core::prelude::*;
use reader_core::{Appearance, EpubSettings, Format, PdfSettings};
use std::{rc::Rc, sync::OnceLock};

pub fn toggle_theme(app: &Rc<State>) {
    app.configure(|s| {
        s.appearance = match s.appearance {
            Appearance::Light => Appearance::Dark,
            Appearance::Dark => Appearance::Light,
        };
    });
}

pub fn shelf_sheet(app: Rc<State>) -> impl IntoElement {
    let panel = app.panel;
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
            ui::title_text("设置")
                .font_weight(FontWeight::SEMIBOLD)
                .flex_1()
                .role(AccessibilityRole::Header),
        )
        .child(
            ely_nsh_base::icon_button()
                .test_id("close-settings")
                .glyph(IconGlyph::Close)
                .label("关闭")
                .variant(IconButtonVariant::Quiet)
                .size(ElySize::Small)
                .on_press(move || panel.set(None)),
        );
    nsh_base::sheet()
        .side(Placement::Right)
        .accessibility_label("设置")
        .open(move || Some(panel.get() == Some(Panel::Settings)))
        .on_open_change(move |event: &nsh_base::SheetEvent| {
            if let nsh_base::SheetEvent::OpenChange(false, _) = event {
                panel.set(None);
            }
        })
        .popup_style(|s| {
            s.w(px(332.))
                .h_full()
                .bg(color::card)
                .border_l(stroke::BORDER)
                .border_color(color::foreground)
        })
        .backdrop_style(|s| s.bg(|| color::inverse().opacity(0.24)))
        .child(header)
        .child(
            view()
                .flex_1()
                .min_h(px(0.))
                .child(dynamic(move || body(app.clone()).into_element())),
        )
}

pub fn reading_panel(app: Rc<State>) -> impl IntoElement {
    let close_app = app.clone();
    ui::side_panel(
        "settings-panel",
        "设置",
        "close-settings",
        false,
        move || close_app.panel.set(None),
        body(app),
    )
}

fn body(app: Rc<State>) -> impl IntoElement {
    let reading = app.reading.get();
    let format = reading.as_ref().and_then(|reader| reader.format());
    let settings = app.settings;
    let status = signal(None::<(bool, String)>);
    let clearing = signal(false);
    let epub = reading
        .as_ref()
        .filter(|_| format == Some(Format::Epub))
        .map(|r| r.epub_style);
    let pdf = reading.filter(|_| format == Some(Format::Pdf));
    let cache_index = if format.is_some() { "03" } else { "02" };
    scroll().flex_1().child(
        view()
            .p(space::S4)
            .gap(space::S5)
            .child(
                view()
                    .gap(space::S3)
                    .child(
                        ely_nsh_base::heading()
                            .variant(HeadingVariant::Section)
                            .index("01")
                            .text("外观"),
                    )
                    .child(
                        ely_nsh_base::switch()
                            .test_id("settings-theme")
                            .label("深色模式")
                            .checked(move || settings.with(|s| s.appearance == Appearance::Dark))
                            .on_change({
                                let app = app.clone();
                                move |dark: &bool| {
                                    app.configure(|s| {
                                        s.appearance = if *dark {
                                            Appearance::Dark
                                        } else {
                                            Appearance::Light
                                        };
                                    });
                                }
                            }),
                    ),
            )
            .children(epub.map(|style| {
                view()
                    .gap(space::S3)
                    .child(
                        ely_nsh_base::heading()
                            .variant(HeadingVariant::Section)
                            .index("02")
                            .text("排版"),
                    )
                    .child(font_select(style))
                    .child(number_stepper(
                        style,
                        "font-size",
                        "字号",
                        |s| s.size,
                        |s, v| s.size = v,
                        2.,
                        (12., 40.),
                    ))
                    .child(number_stepper(
                        style,
                        "line-height",
                        "行距",
                        |s| s.line_height,
                        |s, v| s.line_height = v,
                        0.1,
                        (1., 2.5),
                    ))
                    .child(number_stepper(
                        style,
                        "paragraph-gap",
                        "段距",
                        |s| s.paragraph_gap,
                        |s, v| s.paragraph_gap = v,
                        0.25,
                        (0., 3.),
                    ))
                    .child(number_stepper(
                        style,
                        "content-width",
                        "正文宽度",
                        |s| s.width,
                        |s, v| s.width = v,
                        80.,
                        (320., 1600.),
                    ))
            }))
            .children(pdf.map(|reader| {
                let mode = reader.pdf_mode;
                let stepper = pdf_zoom_stepper(reader.clone());
                view()
                    .gap(space::S3)
                    .child(
                        ely_nsh_base::heading()
                            .variant(HeadingVariant::Section)
                            .index("02")
                            .text("PDF 缩放"),
                    )
                    .child(
                        ely_nsh_base::segmented_control()
                            .test_id("pdf-fit-mode")
                            .label("适应模式")
                            .variant(SegmentedControlVariant::Outline)
                            .size(ElySize::Small)
                            .items(vec!["适合宽度".into(), "适合整页".into(), "自定义".into()])
                            .value(move || match mode.get() {
                                PdfSettings::FitWidth => 0_u32,
                                PdfSettings::FitPage => 1_u32,
                                PdfSettings::Zoom(_) => 2_u32,
                            })
                            .on_change(move |index: &u32| {
                                let next = match *index {
                                    0 => PdfSettings::FitWidth,
                                    1 => PdfSettings::FitPage,
                                    _ => PdfSettings::Zoom(reader.zoom.get_untracked()),
                                };
                                reader.set_pdf_mode(next);
                            }),
                    )
                    .child(stepper)
            }))
            .child(
                view()
                    .gap(space::S3)
                    .child(
                        ely_nsh_base::heading()
                            .variant(HeadingVariant::Section)
                            .index(cache_index)
                            .text("翻译缓存"),
                    )
                    .child(
                        ui::outline_button(
                            "clear-translation-cache",
                            "清除翻译缓存",
                            move || {
                                clearing.set(true);
                                status.set(None);
                                let reply = app.translations.clear();
                                spawn(async move {
                                    let result = reply
                                        .await
                                        .unwrap_or_else(|_| Err("翻译服务已停止。".into()));
                                    status.set(Some(match result {
                                        Ok(()) => (true, "翻译缓存已清除".into()),
                                        Err(err) => (false, err),
                                    }));
                                    clearing.set(false);
                                });
                            },
                        )
                        .disabled(clearing),
                    )
                    .child(when(
                        move || status.get().is_some(),
                        move || {
                            ely_nsh_base::status_dot()
                                .test_id("translation-cache-status")
                                .size(ElySize::Small)
                                .variant(move || match status.get() {
                                    Some((true, _)) => StatusDotVariant::Online,
                                    _ => StatusDotVariant::Busy,
                                })
                                .label(move || {
                                    SharedString::from(
                                        status.get().map(|(_, text)| text).unwrap_or_default(),
                                    )
                                })
                        },
                    )),
            ),
    )
}

fn pdf_zoom_stepper(reader: Rc<Reading>) -> impl IntoElement {
    let zoom = reader.zoom;
    ely_nsh_base::number_field()
        .test_id("pdf-zoom")
        .label("缩放比例")
        .variant(NumberFieldVariant::Stepper)
        .size(ElySize::Small)
        .range(NumberRange::new(0.25, 4.0, 0.25))
        .value(move || ui::zoom_ratio(zoom.get()))
        .on_change(move |next: &f64| {
            let rounded = (next * 100.0).round() / 100.0;
            let clamped = (rounded as f32).clamp(0.25, 4.0);
            reader.set_pdf_mode(PdfSettings::Zoom(clamped));
        })
}

fn number_stepper(
    style: Signal<EpubSettings>,
    id: &str,
    title: &'static str,
    value: fn(&EpubSettings) -> f32,
    set: fn(&mut EpubSettings, f32),
    step: f32,
    (min, max): (f32, f32),
) -> impl IntoElement {
    ely_nsh_base::number_field()
        .test_id(id)
        .label(title)
        .variant(NumberFieldVariant::Stepper)
        .size(ElySize::Small)
        .range(NumberRange::new(min as f64, max as f64, step as f64))
        .value(move || ((style.with(value) as f64) * 100.0).round() / 100.0)
        .on_change(move |next: &f64| {
            let rounded = (next * 100.0).round() / 100.0;
            let clamped = (rounded as f32).clamp(min, max);
            style.update(|s| set(s, clamped));
        })
}

fn font_select(style: Signal<EpubSettings>) -> impl IntoElement {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        let mut fonts = fontdb::Database::new();
        fonts.load_system_fonts();
        let mut names = fonts
            .faces()
            .flat_map(|f| f.families.iter().map(|(family, _)| family.clone()))
            .collect::<Vec<_>>();
        names.sort_unstable();
        names.dedup();
        names
    });
    let current = style.with_untracked(|s| s.font.clone());
    let mut items = vec![SelectItem::new(".SystemUIFont", "系统字体")];
    items.extend(
        names
            .iter()
            .map(|name| SelectItem::new(name.clone(), name.clone())),
    );
    if current != ".SystemUIFont" && !names.contains(&current) {
        items.push(SelectItem::new(current.clone(), current));
    }
    ely_nsh_base::select()
        .test_id("epub-font")
        .label("字体")
        .size(ElySize::Small)
        .items(items)
        .value(move || Some(SharedString::from(style.with(|s| s.font.clone()))))
        .on_change(move |next: &String| {
            if !next.is_empty() {
                style.update(|s| s.font.clone_from(next));
            }
        })
}
