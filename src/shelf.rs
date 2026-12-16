use crate::{
    app::{Panel, State},
    ui::{self, Glyph},
};
use ely_nsh_base::{
    AlertDialogVariant, DialogVariant, EmptyStateVariant, HeadingVariant, IconGlyph, KbdVariant,
    Size as ElySize,
    motion::state_transition,
    tokens::{color, radius, space, stroke},
};
use nsh_core::{
    element::{
        ImageSrc,
        desktop::{self, MenuItem},
    },
    prelude::*,
};
use reader_core::{Book, BookId, ShelfLayout};
use std::{cell::Cell, rc::Rc};

pub fn layout_button(app: Rc<State>) -> impl IntoElement {
    let settings = app.settings;
    ui::tool_button(
        "shelf-layout",
        "切换书架布局",
        move || {
            if settings.with(|s| s.shelf) == ShelfLayout::Cards {
                Glyph::Ely(IconGlyph::Menu)
            } else {
                Glyph::Ely(IconGlyph::Grid)
            }
        },
        move || {
            app.configure(|s| {
                s.shelf = match s.shelf {
                    ShelfLayout::Cards => ShelfLayout::List,
                    ShelfLayout::List => ShelfLayout::Cards,
                };
            });
        },
    )
    .selected(move || settings.with(|s| s.shelf == ShelfLayout::List))
}

pub fn view(app: Rc<State>) -> impl IntoElement {
    let books = app.books;
    let settings_sheet = crate::settings::shelf_sheet(app.clone());
    let width = signal(1100.);
    let layout = computed({
        let settings = app.settings;
        move || settings.with(|s| s.shelf)
    });
    nsh_core::prelude::view()
        .flex_1()
        .min_w(px(0.))
        .min_h(px(0.))
        .on_layout(move |bounds: &Bounds<Points>| width.set(bounds.size.width.0))
        .child(dynamic(move || {
            let books = books.get();
            if books.is_empty() {
                return empty_view(app.clone()).into_element();
            }
            match layout.get() {
                ShelfLayout::Cards => cards(app.clone(), width, books).into_element(),
                ShelfLayout::List => table(app.clone(), books).into_element(),
            }
        }))
        .child(settings_sheet)
}

fn empty_view(app: Rc<State>) -> impl IntoElement {
    let busy = app.busy;
    let import_files = app.clone();
    let import_folder = app.clone();
    #[cfg(target_os = "macos")]
    let modifier = "⌘";
    #[cfg(not(target_os = "macos"))]
    let modifier = "Ctrl";
    nsh_core::prelude::view()
        .flex_1()
        .items_center()
        .justify_center()
        .gap(space::S2)
        .p(space::S5)
        .child(
            ely_nsh_base::empty_state()
                .test_id("empty-import")
                .variant(EmptyStateVariant::Plate)
                .title("书架为空")
                .body("支持本地 PDF 和 EPUB，导入后保留原文件不动。")
                .action("导入文件…")
                .on_action(move || {
                    if !busy.get_untracked() {
                        import_files.choose_import(false);
                    }
                }),
        )
        .child(
            nsh_core::prelude::view()
                .flex_row()
                .items_center()
                .gap(space::S4)
                .child(
                    ui::outline_button("empty-import-folder", "导入文件夹…", move || {
                        import_folder.choose_import(true)
                    })
                    .disabled(busy),
                )
                .child(
                    ely_nsh_base::kbd()
                        .keys(vec![modifier.into(), "O".into()])
                        .action("导入文件")
                        .variant(KbdVariant::Outline)
                        .size(ElySize::Small),
                )
                .child(
                    ely_nsh_base::kbd()
                        .keys(vec![modifier.into(), "Shift".into(), "O".into()])
                        .action("导入文件夹")
                        .variant(KbdVariant::Outline)
                        .size(ElySize::Small),
                ),
        )
}

