use crate::{
    app::{self, Panel, State},
    ui,
};
use ely_nsh_base::{
    HeadingVariant, IconButtonVariant, IconGlyph, NumberFieldVariant, NumberRange,
    SegmentedControlVariant, SelectItem, Size as ElySize, StatusDotVariant,
    tokens::{color, size, space, stroke},
};
use nsh_core::prelude::*;
use reader_core::{Appearance, Format, PdfSettings, Settings};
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
    let format = app::format_of(&app);
    let settings = app.settings;
    let status = signal(None::<(bool, String)>);
    let clearing = signal(false);
    let fonts = (format == Some(Format::Epub)).then(|| font_select(app.clone()));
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
                            .on("深色")
                            .off("浅色")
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
            .when(format == Some(Format::Epub), |panel| {
                panel.child(
                    view()
                        .gap(space::S3)
                        .child(
                            ely_nsh_base::heading()
                                .variant(HeadingVariant::Section)
                                .index("02")
                                .text("排版"),
                        )
                        .children(fonts)
                        .child(number_stepper(
                            app.clone(),
                            "font-size",
                            "字号",
                            |s| s.epub.size,
                            |s, v| s.epub.size = v,
                            2.,
                            (12., 40.),
                        ))
                        .child(number_stepper(
                            app.clone(),
                            "line-height",
                            "行距",
                            |s| s.epub.line_height,
                            |s, v| s.epub.line_height = v,
                            0.1,
                            (1., 2.5),
                        ))
                        .child(number_stepper(
                            app.clone(),
                            "paragraph-gap",
                            "段距",
                            |s| s.epub.paragraph_gap,
                            |s, v| s.epub.paragraph_gap = v,
                            0.25,
                            (0., 3.),
                        ))
                        .child(number_stepper(
                            app.clone(),
                            "content-width",
                            "正文宽度",
                            |s| s.epub.width,
                            |s, v| s.epub.width = v,
                            80.,
                            (320., 1600.),
                        )),
                )
            })
            .when(format == Some(Format::Pdf), |panel| {
                let seg_app = app.clone();
                panel.child(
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
                                .value(move || match settings.with(|s| s.pdf) {
                                    PdfSettings::FitWidth => 0_u32,
                                    PdfSettings::FitPage => 1_u32,
                                    PdfSettings::Zoom(_) => 2_u32,
                                })
                                .on_change(move |index: &u32| {
                                    let current_zoom = seg_app
                                        .reading
                                        .get_untracked()
                                        .map(|r| r.zoom.get_untracked())
                                        .unwrap_or(1.0)
                                        .clamp(0.25, 4.0);
                                    let next = match *index {
                                        0 => PdfSettings::FitWidth,
                                        1 => PdfSettings::FitPage,
                                        _ => PdfSettings::Zoom(current_zoom),
                                    };
                                    seg_app.configure(|s| s.pdf = next);
                                }),
                        )
                        .child(pdf_zoom_stepper(app.clone())),
                )
            })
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

fn pdf_zoom_stepper(app: Rc<State>) -> impl IntoElement {
    let settings = app.settings;
    let reading = app.reading;
    ely_nsh_base::number_field()
        .test_id("pdf-zoom")
        .label("缩放比例")
        .variant(NumberFieldVariant::Stepper)
        .size(ElySize::Small)
        .range(NumberRange::new(0.25, 4.0, 0.25))
        .value(move || {
            let live = match settings.with(|s| s.pdf) {
                PdfSettings::Zoom(z) => z,
                _ => reading
                    .get()
                    .map(|session| session.zoom.get())
                    .unwrap_or(1.0),
            };
            ui::zoom_ratio(live)
        })
        .on_change(move |next: &f64| {
            let rounded = (next * 100.0).round() / 100.0;
            let clamped = (rounded as f32).clamp(0.25, 4.0);
            app.configure(|s| s.pdf = PdfSettings::Zoom(clamped));
        })
}

fn number_stepper(
    app: Rc<State>,
    id: &str,
    title: &'static str,
    value: fn(&Settings) -> f32,
    set: fn(&mut Settings, f32),
    step: f32,
    (min, max): (f32, f32),
) -> impl IntoElement {
    let settings = app.settings;
    ely_nsh_base::number_field()
        .test_id(id)
        .label(title)
        .variant(NumberFieldVariant::Stepper)
        .size(ElySize::Small)
        .range(NumberRange::new(min as f64, max as f64, step as f64))
        .value(move || ((settings.with(value) as f64) * 100.0).round() / 100.0)
        .on_change(move |next: &f64| {
            let rounded = (next * 100.0).round() / 100.0;
            let clamped = (rounded as f32).clamp(min, max);
            app.configure(|s| set(s, clamped));
        })
}

fn font_select(app: Rc<State>) -> impl IntoElement {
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
    let settings = app.settings;
    let current = settings.with_untracked(|s| s.epub.font.clone());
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
        .value(move || Some(SharedString::from(settings.with(|s| s.epub.font.clone()))))
        .on_change(move |next: &String| {
            if !next.is_empty() {
                let font = next.clone();
                app.configure(|s| s.epub.font = font);
            }
        })
}
