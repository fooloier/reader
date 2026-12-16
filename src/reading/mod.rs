mod epub;
mod pdf;
mod scroll;
mod translation;

use crate::{
    app::State,
    ui::{self, Glyph},
};
use anyhow::Result;
use ely_nsh_base::{
    CalloutVariant, EmptyStateVariant, IconGlyph, TableOfContentsVariant, tokens::space,
};
use nsh_core::prelude::*;
use reader_core::{Book, BookId, Format, Location, PdfSettings};
use reader_runtime::epub::{EpubBook, encode_component};
use std::{
    path::Path,
    rc::{Rc, Weak},
    sync::Arc,
};
use translation::Translation;

pub enum Document {
    Pdf(pdf::Pdf),
    Epub(EpubBook),
}

impl Document {
    pub fn open(format: Format, path: &Path) -> Result<Self> {
        Ok(match format {
            Format::Pdf => Self::Pdf(pdf::Pdf::open(path)?),
            Format::Epub => Self::Epub(EpubBook::open(path)?),
        })
    }

    fn entries(&self) -> Vec<Bookmark> {
        match self {
            Self::Pdf(pdf) => pdf
                .outline
                .iter()
                .filter_map(|item| {
                    Some(Bookmark {
                        title: item.title.clone(),
                        depth: item.level,
                        position: (item.page?, 0),
                    })
                })
                .collect(),
            Self::Epub(epub) => epub
                .toc
                .iter()
                .filter_map(|item| {
                    Some(Bookmark {
                        title: item.title.clone(),
                        depth: item.depth,
                        position: epub.destination(&item.href)?,
                    })
                })
                .collect(),
        }
    }

    fn count(&self) -> usize {
        match self {
            Self::Pdf(pdf) => pdf.sizes.len(),
            Self::Epub(epub) => epub.chapters.len(),
        }
    }
}

struct Bookmark {
    title: String,
    depth: usize,
    position: (usize, usize),
}

pub struct Reading {
    document: Result<Arc<Document>, String>,
    app: Weak<State>,
    id: BookId,
    position: Signal<(usize, usize)>,
    pub(crate) navigation: Signal<(u64, usize, usize)>,
    pub(crate) zoom: Signal<f32>,
    pub(crate) translation: Translation,
    initial: Option<Location>,
}

impl PartialEq for Reading {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Reading {
    pub fn new(app: &Rc<State>, book: Book, document: Result<Arc<Document>>) -> Rc<Self> {
        let initial = app.location(&book);
        let position = match (&initial, document.as_deref()) {
            (Some(Location::Pdf { page, .. }), Ok(Document::Pdf(pdf))) => {
                ((*page).min(pdf.sizes.len() - 1), 0)
            }
            (Some(Location::Epub { href, anchor }), Ok(Document::Epub(epub))) => epub
                .destination(&format!("{href}#{}", encode_component(anchor)))
                .unwrap_or((0, 0)),
            _ => (0, 0),
        };
        Rc::new(Self {
            document: document.map_err(|e| e.to_string()),
            app: Rc::downgrade(app),
            id: book.id,
            position: signal(position),
            navigation: signal((0, position.0, position.1)),
            zoom: signal(1.),
            translation: Translation::new(app.translations.clone()),
            initial,
        })
    }

    pub fn progress_text(&self) -> SharedString {
        let count = self.document.as_ref().map_or(0, |doc| doc.count());
        if count > 0 {
            SharedString::from(format!("{} / {count}", self.position.get().0 + 1))
        } else {
            SharedString::from("--")
        }
    }

    pub fn view(self: &Rc<Self>) -> impl IntoElement {
        let pane = match &self.document {
            Ok(doc) => match doc.as_ref() {
                Document::Pdf(_) => pdf::pane(self.clone(), doc.clone()).into_element(),
                Document::Epub(_) => epub::pane(self.clone(), doc.clone()).into_element(),
            },
            Err(error) => view()
                .flex_1()
                .items_center()
                .justify_center()
                .p(space::S5)
                .child(
                    ely_nsh_base::callout()
                        .variant(CalloutVariant::Warning)
                        .title("无法打开书籍")
                        .body(error.clone()),
                )
                .into_element(),
        };
        let area = element_ref();
        view()
            .test_id("reading-area")
            .flex_1()
            .min_h(px(0.))
            .element_ref(&area)
            .on_layout({
                let translation = self.translation.clone();
                move |bounds: &Bounds<Points>| translation.resize(area, bounds.size)
            })
            .child(pane)
            .child(self.translation.view())
    }

