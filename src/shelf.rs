use crate::{
    app::{Catalog, Panel, State},
    ui,
};
use ely_nsh_base::{
    AlertDialogVariant, DialogVariant, IconGlyph, Size as ElySize,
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
use std::rc::Rc;

pub fn layout_button(app: Rc<State>) -> impl IntoElement {
    let settings = app.settings;
    ui::toggle_button(
        "shelf-layout",
        move || match settings.with(|s| s.shelf) {
            ShelfLayout::Cards => ("切换到列表模式", IconGlyph::Menu.into()),
            ShelfLayout::List => ("切换到卡片模式", IconGlyph::Grid.into()),
        },
        move || toggle_layout(&app),
    )
}

pub fn toggle_layout(app: &Rc<State>) {
    app.configure(|s| {
        s.shelf = match s.shelf {
            ShelfLayout::Cards => ShelfLayout::List,
            ShelfLayout::List => ShelfLayout::Cards,
        };
    });
}

pub fn content(app: Rc<State>) -> impl IntoElement {
    let books = app.books;
    let settings_sheet = crate::settings::shelf_sheet(app.clone());
    let width = signal(1100.);
    let settings = app.settings;
    let layout = computed(move || settings.with(|s| s.shelf));
    ui::fill()
        .min_w(px(0.))
        .on_layout(move |bounds: &Bounds<Points>| width.set(bounds.size.width.0))
        .child(dynamic(move || {
            let books = books.get();
            if books.ordered.is_empty() {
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
    ui::centered()
        .gap(space::S5)
        .child(ui::open_book())
        .child(ui::empty_message(
            "书架为空",
            "支持本地 PDF 和 EPUB，导入后保留原文件不动。",
        ))
        .child(view().gap(space::S2).children([false, true].map(|folder| {
            let app = app.clone();
            ui::import_button(folder, move || app.choose_import(folder)).disabled(busy)
        })))
}

fn cards(app: Rc<State>, width: Signal<f32>, books: Rc<Catalog>) -> impl IntoElement {
    const INSET: f32 = 20.;
    const GAP: f32 = 16.;
    const MIN_CARD_WIDTH: f32 = 204.;

    let count = books.ordered.len();
    let columns = computed(move || {
        (((width.get() - 2. * INSET + GAP) / (MIN_CARD_WIDTH + GAP)).floor() as usize).max(1)
    });
    scroll()
        .flex_1()
        .test_id("shelf-cards")
        .child(
            view()
                .px(px(INSET))
                .pt(space::S4)
                .pb(space::S1)
                .flex_row()
                .items_center()
                .gap(space::S2)
                .child(ui::section_title("书架"))
                .child(ui::muted_text(format!("{count} 本"))),
        )
        .child(dynamic(move || {
            let columns = columns.get();
            let app = app.clone();
            let card_width = move || {
                ((width.get() - 2. * INSET - GAP * (columns - 1) as f32) / columns as f32)
                    .clamp(0., 300.)
            };
            view()
                .px(px(INSET))
                .pt(space::S3)
                .pb(px(INSET))
                .gap(px(GAP))
                .children(books.ordered.chunks(columns).map(move |books| {
                    view()
                        .flex_row()
                        .gap(px(GAP))
                        .children(books.iter().map(|book| card(app.clone(), book, card_width)))
                }))
        }))
}

fn cover(app: &State, book: &Book) -> Option<ImageSrc> {
    let filename = book.cover.as_ref()?;
    let bytes = std::fs::read(app.paths.cache.join(filename)).ok()?;
    let img = image::load_from_memory(&bytes).ok()?.into_rgba8();
    Some(ImageSrc::rgba(img.width(), img.height(), img.into_raw()))
}

fn card<F: Fn() -> f32 + 'static>(
    app: Rc<State>,
    book: &Book,
    width: F,
) -> impl IntoElement + use<F> {
    let id = book.id;
    let title = &book.display_title;
    let cover = cover(&app, book);
    let panel = app.panel;
    let open = move || app.open(id);
    ui::book_card_frame(width)
        .on_context_menu(move |e: &nsh_core::ContextMenuEvent| {
            menu(panel, id, Some(e.page_position))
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
                .rounded(radius::MICRO)
                .border(stroke::HAIRLINE)
                .border_color(AdaptiveColor::TRANSPARENT)
                .bg(color::secondary)
                .hover(|s| s.bg(color::muted).border_color(color::border))
                .active(|s| s.opacity(0.8))
                .focus_visible(|s| s.outline(stroke::FOCUS).outline_color(color::ring))
                .on_press(open.clone())
                .child(match cover {
                    Some(cover) => image(cover)
                        .w_full()
                        .h(px(176.))
                        .object_fit(nsh_core::ResizeMode::Contain)
                        .into_element(),
                    None => ui::cover_placeholder(108., 150.).into_element(),
                }),
        )
        .child(
            view()
                .gap(px(2.))
                .child(ui::book_title_button(book, true, open).w_full())
                .child(ui::muted_text(authors(book)).truncate()),
        )
        .child(
            ui::row()
                .gap(space::S2)
                .pt(space::S2)
                .border_t(stroke::HAIRLINE)
                .border_color(ui::hairline)
                .child(ui::format_badge(book.format))
                .children(
                    book.metadata
                        .year
                        .map(|year| ui::mono_muted(year.to_string())),
                )
                .child(view().flex_1())
                .child(menu_button(panel, book)),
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

fn table(app: Rc<State>, books: Rc<Catalog>) -> impl IntoElement {
    const FORMAT_AND_MENU_WIDTH: f32 = 128.;

    let widths = app.widths;
    scroll().horizontal().flex_1().test_id("shelf-table").child(
        view()
            .flex_1()
            .min_w(move || {
                px(widths.map(|width| width.get()).iter().sum::<f32>() + FORMAT_AND_MENU_WIDTH)
            })
            .child(
                ui::row()
                    .flex_shrink_0()
                    .h(px(38.))
                    .bg(color::card)
                    .border_b(stroke::HAIRLINE)
                    .border_color(ui::hairline)
                    .children(
                        ["封面", "书名", "作者", "出版年份"]
                            .into_iter()
                            .zip(widths)
                            .enumerate()
                            .map(|(index, (title, width))| column_header(index, title, width)),
                    )
                    .child(ui::muted_text("格式").px(space::S3)),
            )
            .child(
                scroll().flex_1().child(
                    view().children(books.ordered.iter().map(|book| row(app.clone(), book))),
                ),
            ),
    )
}

fn column_header(index: usize, title: &'static str, width: Signal<f32>) -> impl IntoElement {
    let drag = signal(None::<(f32, f32)>);
    let finish = move |_: &ResponderEvent| drag.set(None);
    ui::row()
        .w(move || px(width.get()))
        .flex_shrink_0()
        .h_full()
        .child(ui::muted_text(title).px(space::S3).flex_1())
        .child(
            state_transition(view())
                .test_id(&format!("resize-column-{index}"))
                .w(space::S2)
                .h_full()
                .border_r(stroke::HAIRLINE)
                .border_color(move || {
                    if drag.get().is_some() {
                        color::accent()
                    } else {
                        ui::hairline()
                    }
                })
                .hover(|s| s.border_r(stroke::BORDER).border_color(color::accent))
                .claim_touches(TouchClaim::on_start())
                .on_responder_grant(move |e: &ResponderEvent| {
                    drag.set(Some((e.page.x.0, width.get_untracked())));
                })
                .on_responder_move(move |e: &ResponderEvent| {
                    if let Some((x, before)) = drag.get_untracked() {
                        width.set((before + e.page.x.0 - x).clamp(64., 1200.));
                    }
                })
                .on_responder_release(finish)
                .on_responder_terminate(finish),
        )
}

fn cell<E: Styled>(width: Signal<f32>, element: E) -> E {
    element
        .px(space::S3)
        .w(move || px(width.get()))
        .flex_shrink_0()
}

fn row(app: Rc<State>, book: &Book) -> impl IntoElement + use<> {
    let id = book.id;
    let w = app.widths;
    let cover = cover(&app, book);
    let panel = app.panel;
    state_transition(ui::row())
        .h(px(56.))
        .border_b(stroke::HAIRLINE)
        .border_color(ui::hairline)
        .bg(color::background)
        .hover(|s| s.bg(color::secondary))
        .on_context_menu(move |e: &nsh_core::ContextMenuEvent| {
            menu(panel, id, Some(e.page_position))
        })
        .child(
            cell(w[0], view()).child(match cover {
                Some(cover) => view()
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
                None => ui::cover_placeholder(34., 44.).into_element(),
            }),
        )
        .child(cell(
            w[1],
            ui::book_title_button(book, false, move || app.open(id)),
        ))
        .child(cell(w[2], ui::muted_text(authors(book)).truncate()))
        .child(cell(w[3], ui::mono_muted(date(book)).truncate()))
        .child(view().pl(space::S3).child(ui::format_badge(book.format)))
        .child(view().flex_1().min_w(space::S2))
        .child(menu_button(panel, book).mr(space::S3))
}

fn menu_button(panel: Signal<Option<Panel>>, book: &Book) -> nsh_base::ButtonElement {
    let id = book.id;
    let title = &book.display_title;
    ui::tool_button(
        &format!("book-menu-{}", id.0),
        "更多操作",
        IconGlyph::More,
        move || menu(panel, id, None),
    )
    .accessibility_label(Some(SharedString::from(format!("《{title}》的更多操作"))))
}

fn menu(panel: Signal<Option<Panel>>, id: BookId, at: Option<Point<Points>>) {
    let items = vec![
        MenuItem::new("重命名…").on_select(move || panel.set(Some(Panel::Rename(id)))),
        MenuItem::new("删除…").on_select(move || panel.set(Some(Panel::Delete(id)))),
    ];
    let _answer = match at {
        Some(at) => desktop::popup_menu_at(items, at),
        None => desktop::popup_menu(items),
    };
}

pub fn rename_dialog(app: Rc<State>, id: BookId) -> Option<impl IntoElement> {
    let title = signal(app.book(id)?.display_title);
    let invalid = signal(false);
    let panel = app.panel;
    let cancel = move || panel.set(None);
    let submit = move |value: &String| {
        let empty = value.trim().is_empty();
        invalid.set(empty);
        if !empty {
            app.rename(id, value.clone());
        }
    };
    let field = ely_nsh_base::text_field()
        .test_id("rename-input")
        .label("书名")
        .value(move || SharedString::from(title.get()))
        .invalid(invalid)
        .on_change(move |value: &String| {
            title.set(value.clone());
            if !value.trim().is_empty() {
                invalid.set(false);
            }
        })
        .on_submit(submit.clone());
    Some(
        ely_nsh_base::dialog()
            .open(true)
            .title("重命名书籍")
            .variant(DialogVariant::Outline)
            .size(ElySize::Small)
            .on_close(cancel)
            .child(view().gap(space::S1).child(field).child(when(invalid, || {
                ui::muted_text("书名不能为空").text_color(color::destructive)
            })))
            .child(
                view()
                    .flex_row()
                    .justify_end()
                    .gap(space::S2)
                    .pt(space::S2)
                    .child(ui::outline_button("cancel", "取消", cancel))
                    .child(ui::accent_button("confirm-rename", "保存", move || {
                        submit(&title.get_untracked())
                    })),
            ),
    )
}

pub fn delete_dialog(app: Rc<State>, id: BookId) -> Option<impl IntoElement> {
    let panel = app.panel;
    let book = app.book(id)?;
    Some(
        ely_nsh_base::alert_dialog()
            .open(true)
            .variant(AlertDialogVariant::Danger)
            .title(format!("删除《{}》？", book.display_title))
            .body("托管副本和阅读进度将被删除，原始源文件不受影响。")
            .cancel("取消")
            .confirm("删除")
            .on_cancel(move || panel.set(None))
            .on_confirm(move || app.delete(id)),
    )
}
