use super::{
    Document, Reading,
    translation::word::{marked_sentence, selected_word},
};
use crate::ui;
use ely_nsh_base::tokens::{color, space};
use nsh_base::{
    text_view::{Parser, PartStyle, TextViewLinkPressEvent, TextViewStyles, text_view},
    theme,
};
use nsh_core::{
    element::{ImageSrc, ScrollEvent, TextSelectionEvent},
    prelude::*,
};
use reader_runtime::epub::EpubBook;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::Arc,
};

struct Pane {
    book: Arc<Document>,
    chapter: usize,
    reader: Rc<Reading>,
    scroll: ElementRef,
    selectable: ElementRef,
    tops: RefCell<Vec<Option<f32>>>,
    offset: Cell<f32>,
    width: Cell<f32>,
    pending: Cell<Option<usize>>,
    release: Cell<Option<Point<Points>>>,
    pressed_block: Cell<Option<usize>>,
    plain: Vec<(usize, String)>,
    images: RefCell<HashMap<String, Option<ImageSrc>>>,
}

impl Pane {
    fn book(&self) -> &EpubBook {
        let Document::Epub(book) = self.book.as_ref() else {
            unreachable!()
        };
        book
    }

    fn restore(&self) {
        let Some(index) = self.pending.get() else {
            return;
        };
        let Some(y) = self.tops.borrow().get(index).copied().flatten() else {
            return;
        };
        self.scroll.scroll_to_offset(px(y.max(0.)), false);
    }

    fn current(&self) -> usize {
        self.pending.get().unwrap_or_else(|| {
            self.tops
                .borrow()
                .partition_point(|top| top.is_some_and(|top| top <= self.offset.get() + 1.))
                .saturating_sub(1)
        })
    }

    fn scrolled(&self, e: &ScrollEvent) {
        let previous = self.offset.replace(e.offset.y.0);
        if let Some(index) = self.pending.get()
            && let Some(y) = self.tops.borrow().get(index).copied().flatten()
            && (y.min((e.content_size.height.0 - e.size.height.0).max(0.)) - e.offset.y.0).abs()
                < 2.
        {
            self.pending.set(None);
        }
        if (previous - e.offset.y.0).abs() > 0.5 {
            self.invalidate();
        }
        self.record(self.current());
    }

    fn record(&self, index: usize) {
        self.reader.record_epub(self.book(), self.chapter, index);
    }

    fn navigate(&self, href: &str) {
        if let Some((chapter, block)) = self.book().destination(href) {
            self.reader.jump(chapter, block);
        }
    }

    fn invalidate(&self) {
        self.release.set(None);
        self.pressed_block.set(None);
        self.reader.translation.invalidate();
    }

    fn word_context(&self, event: &TextSelectionEvent) -> Option<String> {
        let word = selected_word(&event.text)?;
        let leading = event.text[..event.text.find(word)?].encode_utf16().count();
        let start = event.start.map(|i| i as usize + leading);
        let index = self.pressed_block.get().or_else(|| {
            let start = start?;
            self.plain
                .partition_point(|(base, _)| *base <= start)
                .checked_sub(1)
        })?;
        let (base, text) = self.plain.get(index)?;
        let mut positions = text.match_indices(word).map(|(i, _)| i);
        let first = positions.next()?;
        if self.pressed_block.get().is_some() && positions.next().is_none() {
            return marked_sentence(text, first, word);
        }
        let offset = start?.checked_sub(*base)?;
        let mut units = 0;
        let (at, _) = text.char_indices().find(|(_, c)| {
            let found = units == offset;
            units += c.len_utf16();
            found
        })?;
        marked_sentence(text, at, word)
    }

    fn released(&self, point: Point<Points>) {
        if !self.reader.translation.covers(point) {
            self.release.set(Some(point));
            self.reader.translation.release(point);
        }
    }

    fn image(&self, uri: &str) -> Option<ImageSrc> {
        self.images
            .borrow_mut()
            .entry(uri.to_owned())
            .or_insert_with(|| {
                let bytes = self.book().images.get(uri)?;
                if uri.to_ascii_lowercase().ends_with(".svg") {
                    return std::str::from_utf8(bytes).ok().map(ImageSrc::svg_markup);
                }
                ui::decoded_image(bytes).map(|(src, _, _)| src)
            })
            .clone()
    }
}