    fn jump(&self, page: usize, block: usize) {
        self.translation.invalidate();
        if let Ok(doc) = &self.document {
            let location = match doc.as_ref() {
                Document::Pdf(_) => Location::Pdf { page, fraction: 0. },
                Document::Epub(epub) => {
                    let chapter = &epub.chapters[page];
                    Location::Epub {
                        href: chapter.href.clone(),
                        anchor: chapter
                            .blocks
                            .get(block)
                            .map(|block| block.anchor.clone())
                            .unwrap_or_default(),
                    }
                }
            };
            self.record(page, block, location);
        }
        self.navigation.update(|(epoch, current, offset)| {
            *epoch += 1;
            *current = page;
            *offset = block;
        });
    }

    pub fn step(&self, forward: bool) {
        let Ok(doc) = &self.document else {
            return;
        };
        let page = self.position.get_untracked().0;
        let next = if forward {
            (page + 1).min(doc.count() - 1)
        } else {
            page.saturating_sub(1)
        };
        if page != next {
            self.jump(next, 0);
        }
    }

    pub fn copy(&self) {
        self.translation.copy_source();
    }
    pub fn translate(&self) {
        self.translation.translate();
    }
    pub fn dismiss_translation(&self) {
        self.translation.dismiss();
    }

    pub(crate) fn record(&self, page: usize, block: usize, location: Location) {
        self.position.set((page, block));
        if let Some(app) = self.app.upgrade() {
            app.record(self.id, location);
        }
    }

    pub fn toolbar(self: &Rc<Self>) -> impl IntoElement {
        let count = self.document.as_ref().map_or(0, |doc| doc.count());
        let position = self.position;
        let app = self.app.upgrade().unwrap();
        let settings = app.settings;
        let zoom = self.zoom;
        let pdf = matches!(self.document.as_deref(), Ok(Document::Pdf(_)));
        ui::toolbar_group()
            .child(
                ui::tool_button(
                    "previous",
                    "上一页或上一章",
                    || Glyph::Ely(IconGlyph::Previous),
                    {
                        let reader = self.clone();
                        move || reader.step(false)
                    },
                )
                .disabled(move || position.get().0 == 0),
            )
            .child(
                ui::tool_button(
                    "next",
                    "下一页或下一章",
                    || Glyph::Ely(IconGlyph::Next),
                    {
                        let reader = self.clone();
                        move || reader.step(true)
                    },
                )
                .disabled(move || position.get().0 + 1 >= count),
            )
            .when(count > 0, |row| {
                row.child(ui::readout_pill("reading-progress", move || {
                    SharedString::from(format!("{} / {count}", position.get().0 + 1))
                }))
            })
            .when(pdf, |row| {
                row.child(ui::toolbar_divider())
                    .child(
                        ui::tool_button(
                            "zoom-out",
                            "缩小 PDF",
                            || Glyph::Ely(IconGlyph::Minus),
                            {
                                let app = app.clone();
                                move || {
                                    app.configure(|s| {
                                        s.pdf = PdfSettings::Zoom(
                                            (zoom.get_untracked() - 0.25).max(0.25),
                                        )
                                    })
                                }
                            },
                        )
                        .disabled(move || zoom.get() <= 0.25),
                    )
                    .child(ui::readout_pill("pdf-zoom", move || {
                        SharedString::from(format!("{}%", ui::zoom_percent(zoom.get())))
                    }))
                    .child(
                        ui::tool_button("zoom-in", "放大 PDF", || Glyph::Ely(IconGlyph::Plus), {
                            let app = app.clone();
                            move || {
                                app.configure(|s| {
                                    s.pdf = PdfSettings::Zoom((zoom.get_untracked() + 0.25).min(4.))
                                })
                            }
                        })
                        .disabled(move || zoom.get() >= 4.),
                    )
                    .child(
                        ui::tool_button("toolbar-fit-width", "适合宽度", || Glyph::FitWidth, {
                            let app = app.clone();
                            move || app.configure(|s| s.pdf = PdfSettings::FitWidth)
                        })
                        .selected(move || settings.with(|s| s.pdf == PdfSettings::FitWidth)),
                    )
                    .child(
                        ui::tool_button(
                            "toolbar-fit-page",
                            "适合整页",
                            || Glyph::Ely(IconGlyph::Maximize),
                            move || app.configure(|s| s.pdf = PdfSettings::FitPage),
                        )
                        .selected(move || settings.with(|s| s.pdf == PdfSettings::FitPage)),
                    )
            })
    }

