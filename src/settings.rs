use crate::{
    app::{Panel, State},
    reading::Reading,
    ui,
};
use ely_nsh_base::{
    NumberFieldVariant, NumberRange, SegmentedControlVariant, SelectItem, Size as ElySize,
    StatusDotVariant,
    tokens::{color, space, stroke},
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
    let header = ui::panel_header("设置", "close-settings", move || panel.set(None));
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
                .border_l(stroke::HAIRLINE)
                .border_color(ui::hairline)
        })
        .backdrop_style(|s| s.bg(|| color::inverse().opacity(0.24)))
        .child(header)
        .child(ui::fill().child(dynamic(move || body(app.clone()).into_element())))
}

pub fn reading_panel(app: Rc<State>) -> impl IntoElement {
    let panel = app.panel;
    ui::side_panel(
        "settings-panel",
        "设置",
        "close-settings",
        false,
        move || panel.set(None),
        body(app),
    )
}

fn section(label: &'static str) -> View {
    view().gap(space::S3).child(ui::section_title(label))
}

fn body(app: Rc<State>) -> impl IntoElement {
    let settings = app.settings;
    let service = app.translations.clone();
    let theme = ely_nsh_base::switch()
        .test_id("settings-theme")
        .label("深色模式")
        .checked(move || settings.with(|s| s.appearance == Appearance::Dark));
    let controls = app.reading.get().and_then(|reader| {
        Some(match reader.format()? {
            Format::Epub => typography(reader.epub_style),
            Format::Pdf => pdf_controls(reader),
        })
    });
    scroll().flex_1().child(
        view()
            .p(space::S4)
            .gap(space::S5)
            .child(section("外观").child(theme.on_change(move |dark: &bool| {
                let appearance = if *dark {
                    Appearance::Dark
                } else {
                    Appearance::Light
                };
                app.configure(|s| s.appearance = appearance);
            })))
            .children(controls)
            .child(cache_controls(service)),
    )
}

fn typography(style: Signal<EpubSettings>) -> View {
    macro_rules! field {
        ($name:ident, $id:literal, $label:literal, $range:expr) => {
            stepper(
                $id,
                $label,
                $range,
                move || (f64::from(style.with(|s| s.$name)) * 100.).round() / 100.,
                move |value| style.update(|s| s.$name = value),
            )
        };
    }
    section("排版")
        .child(font_select(style))
        .child(field!(size, "font-size", "字号", (12., 40., 2.)))
        .child(field!(line_height, "line-height", "行距", (1., 2.5, 0.1)))
        .child(field!(
            paragraph_gap,
            "paragraph-gap",
            "段距",
            (0., 3., 0.25)
        ))
        .child(field!(
            width,
            "content-width",
            "正文宽度",
            (320., 1600., 80.)
        ))
}

fn pdf_controls(reader: Rc<Reading>) -> View {
    use PdfSettings::*;
    let mode = reader.pdf_mode;
    let zoom = reader.zoom;
    let custom = reader.clone();
    let scale = stepper(
        "pdf-zoom",
        "缩放比例",
        (0.25, 4., 0.25),
        move || ui::zoom_ratio(zoom.get()),
        move |z| custom.set_pdf_mode(Zoom(z)),
    );
    let fit = ely_nsh_base::segmented_control()
        .test_id("pdf-fit-mode")
        .label("适应模式")
        .variant(SegmentedControlVariant::Outline)
        .size(ElySize::Small)
        .items(vec!["适合宽度".into(), "适合整页".into(), "自定义".into()])
        .value(move || match mode.get() {
            FitWidth => 0_u32,
            FitPage => 1,
            Zoom(_) => 2,
        })
        .on_change(move |index: &u32| {
            reader.set_pdf_mode(match *index {
                0 => FitWidth,
                1 => FitPage,
                _ => Zoom(zoom.get_untracked()),
            });
        });
    section("PDF 缩放").child(fit).child(scale)
}

fn stepper(
    id: &str,
    title: &'static str,
    (min, max, step): (f32, f32, f32),
    value: impl Fn() -> f64 + 'static,
    set: impl Fn(f32) + 'static,
) -> impl IntoElement {
    ely_nsh_base::number_field()
        .test_id(id)
        .label(title)
        .variant(NumberFieldVariant::Stepper)
        .size(ElySize::Small)
        .range(NumberRange::new(min as f64, max as f64, step as f64))
        .value(value)
        .on_change(move |next: &f64| {
            let rounded = (next * 100.0).round() / 100.0;
            set((rounded as f32).clamp(min, max));
        })
}

fn cache_controls(service: reader_runtime::translation::TranslationService) -> View {
    let clearing = signal(false);
    let status = signal(None::<Result<(), String>>);
    let clear = ui::outline_button("clear-translation-cache", "清除翻译缓存", move || {
        clearing.set(true);
        status.set(None);
        let reply = service.clear();
        spawn(async move {
            status.set(Some(
                reply
                    .await
                    .unwrap_or_else(|_| Err("翻译服务已停止。".into())),
            ));
            clearing.set(false);
        });
    });
    section("翻译缓存")
        .child(clear.disabled(clearing))
        .child(dynamic(move || {
            let (variant, label) = match status.get()? {
                Ok(()) => (StatusDotVariant::Online, "翻译缓存已清除".to_owned()),
                Err(err) => (StatusDotVariant::Busy, err),
            };
            Some(
                ely_nsh_base::status_dot()
                    .test_id("translation-cache-status")
                    .size(ElySize::Small)
                    .variant(variant)
                    .label(label),
            )
        }))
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
