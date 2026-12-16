use crate::{
    app::{self, Panel, State},
    ui,
};
use nsh_base::{SelectEntry, SelectItem, select, theme};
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
    nsh_base::sheet()
        .side(Placement::Right)
        .accessibility_label("设置")
        .open(move || Some(panel.get() == Some(Panel::Settings)))
        .on_open_change(move |event: &nsh_base::SheetEvent| {
            if let nsh_base::SheetEvent::OpenChange(false, _) = event {
                panel.set(None);
            }
        })
        .backdrop_style(|s| s.bg(|| ely_nsh_base::tokens::color::inverse().opacity(0.16)))
        .child(dynamic(move || view(app.clone()).into_element()))
}

pub fn view(app: Rc<State>) -> impl IntoElement {
    let format = app::format_of(&app);
    let settings = app.settings;
    let status = signal(None::<String>);
    let clearing = signal(false);
    let fonts = (format == Some(Format::Epub)).then(|| font_select(app.clone()));
    ui::panel()
        .border_l_1()
        .test_id("settings-panel")
        .child(
            ui::toolbar()
                .child(ui::label("设置").flex_1().app_class("font-semibold"))
                .child(ui::action("close-settings", "关闭", {
                    let app = app.clone();
                    move || app.panel.set(None)
                })),
        )
        .child(
            scroll().flex_1().child(
                nsh_core::prelude::view()
                    .p_4()
                    .gap_3()
                    .child(
                        nsh_core::prelude::view()
                            .gap_2()
                            .pb_4()
                            .border_b_1()
                            .border_color(ui::rule)
                            .child(ui::secondary("外观"))
                            .child(ui::appearance_switch(
                                move || settings.with(|s| s.appearance == Appearance::Dark),
                                {
                                    let app = app.clone();
                                    move |dark| {
                                        app.configure(|s| {
                                            s.appearance = if *dark {
                                                Appearance::Dark
                                            } else {
                                                Appearance::Light
                                            };
                                        });
                                    }
                                },
                            )),
                    )
                    .when(format == Some(Format::Epub), |panel| {
                        panel
                            .child(ui::secondary("字体"))
                            .children(fonts)
                            .child(number(
                                app.clone(),
                                "font-size",
                                "字号",
                                |s| s.epub.size,
                                |s, v| s.epub.size = v,
                                2.,
                                (12., 40.),
                            ))
                            .child(number(
                                app.clone(),
                                "line-height",
                                "行距",
                                |s| s.epub.line_height,
                                |s, v| s.epub.line_height = v,
                                0.1,
                                (1., 2.5),
                            ))
                            .child(number(
                                app.clone(),
                                "paragraph-gap",
                                "段距",
                                |s| s.epub.paragraph_gap,
                                |s, v| s.epub.paragraph_gap = v,
                                0.25,
                                (0., 3.),
                            ))
                            .child(number(
                                app.clone(),
                                "content-width",
                                "正文宽度",
                                |s| s.epub.width,
                                |s, v| s.epub.width = v,
                                80.,
                                (320., 1600.),
                            ))
                    })
                    .when(format == Some(Format::Pdf), |panel| {
                        panel
                            .child(ui::secondary("PDF 缩放"))
                            .child(pdf_fit(
                                app.clone(),
                                "fit-width",
                                "适合宽度",
                                PdfSettings::FitWidth,
                            ))
                            .child(pdf_fit(
                                app.clone(),
                                "fit-page",
                                "适合整页",
                                PdfSettings::FitPage,
                            ))
                            .child(number(
                                app.clone(),
                                "pdf-zoom",
                                "缩放比例",
                                |s| match s.pdf {
                                    PdfSettings::Zoom(z) => z,
                                    _ => 1.,
                                },
                                |s, v| s.pdf = PdfSettings::Zoom(v),
                                0.25,
                                (0.25, 4.),
                            ))
                    })
                    .child(ui::secondary("翻译缓存"))
                    .child(
                        ui::action("clear-translation-cache", "清除翻译缓存", move || {
                            clearing.set(true);
                            status.set(None);
                            let reply = app.translations.clear();
                            spawn(async move {
                                let result = reply
                                    .await
                                    .unwrap_or_else(|_| Err("翻译服务已停止。".into()));
                                status.set(Some(
                                    result.err().unwrap_or_else(|| "翻译缓存已清除".into()),
                                ));
                                clearing.set(false);
                            });
                        })
                        .disabled(clearing),
                    )
                    .child(when(
                        move || status.get().is_some(),
                        move || {
                            ui::label(move || status.get().unwrap_or_default())
                                .test_id("translation-cache-status")
                        },
                    )),
            ),
        )
}

pub fn pdf_fit(
    app: Rc<State>,
    id: &str,
    title: &'static str,
    mode: PdfSettings,
) -> nsh_base::ButtonElement {
    let settings = app.settings;
    ui::action(id, title, move || app.configure(|s| s.pdf = mode))
        .selected(move || settings.with(|s| s.pdf) == mode)
}

fn number(
    app: Rc<State>,
    id: &str,
    title: &str,
    value: fn(&Settings) -> f32,
    set: fn(&mut Settings, f32),
    step: f32,
    (min, max): (f32, f32),
) -> impl IntoElement {
    let settings = app.settings;
    let change = move |app: &Rc<State>, delta: f32| {
        app.configure(|s| set(s, (value(s) + delta).clamp(min, max)));
    };
    ui::toolbar_group()
        .py_1()
        .border_b_1()
        .border_color(ui::rule)
        .child(ui::label(title.to_owned()).flex_1())
        .child(
            ui::tool(
                &format!("{id}-minus"),
                format!("减小{title}"),
                || ui::Icon::Minus,
                {
                    let app = app.clone();
                    move || change(&app, -step)
                },
            )
            .disabled(move || settings.with(value) <= min),
        )
        .child(ui::label(move || format!("{:.2}", settings.with(value))).w(px(50.)))
        .child(
            ui::tool(
                &format!("{id}-plus"),
                format!("增大{title}"),
                || ui::Icon::Plus,
                move || change(&app, step),
            )
            .disabled(move || settings.with(value) >= max),
        )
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
    select()
        .test_id("epub-font")
        .accessibility_label("字体")
        .items(items)
        .value(move || Some(SharedString::from(settings.with(|s| s.epub.font.clone()))))
        .on_change(move |next: &Option<SharedString>| {
            if let Some(font) = next {
                app.configure(|s| s.epub.font = font.to_string());
            }
        })
        .popup_style(|s| {
            s.p_1()
                .rounded(|| theme().radius)
                .border_1()
                .border_color(|| theme().border)
                .bg(|| theme().popover)
                .shadow_md()
        })
        .item_class("rounded-md focus:bg-accent selected:font-medium")
        .render_item(|item: &SelectEntry| ui::label(item.title.clone()).px_2().py_1())
        .trigger(
            nsh_core::prelude::view()
                .h_9()
                .px_3()
                .justify_center()
                .rounded(|| theme().radius)
                .border_1()
                .border_color(|| theme().input)
                .child(ui::label(move || {
                    settings.with(|s| {
                        if s.epub.font == ".SystemUIFont" {
                            "系统字体".into()
                        } else {
                            s.epub.font.clone()
                        }
                    })
                })),
        )
}