    pub fn contents(self: &Rc<Self>, app: Rc<State>) -> impl IntoElement {
        let entries = self
            .document
            .as_ref()
            .map_or_else(|_| vec![], |doc| doc.entries());
        let positions = Rc::new(
            entries
                .iter()
                .map(|entry| entry.position)
                .collect::<Vec<_>>(),
        );
        let headings: Vec<SharedString> = entries
            .iter()
            .map(|entry| SharedString::from(entry.title.clone()))
            .collect();
        let levels: Vec<u32> = entries
            .iter()
            .map(|entry| entry.depth.min(6) as u32)
            .collect();
        let position = self.position;
        let current = computed({
            let positions = positions.clone();
            move || active_bookmark(positions.iter().copied(), position.get())
        });
        let close_app = app.clone();
        let body = if entries.is_empty() {
            view()
                .flex_1()
                .items_center()
                .justify_center()
                .p(space::S3)
                .child(
                    ely_nsh_base::empty_state()
                        .variant(EmptyStateVariant::Inline)
                        .title("暂无书签")
                        .body("此书没有可跳转的书签"),
                )
                .into_element()
        } else {
            let reader = self.clone();
            scroll()
                .flex_1()
                .child(
                    view().p(space::S4).child(
                        ely_nsh_base::table_of_contents()
                            .title(format!("共 {} 项", entries.len()))
                            .variant(TableOfContentsVariant::Rail)
                            .headings(headings)
                            .levels(levels)
                            .current(move || current.get().map_or(u32::MAX, |i| i as u32))
                            .label("当前：{heading}")
                            .on_jump(move |index: &u32| {
                                if let Some(&(page, block)) = positions.get(*index as usize) {
                                    reader.jump(page, block);
                                    app.panel.set(None);
                                }
                            }),
                    ),
                )
                .into_element()
        };
        ui::side_panel(
            "bookmark-panel",
            "书签",
            "close-bookmarks",
            true,
            move || close_app.panel.set(None),
            body,
        )
    }
}

fn active_bookmark(
    destinations: impl Iterator<Item = (usize, usize)>,
    current: (usize, usize),
) -> Option<usize> {
    destinations
        .enumerate()
        .filter(|(_, destination)| *destination <= current)
        .max_by_key(|(_, destination)| *destination)
        .map(|(index, _)| index)
}

#[cfg(test)]
mod tests {
    use super::active_bookmark;

    #[test]
    fn bookmark_follows_document_order_and_in_chapter_position() {
        let destinations = [(2, 0), (0, 10), (0, 30), (1, 0)];
        for (current, expected) in [
            ((0, 0), None),
            ((0, 10), Some(1)),
            ((0, 29), Some(1)),
            ((0, 30), Some(2)),
            ((1, 20), Some(3)),
            ((3, 0), Some(0)),
        ] {
            assert_eq!(active_bookmark(destinations.into_iter(), current), expected);
        }
        assert_eq!(
            active_bookmark([(0, 0), (0, 0)].into_iter(), (0, 0)),
            Some(1)
        );
        assert_eq!(active_bookmark(std::iter::empty(), (0, 0)), None);
    }
}
