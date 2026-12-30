pub(crate) mod epub;
mod pdf;
mod scroll;
mod translation;

use crate::{
    app::{Panel, State},
    ui::{self, Glyph},
};
use anyhow::Result;
use ely_nsh_base::{CalloutVariant, IconGlyph, tokens::space};
use nsh_core::prelude::*;
use reader_core::{Book, BookId, EpubSettings, Format, Location, PdfSettings};
use reader_runtime::epub::{EpubBook, encode_component};
use std::{
    cell::Cell,
    path::Path,
    rc::{Rc, Weak},
    sync::Arc,
};
use translation::Translation;

#[derive(Clone)]
pub enum Document {
    Pdf(Arc<pdf::Pdf>),
    Epub(Arc<EpubBook>),
}

impl Document {
    pub fn open(format: Format, path: &Path) -> Result<Self> {
        Ok(match format {
            Format::Pdf => Self::Pdf(Arc::new(pdf::Pdf::open(path)?)),
            Format::Epub => Self::Epub(Arc::new(EpubBook::open(path)?)),
        })
    }

    fn entries(&self) -> (Vec<(String, usize)>, Vec<Position>) {
        match self {
            Self::Pdf(pdf) => pdf
                .outline
                .iter()
                .filter_map(|item| Some(((item.title.clone(), item.level), (item.page?, 0))))
                .unzip(),
            Self::Epub(epub) => epub
                .toc
                .iter()
                .filter_map(|item| {
                    Some((
                        (item.title.clone(), item.depth),
                        epub.destination(&item.href)?,
                    ))
                })
                .unzip(),
        }
    }

    fn count(&self) -> usize {
        match self {
            Self::Pdf(pdf) => pdf.sizes.len(),
            Self::Epub(epub) => epub.chapters.len(),
        }
    }
}

type Position = (usize, usize);

pub struct Reading {
    document: Result<Document, String>,
    app: Weak<State>,
    id: BookId,
    position: Signal<Position>,
    pub(crate) navigation: Signal<(u64, usize, usize)>,
    pub(crate) zoom: Signal<f32>,
    pub(crate) pdf_mode: Signal<PdfSettings>,
    fraction: Cell<f32>,
    pub(crate) epub_style: Signal<EpubSettings>,
    pub(crate) translation: Translation,
}

impl PartialEq for Reading {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Reading {
    pub fn new(app: &Rc<State>, book: Book, document: Result<Document>) -> Rc<Self> {
        let (mut pdf_mode, mut epub_style) =
            app.settings.with_untracked(|s| (s.pdf, s.epub.clone()));
        let (position, fraction) = match (app.location(&book), &document) {
            (
                Some(Location::Pdf {
                    page,
                    fraction,
                    view,
                }),
                Ok(Document::Pdf(pdf)),
            ) => {
                pdf_mode = view.unwrap_or(pdf_mode);
                ((page.min(pdf.sizes.len() - 1), 0), fraction)
            }
            (
                Some(Location::Epub {
                    href,
                    anchor,
                    view,
                    fraction,
                }),
                Ok(Document::Epub(epub)),
            ) => {
                epub_style = view.unwrap_or(epub_style);
                let position = epub
                    .destination(&format!("{href}#{}", encode_component(&anchor)))
                    .or_else(|| epub.destination(&href))
                    .unwrap_or_default();
                (position, fraction.unwrap_or_default())
            }
            _ => ((0, 0), 0.),
        };
        Rc::new(Self {
            document: document.map_err(|e| e.to_string()),
            app: Rc::downgrade(app),
            id: book.id,
            position: signal(position),
            navigation: signal((0, position.0, position.1)),
            zoom: signal(1.),
            pdf_mode: signal(pdf_mode),
            fraction: Cell::new(fraction),
            epub_style: signal(epub_style),
            translation: Translation::new(app.translations.clone()),
        })
    }