fn cards(app: Rc<State>, width: Signal<f32>, books: Vec<Book>) -> impl IntoElement {
    const INSET: f32 = 20.;
    const GAP: f32 = 16.;
    const MIN_CARD_WIDTH: f32 = 204.;

    let count = books.len();
    let columns = computed(move || {
        (((width.get() - 2. * INSET + GAP) / (MIN_CARD_WIDTH + GAP)).floor() as usize).max(1)
    });
    scroll()
        .flex_1()
        .test_id("shelf-cards")
        .child(
            nsh_core::prelude::view()
                .px(px(INSET))
                .pt(space::S4)
                .pb(space::S1)
                .child(
                    ely_nsh_base::heading()
                        .variant(HeadingVariant::Section)
                        .index(format!("{count:02}"))
                        .text("书架"),
                ),
        )
        .child(dynamic(move || {
            let columns = columns.get();
            let app = app.clone();
            let card_width = move || {
                ((width.get() - 2. * INSET - GAP * (columns - 1) as f32) / columns as f32)
                    .clamp(0., 300.)
            };
            nsh_core::prelude::view()
                .px(px(INSET))
                .pt(space::S3)
                .pb(px(INSET))
                .gap(px(GAP))
                .children(books.chunks(columns).map(move |books| {
                    nsh_core::prelude::view()
                        .flex_row()
                        .gap(px(GAP))
                        .children(books.iter().map(|book| card(app.clone(), book, card_width)))
                }))
        }))
}

fn cover(app: &State, book: &Book) -> Option<ImageSrc> {
    let filename = book.cover.as_ref()?;
    let bytes = std::fs::read(app.paths.cache.join(filename)).ok()?;
    ui::decoded_image(&bytes).map(|(src, _, _)| src)
}

fn card<F: Fn() -> f32 + 'static>(
    app: Rc<State>,
    book: &Book,
    width: F,
) -> impl IntoElement + use<F> {
    let id = book.id;
    let title = book.display_title.clone();
    let authors = authors(book);
    let date = book.metadata.year;
    let cover = cover(&app, book);
    let context_app = app.clone();
    ui::book_card_frame(width)
        .on_context_menu(move |e: &nsh_core::ContextMenuEvent| {
            menu(context_app.clone(), id, Some(e.page_position))
        })
        .child(
            state_transition(nsh_base::button())
                .test_id(&format!("cover-{}", id.0))
                .accessibility_label(Some(SharedString::from(format!("打开《{title}》"))))
                .w_full()
                .h(px(192.))
                .p(space::S2)
                .items_center()
                .justify_center()
                .rounded(radius::KEY)
                .border(stroke::HAIRLINE)
                .border_color(ui::hairline)
                .bg(color::background)
                .hover(|s| s.bg(color::muted).border_color(color::foreground))
                .active(|s| s.opacity(0.8))
                .focus_visible(|s| s.outline(stroke::FOCUS).outline_color(color::ring))
                .on_press({
                    let app = app.clone();
                    move || app.open(id)
                })
                .child(match cover {
                    Some(cover) => image(cover)
                        .w_full()
                        .h(px(176.))
                        .object_fit(nsh_core::ResizeMode::Contain)
                        .into_element(),
                    None => ui::cover_placeholder(108., 150., Some(book.format)).into_element(),
                }),
        )
        .child(
            nsh_core::prelude::view()
                .gap(px(2.))
                .child(
                    ui::book_title_button(&format!("open-{}", id.0), title.clone().into(), true, {
                        let app = app.clone();
                        move || app.open(id)
                    })
                    .w_full(),
                )
                .child(ui::muted_text(authors).truncate()),
        )
        .child(
            nsh_core::prelude::view()
                .flex_row()
                .items_center()
                .gap(space::S2)
                .pt(space::S2)
                .border_t(stroke::HAIRLINE)
                .border_color(ui::hairline)
                .child(ui::format_badge(book.format))
                .children(date.map(|year| ui::mono_muted(year.to_string())))
                .child(nsh_core::prelude::view().flex_1())
                .child(menu_button(app, id, &title)),
        )
}

fn authors(book: &Book) -> String {
    if book.metadata.authors.is_empty() {
        "作者未知".into()
    } else {
        book.metadata.authors.join("、")
    }
}

