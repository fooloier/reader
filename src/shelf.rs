use crate::{
    app::{Panel, State},
    ui::{self, Icon},
};
use nsh_base::theme;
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
    ui::tool(
        "shelf-layout",
        "切换书架布局",
        move || {
            if settings.with(|s| s.shelf) == ShelfLayout::Cards {
                Icon::List
            } else {
                Icon::Cards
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
                let app = app.clone();
                let busy = app.busy;
                return nsh_core::prelude::view()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(ui::cover_placeholder(64., 84., 26.))
                    .child(ui::heading("书架为空"))
                    .child(ui::secondary("支持 PDF 和 EPUB"))
                    .child(
                        ui::primary_button("empty-import", "导入文件…", move || {
                            app.choose_import(false)
                        })
                        .disabled(busy),
                    )
                    .into_element();
            }
            match layout.get() {
                ShelfLayout::Cards => cards(app.clone(), width, books).into_element(),
                ShelfLayout::List => table(app.clone(), books).into_element(),
            }
        }))
        .child(settings_sheet)
}

fn cards(app: Rc<State>, width: Signal<f32>, books: Vec<Book>) -> impl IntoElement {
    const INSET: f32 = 16.;
    const GAP: f32 = 16.;
    const MIN_CARD_WIDTH: f32 = 200.;

    let columns = computed(move || {
        (((width.get() - 2. * INSET + GAP) / (MIN_CARD_WIDTH + GAP)).floor() as usize).max(1)
    });
    scroll()
        .flex_1()
        .test_id("shelf-cards")
        .child(dynamic(move || {
            let columns = columns.get();
            let app = app.clone();
            let card_width = move || {
                ((width.get() - 2. * INSET - GAP * (columns - 1) as f32) / columns as f32)
                    .clamp(0., 300.)
            };
            nsh_core::prelude::view()
                .p(px(INSET))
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
    nsh_core::prelude::view()
        .w(move || px(width()))
        .flex_shrink_0()
        .p_3()
        .gap_2()
        .rounded_lg()
        .border_1()
        .border_color(ui::rule)
        .bg(|| theme().card)
        .child(
            nsh_base::button()
                .test_id(&format!("cover-{}", id.0))
                .accessibility_label(Some(SharedString::from(format!("打开《{title}》"))))
                .w_full()
                .h(px(196.))
                .items_center()
                .justify_center()
                .rounded_md()
                .bg(|| theme().foreground.opacity(0.07))
                .hover(|s| s.bg(|| theme().accent.opacity(0.12)))
                .active(|s| s.opacity(0.75))
                .focus_visible(|s| s.outline(px(2.)).outline_color(|| theme().ring))
                .transition_colors()
                .duration(ely_nsh_base::motion::duration(
                    ely_nsh_base::tokens::motion::FAST,
                ))
                .on_press({
                    let app = app.clone();
                    move || app.open(id)
                })
                .child(match cover {
                    Some(cover) => image(cover)
                        .w_full()
                        .h(px(180.))
                        .object_fit(nsh_core::ResizeMode::Contain)
                        .into_element(),
                    None => ui::cover_placeholder(106., 148., 32.).into_element(),
                }),
        )
        .child(
            nsh_core::prelude::view()
                .child(
                    ui::book_title(&format!("open-{}", id.0), title.clone().into(), true, {
                        let app = app.clone();
                        move || app.open(id)
                    })
                    .w_full(),
                )
                .child(ui::secondary(authors).truncate()),
        )
        .child(
            nsh_core::prelude::view()
                .flex_row()
                .items_center()
                .gap_2()
                .border_t_1()
                .border_color(ui::rule)
                .child(ui::format_badge(book.format))
                .children(date.map(|year| ui::secondary(year.to_string())))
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
    const FORMAT_AND_MENU_WIDTH: f32 = 112.;

    let widths = app.widths;
    scroll().horizontal().flex_1().test_id("shelf-table").child(
        nsh_core::prelude::view()
            .flex_1()
            .min_w(move || {
                px(widths.map(|width| width.get()).iter().sum::<f32>() + FORMAT_AND_MENU_WIDTH)
            })
            .child(
                ui::toolbar()
                    .gap_0()
                    .px_0()
                    .children(
                        ["封面", "书名", "作者", "出版年份"]
                            .into_iter()
                            .zip(widths)
                            .enumerate()
                            .map(|(index, (title, width))| column_header(index, title, width)),
                    )
                    .child(ui::label("格式").px_3()),
            )
            .child(scroll().flex_1().child(
                nsh_core::prelude::view().children(books.iter().map(|book| row(app.clone(), book))),
            )),
    )
}

fn column_header(index: usize, title: &'static str, width: Signal<f32>) -> impl IntoElement {
    let start = Rc::new(Cell::new((0., 0.)));
    nsh_core::prelude::view()
        .w(move || px(width.get()))
        .flex_shrink_0()
        .h_9()
        .flex_row()
        .items_center()
        .child(ui::label(title).px_3().flex_1())
        .child(
            nsh_core::prelude::view()
                .test_id(&format!("resize-column-{index}"))
                .w_2()
                .h_full()
                .border_r_1()
                .border_color(ui::rule)
                .claim_touches(TouchClaim::on_start())
                .on_responder_grant({
                    let start = start.clone();
                    move |e: &ResponderEvent| start.set((e.page.x.0, width.get_untracked()))
                })
                .on_responder_move(move |e: &ResponderEvent| {
                    let (x, before) = start.get();
                    width.set((before + e.page.x.0 - x).clamp(64., 1200.));
                }),
        )
}

fn row(app: Rc<State>, book: &Book) -> impl IntoElement + use<> {
    let id = book.id;
    let w = app.widths;
    let cover = cover(&app, book);
    let row_app = app.clone();
    nsh_core::prelude::view()
        .flex_row()
        .items_center()
        .h(px(52.))
        .border_b_1()
        .border_color(ui::rule)
        .hover(|s| s.bg(|| theme().foreground.opacity(0.04)))
        .on_context_menu(move |e: &nsh_core::ContextMenuEvent| {
            menu(row_app.clone(), id, Some(e.page_position))
        })
        .child(
            nsh_core::prelude::view()
                .w(move || px(w[0].get()))
                .flex_shrink_0()
                .px_3()
                .child(match cover {
                    Some(cover) => image(cover)
                        .w(px(34.))
                        .h(px(42.))
                        .object_fit(nsh_core::ResizeMode::Contain)
                        .into_element(),
                    None => ui::cover_placeholder(34., 42., 16.).into_element(),
                }),
        )
        .child(
            ui::book_title(
                &format!("open-{}", id.0),
                book.display_title.clone().into(),
                false,
                {
                    let app = app.clone();
                    move || app.open(id)
                },
            )
            .w(move || px(w[1].get()))
            .px_3()
            .flex_shrink_0(),
        )
        .child(
            ui::secondary(authors(book))
                .px_3()
                .w(move || px(w[2].get()))
                .flex_shrink_0()
                .truncate(),
        )
        .child(
            ui::secondary(date(book))
                .px_3()
                .w(move || px(w[3].get()))
                .flex_shrink_0()
                .truncate(),
        )
        .child(
            nsh_core::prelude::view()
                .pl_3()
                .child(ui::format_badge(book.format)),
        )
        .child(nsh_core::prelude::view().flex_1().min_w(px(8.)))
        .child(menu_button(app, id, &book.display_title).mr_3())
}

fn menu_button(app: Rc<State>, id: BookId, title: &str) -> nsh_base::ButtonElement {
    ui::tool(
        &format!("book-menu-{}", id.0),
        "更多操作",
        || Icon::More,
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
    Some(
        nsh_base::dialog()
            .on_cancel({
                let app = app.clone();
                move || app.panel.set(None)
            })
            .child(
                nsh_core::prelude::view()
                    .p_5()
                    .gap_3()
                    .bg(|| theme().background)
                    .child(ui::label("重命名书籍").app_class("font-semibold"))
                    .child(
                        nsh_core::element::input()
                            .test_id("rename-input")
                            .label("书名")
                            .auto_focus(true)
                            .default_value(title.get_untracked())
                            .h_9()
                            .px_2()
                            .border_1()
                            .border_color(|| theme().input)
                            .on_change(move |value: &str| title.set(value.to_owned()))
                            .on_submit({
                                let app = app.clone();
                                move |value: &str| app.rename(id, value.to_owned())
                            }),
                    )
                    .child(
                        nsh_core::prelude::view()
                            .flex_row()
                            .justify_end()
                            .gap_2()
                            .child(ui::outline_button("cancel", "取消", {
                                let app = app.clone();
                                move || app.panel.set(None)
                            }))
                            .child(ui::primary_button("confirm-rename", "保存", move || {
                                app.rename(id, title.get_untracked())
                            })),
                    ),
            ),
    )
}

pub fn delete_dialog(app: Rc<State>, id: BookId) -> Option<impl IntoElement> {
    let book = app.book(id)?;
    Some(
        nsh_base::dialog()
            .on_cancel({
                let app = app.clone();
                move || app.panel.set(None)
            })
            .child(
                nsh_core::prelude::view()
                    .p_5()
                    .gap_3()
                    .bg(|| theme().background)
                    .child(
                        ui::label(format!("删除《{}》？", book.display_title))
                            .app_class("font-semibold"),
                    )
                    .child(ui::secondary("托管副本和阅读进度将被删除。"))
                    .child(
                        nsh_core::prelude::view()
                            .flex_row()
                            .justify_end()
                            .gap_2()
                            .child(ui::outline_button("cancel", "取消", {
                                let app = app.clone();
                                move || app.panel.set(None)
                            }))
                            .child(ui::primary_button("confirm-delete", "删除", move || {
                                app.delete(id)
                            })),
                    ),
            ),
    )
}