    pub(crate) fn format(&self) -> Option<Format> {
        self.document.as_ref().ok().map(|doc| match doc {
            Document::Pdf(_) => Format::Pdf,
            Document::Epub(_) => Format::Epub,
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
            Ok(Document::Pdf(pdf)) => pdf::pane(self.clone(), pdf.clone()).into_element(),
            Ok(Document::Epub(epub)) => epub::pane(self.clone(), epub.clone()).into_element(),
            Err(error) => ui::centered()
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
        ui::fill()
            .test_id("reading-area")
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
        self.record(page, block, 0.);
        self.navigation
            .update(|target| *target = (target.0 + 1, page, block));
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

    fn record(&self, page: usize, block: usize, fraction: f32) {
        let Ok(doc) = &self.document else { return };
        self.position.set((page, block));
        self.fraction.set(fraction);
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let location = match doc {
            Document::Pdf(_) => Location::Pdf {
                page,
                fraction,
                view: Some(self.pdf_mode.get_untracked()),
            },
            Document::Epub(epub) => {
                let chapter = &epub.chapters[page];
                Location::Epub {
                    href: chapter.href.clone(),
                    anchor: chapter.anchors[block].clone(),
                    fraction: (fraction > 0.).then_some(fraction),
                    view: Some(self.epub_style.get_untracked()),
                }
            }
        };
        app.record(self.id, location);
    }

    pub(crate) fn set_pdf_mode(&self, mode: PdfSettings) {
        self.pdf_mode.set(mode);
        self.record(self.position.get_untracked().0, 0, self.fraction.get());
    }

    fn adjust_pdf_zoom(&self, percentage_points: i32) {
        let current = match self.pdf_mode.get_untracked() {
            PdfSettings::Zoom(z) => z,
            PdfSettings::FitWidth | PdfSettings::FitPage => self.zoom.get_untracked(),
        };
        let next = (ui::zoom_percent(current) + percentage_points).clamp(25, 400) as f32 / 100.;
        if next != current {
            self.set_pdf_mode(PdfSettings::Zoom(next));
        }
    }

    pub fn toolbar(self: &Rc<Self>) -> impl IntoElement {
        let count = self.document.as_ref().map_or(0, |doc| doc.count());
        let position = self.position;
        let mode = self.pdf_mode;
        let zoom = self.zoom;
        let reader = stored(self.clone());
        let step = |id, label, glyph: IconGlyph, forward| {
            ui::tool_button(id, label, glyph, move || reader.get().step(forward))
        };
        let prev = step("previous", "上一页或上一章", IconGlyph::Previous, false);
        let next = step("next", "下一页或下一章", IconGlyph::Next, true);
        ui::toolbar_group()
            .child(prev.disabled(move || position.get().0 == 0))
            .child(next.disabled(move || position.get().0 + 1 >= count))
            .when(count > 0, |row| {
                row.child(ui::readout_pill("reading-progress", move || {
                    reader.get().progress_text()
                }))
            })
            .when(self.format() == Some(Format::Pdf), |row| {
                let zoom_button = |id, label, icon: IconGlyph, delta| {
                    ui::tool_button(id, label, icon, move || reader.get().adjust_pdf_zoom(delta))
                };
                let fit = |id, label, glyph: Glyph, target| {
                    ui::tool_button(id, label, glyph, move || reader.get().set_pdf_mode(target))
                        .selected(move || mode.get() == target)
                };
                let percent =
                    move || SharedString::from(format!("{}%", ui::zoom_percent(zoom.get())));
                let minus = zoom_button("zoom-out", "缩小 PDF", IconGlyph::Minus, -25);
                let plus = zoom_button("zoom-in", "放大 PDF", IconGlyph::Plus, 25);
                let width = fit(
                    "toolbar-fit-width",
                    "适合宽度",
                    Glyph::FIT_WIDTH,
                    PdfSettings::FitWidth,
                );
                let page = fit(
                    "toolbar-fit-page",
                    "适合整页",
                    IconGlyph::Maximize.into(),
                    PdfSettings::FitPage,
                );
                row.child(ui::toolbar_divider())
                    .child(minus.disabled(move || zoom.get() <= 0.25))
                    .child(ui::readout_pill("pdf-zoom", percent))
                    .child(plus.disabled(move || zoom.get() >= 4.))
                    .child(width)
                    .child(page)
            })
    }

    pub fn contents(self: &Rc<Self>, panel: Signal<Option<Panel>>) -> impl IntoElement {
        let (entries, positions) = self
            .document
            .as_ref()
            .map(Document::entries)
            .unwrap_or_default();
        let positions = stored(positions);
        let position = self.position;
        let current = computed(move || {
            positions.with(|p| active_bookmark(p.iter().copied(), position.get()))
        });
        let body = if entries.is_empty() {
            ui::centered()
                .p(space::S3)
                .child(ui::empty_message("暂无书签", "此书没有可跳转的书签"))
                .into_element()
        } else {
            let reader = self.clone();
            ui::bookmark_list(entries.into_iter(), current, move |index| {
                let (page, block) = positions.with(|p| p[index]);
                reader.jump(page, block);
            })
            .into_element()
        };
        ui::side_panel(
            "bookmark-panel",
            "书签",
            "close-bookmarks",
            true,
            move || panel.set(None),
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