fn date(book: &Book) -> String {
    book.metadata
        .year
        .map_or_else(|| "出版年份未知".into(), |y| y.to_string())
}

fn table(app: Rc<State>, books: Vec<Book>) -> impl IntoElement {
    const FORMAT_AND_MENU_WIDTH: f32 = 128.;

    let widths = app.widths;
    scroll().horizontal().flex_1().test_id("shelf-table").child(
        nsh_core::prelude::view()
            .flex_1()
            .min_w(move || {
                px(widths.map(|width| width.get()).iter().sum::<f32>() + FORMAT_AND_MENU_WIDTH)
            })
            .child(
                nsh_core::prelude::view()
                    .flex_row()
                    .flex_shrink_0()
                    .items_center()
                    .h(px(38.))
                    .bg(color::card)
                    .border_b(stroke::BORDER)
                    .border_color(color::foreground)
                    .children(
                        ["封面", "书名", "作者", "出版年份"]
                            .into_iter()
                            .zip(widths)
                            .enumerate()
                            .map(|(index, (title, width))| column_header(index, title, width)),
                    )
                    .child(ui::mono_label("格式").px(space::S3)),
            )
            .child(scroll().flex_1().child(
                nsh_core::prelude::view().children(books.iter().map(|book| row(app.clone(), book))),
            )),
    )
}

fn column_header(index: usize, title: &'static str, width: Signal<f32>) -> impl IntoElement {
    let start = Rc::new(Cell::new((0., 0.)));
    let dragging = signal(false);
    nsh_core::prelude::view()
        .w(move || px(width.get()))
        .flex_shrink_0()
        .h_full()
        .flex_row()
        .items_center()
        .child(ui::mono_label(title).px(space::S3).flex_1())
        .child(
            state_transition(nsh_core::prelude::view())
                .test_id(&format!("resize-column-{index}"))
                .w(space::S2)
                .h_full()
                .border_r(stroke::HAIRLINE)
                .border_color(move || {
                    if dragging.get() {
                        color::accent()
                    } else {
                        ui::hairline()
                    }
                })
                .hover(|s| s.border_r(stroke::BORDER).border_color(color::accent))
                .claim_touches(TouchClaim::on_start())
                .on_responder_grant({
                    let start = start.clone();
                    move |e: &ResponderEvent| {
                        dragging.set(true);
                        start.set((e.page.x.0, width.get_untracked()));
                    }
                })
                .on_responder_move(move |e: &ResponderEvent| {
                    let (x, before) = start.get();
                    width.set((before + e.page.x.0 - x).clamp(64., 1200.));
                })
                .on_responder_release(move |_: &ResponderEvent| dragging.set(false))
                .on_responder_terminate(move |_: &ResponderEvent| dragging.set(false)),
        )
}

fn row(app: Rc<State>, book: &Book) -> impl IntoElement + use<> {
    let id = book.id;
    let w = app.widths;
    let cover = cover(&app, book);
    let row_app = app.clone();
    state_transition(nsh_core::prelude::view())
        .flex_row()
        .items_center()
        .h(px(56.))
        .border_b(stroke::HAIRLINE)
        .border_color(ui::hairline)
        .bg(color::background)
        .hover(|s| s.bg(color::card))
        .on_context_menu(move |e: &nsh_core::ContextMenuEvent| {
            menu(row_app.clone(), id, Some(e.page_position))
        })
        .child(
            nsh_core::prelude::view()
                .w(move || px(w[0].get()))
                .flex_shrink_0()
                .px(space::S3)
                .child(match cover {
                    Some(cover) => nsh_core::prelude::view()
                        .w(px(34.))
                        .h(px(44.))
                        .rounded(radius::KEY)
                        .border(stroke::HAIRLINE)
                        .border_color(ui::hairline)
                        .bg(color::card)
                        .overflow_hidden()
                        .child(
                            image(cover)
                                .w_full()
                                .h_full()
                                .object_fit(nsh_core::ResizeMode::Contain),
                        )
                        .into_element(),
                    None => ui::cover_placeholder(34., 44., None).into_element(),
                }),
        )
        .child(
            ui::book_title_button(
                &format!("open-{}", id.0),
                book.display_title.clone().into(),
                false,
                {
                    let app = app.clone();
                    move || app.open(id)
                },
            )
            .w(move || px(w[1].get()))
            .px(space::S3)
            .flex_shrink_0(),
        )
        .child(
            ui::muted_text(authors(book))
                .px(space::S3)
                .w(move || px(w[2].get()))
                .flex_shrink_0()
                .truncate(),
        )
        .child(
            ui::mono_muted(date(book))
                .px(space::S3)
                .w(move || px(w[3].get()))
                .flex_shrink_0()
                .truncate(),
        )
        .child(
            nsh_core::prelude::view()
                .pl(space::S3)
                .child(ui::format_badge(book.format)),
        )
        .child(nsh_core::prelude::view().flex_1().min_w(space::S2))
        .child(menu_button(app, id, &book.display_title).mr(space::S3))
}