pub fn pane(reader: Rc<Reading>, book: Arc<Document>) -> impl IntoElement {
    let navigation = reader.navigation;
    let chapter = computed(move || navigation.get().1);
    dynamic(move || {
        let index = chapter.get();
        let style = reader.epub_style.get();
        let Document::Epub(epub) = book.as_ref() else {
            unreachable!()
        };
        let (initial_epoch, _, jump) = navigation.get_untracked();
        let current = reader.position.get_untracked();
        let anchor = if current.0 == index { current.1 } else { jump };
        let parser = Parser::new();
        let gap = 16. * style.paragraph_gap;
        let mut plain = Vec::new();
        let mut offset = 0;
        let documents = epub.chapters[index]
            .blocks
            .iter()
            .map(|block| {
                let document = parser.markdown(&block.markdown);
                let text = document.plain_text();
                if !text.is_empty() && offset > 0 {
                    offset += if gap >= nsh_core::selection::BLOCK_BREAK.0 {
                        2
                    } else {
                        1
                    };
                }
                let length = text.encode_utf16().count();
                plain.push((offset, text));
                offset += length;
                document
            })
            .collect::<Vec<_>>();
        let pane = Rc::new(Pane {
            book: book.clone(),
            chapter: index,
            reader: reader.clone(),
            scroll: element_ref(),
            selectable: element_ref(),
            tops: RefCell::new(vec![None; epub.chapters[index].blocks.len()]),
            offset: Cell::new(0.),
            width: Cell::new(0.),
            pending: Cell::new(Some(anchor)),
            release: Cell::new(None),
            pressed_block: Cell::new(None),
            plain,
            images: RefCell::new(HashMap::new()),
        });
        pane.reader.translation.invalidate();
        pane.record(anchor);
        effect({
            let p = pane.clone();
            move || {
                let (epoch, chapter, block) = navigation.get();
                if epoch != initial_epoch && chapter == p.chapter {
                    p.invalidate();
                    p.selectable.clear_selection();
                    p.pending.set(Some(block));
                    p.record(block);
                    p.restore();
                }
            }
        });
        let font = if style.font == ".SystemUIFont" {
            None
        } else {
            Some(style.font.clone())
        };
        let content = nsh_core::prelude::view()
            .w_full()
            .max_w(px(style.width))
            .px(space::S5)
            .gap(px(gap))
            .selectable(true)
            .element_ref(&pane.selectable)
            .on_layout({
                let p = pane.clone();
                move |b: &Bounds<Points>| {
                    let width = p.width.replace(b.size.width.0);
                    if width > 0. && (width - b.size.width.0).abs() > 1. {
                        p.pending.set(Some(p.reader.position.get_untracked().1));
                        p.invalidate();
                        p.selectable.clear_selection();
                    }
                    p.restore();
                }
            })
            .on_touch({
                let p = pane.clone();
                move |event: &nsh_core::TouchEvent| {
                    if let Some(point) = event.points.iter().find(|point| point.changed) {
                        match event.phase {
                            nsh_core::TouchPhase::Start
                                if !p.reader.translation.covers(point.page) =>
                            {
                                p.invalidate();
                                let y = p.reader.translation.relative(point.page).y.0
                                    + p.offset.get()
                                    - space::S5.0;
                                let index = p
                                    .tops
                                    .borrow()
                                    .partition_point(|top| top.is_some_and(|top| top <= y));
                                p.pressed_block.set(index.checked_sub(1));
                            }
                            nsh_core::TouchPhase::End => p.released(point.page),
                            _ => {}
                        }
                    }
                }
            })
            .on_mouse_up({
                let p = pane.clone();
                move |e: &nsh_core::MouseEvent| p.released(e.page_position)
            })
            .on_text_selection_change({
                let p = pane.clone();
                move |e: &TextSelectionEvent| {
                    let context = if e.dragging { None } else { p.word_context(e) };
                    p.reader.translation.update(e.text.clone(), context);
                    if let Some(point) = p.release.get() {
                        p.reader.translation.release(point);
                    }
                }
            })
            .children(documents.into_iter().enumerate().map(|(i, document)| {
                let p = pane.clone();
                let styles = TextViewStyles {
                    root: Some(PartStyle(
                        nsh_core::element::StyleRefinement::default()
                            .text_size(px(style.size))
                            .line_height(px(style.size * style.line_height))
                            .text_color(color::foreground)
                            .font_family(font.clone().unwrap_or_else(|| {
                                theme()
                                    .font_sans
                                    .clone()
                                    .unwrap_or("sans-serif".into())
                                    .to_string()
                            }))
                            .into(),
                    )),
                    ..Default::default()
                };
                nsh_core::prelude::view()
                    .test_id(&format!("epub-block-{i}"))
                    .flex_shrink_0()
                    .on_layout({
                        let p = p.clone();
                        move |b: &Bounds<Points>| {
                            let next = b.origin.y.0;
                            let previous = p.tops.borrow_mut()[i].replace(next);
                            if previous != Some(next) && p.pending.get() == Some(i) {
                                p.restore();
                            }
                        }
                    })
                    .child(
                        text_view()
                            .document(Some(document))
                            .styles(styles)
                            .context_menu(vec![])
                            .on_link_press({
                                let p = p.clone();
                                move |event: &TextViewLinkPressEvent| p.navigate(event.url.as_ref())
                            })
                            .render_image(
                                move |img: &nsh_core::element::InContext<
                                    nsh_base::text_view::Image,
                                    nsh_base::text_view::TextViewImageContext,
                                >| {
                                    match p.image(&img.0.src) {
                                        Some(src) => image(src)
                                            .max_w(px(style.width - 48.))
                                            .label(SharedString::from(img.0.alt.clone()))
                                            .into_element(),
                                        None => ui::muted_text(img.0.alt.clone()).into_element(),
                                    }
                                },
                            ),
                    )
            }))
            .when(epub.chapters[index].blocks.is_empty(), |view| {
                view.child(ui::empty_message("空白章节", "本章没有正文，可前往下一章"))
            });
        super::scroll::vertical(pane.scroll)
            .test_id("epub-scroll")
            .flex_1()
            .min_h(px(0.))
            .on_scroll({
                let p = pane.clone();
                move |e: &ScrollEvent| p.scrolled(e)
            })
            .child(
                nsh_core::prelude::view()
                    .w_full()
                    .items_center()
                    .py(space::S5)
                    .child(content),
            )
    })
}