fn menu_button(app: Rc<State>, id: BookId, title: &str) -> nsh_base::ButtonElement {
    ui::tool_button(
        &format!("book-menu-{}", id.0),
        "更多操作",
        || Glyph::Ely(IconGlyph::More),
        move || menu(app.clone(), id, None),
    )
    .accessibility_label(Some(SharedString::from(format!("《{title}》的更多操作"))))
}

fn menu(app: Rc<State>, id: BookId, at: Option<Point<Points>>) {
    let items = vec![
        MenuItem::new("重命名…").on_select({
            let app = app.clone();
            move || app.panel.set(Some(Panel::Rename(id)))
        }),
        MenuItem::new("删除…").on_select(move || app.panel.set(Some(Panel::Delete(id)))),
    ];
    let _answer = match at {
        Some(at) => desktop::popup_menu_at(items, at),
        None => desktop::popup_menu(items),
    };
}

pub fn rename_dialog(app: Rc<State>, id: BookId) -> Option<impl IntoElement> {
    let title = signal(app.book(id)?.display_title);
    let invalid = signal(false);
    let submit = {
        let app = app.clone();
        move |value: String| {
            if value.trim().is_empty() {
                invalid.set(true);
            } else {
                invalid.set(false);
                app.rename(id, value);
            }
        }
    };
    Some(
        ely_nsh_base::dialog()
            .open(true)
            .title("重命名书籍")
            .variant(DialogVariant::Outline)
            .size(ElySize::Small)
            .on_close({
                let app = app.clone();
                move || app.panel.set(None)
            })
            .child(ui::auto_focus_text_field(
                "rename-input",
                "书名",
                title,
                invalid,
                move || {
                    if invalid.get() {
                        SharedString::from("书名不能为空")
                    } else {
                        SharedString::default()
                    }
                },
                move |value: &str| {
                    title.set(value.to_owned());
                    if invalid.get_untracked() && !value.trim().is_empty() {
                        invalid.set(false);
                    }
                },
                {
                    let submit = submit.clone();
                    move |value: &str| submit(value.to_owned())
                },
            ))
            .child(
                nsh_core::prelude::view()
                    .flex_row()
                    .justify_end()
                    .gap(space::S2)
                    .pt(space::S2)
                    .child(ui::outline_button("cancel", "取消", {
                        let app = app.clone();
                        move || app.panel.set(None)
                    }))
                    .child(ui::accent_button("confirm-rename", "保存", move || {
                        submit(title.get_untracked())
                    })),
            ),
    )
}

pub fn delete_dialog(app: Rc<State>, id: BookId) -> Option<impl IntoElement> {
    let book = app.book(id)?;
    Some(
        ely_nsh_base::alert_dialog()
            .open(true)
            .variant(AlertDialogVariant::Danger)
            .title(format!("删除《{}》？", book.display_title))
            .body("托管副本和阅读进度将被删除，原始源文件不受影响。")
            .cancel("取消")
            .confirm("删除")
            .on_cancel({
                let app = app.clone();
                move || app.panel.set(None)
            })
            .on_confirm(move || app.delete(id)),
    )
}
