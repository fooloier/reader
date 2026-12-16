mod outline;
mod raster;
#[path = "text.rs"]
mod text_layer;

use super::{Document as BookDocument, Reading};
use crate::{ui, ui::pdf_colors};
use anyhow::{Result, ensure};
use ely_nsh_base::{
    BannerVariant,
    tokens::{color, stroke},
};
use nsh_core::{
    PointerEvents,
    element::{ScrollEvent, open_url},
    prelude::*,
};
use reader_core::PdfSettings;
use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::Rc,
    sync::{Arc, OnceLock},
};
use text_layer::{DocumentSelection, NormPoint, PagePoint, PageText};

type Document = hayro::hayro_syntax::Pdf;
const GAP: f32 = 12.;
const INSET: f32 = 12.;

pub struct Pdf {
    document: Arc<Document>,
    pub sizes: Vec<(f32, f32)>,
    tops: Vec<f32>,
    pub outline: Vec<outline::OutlineItem>,
    links: Vec<Vec<outline::PdfLink>>,
    texts: Vec<OnceLock<Option<PageText>>>,
    width: f32,
    bottom: f32,
}

impl Pdf {
    pub fn open(path: &Path) -> Result<Self> {
        let doc = Arc::new(
            Document::new(Arc::new(std::fs::read(path)?))
                .map_err(|e| anyhow::anyhow!("PDF 解析失败：{e:?}"))?,
        );
        let sizes: Vec<_> = doc
            .pages()
            .iter()
            .map(|page| page.render_dimensions())
            .collect();
        ensure!(!sizes.is_empty(), "PDF 没有页面");
        ensure!(
            sizes
                .iter()
                .all(|(w, h)| w.is_finite() && h.is_finite() && *w > 0. && *h > 0.),
            "PDF 页面尺寸无效"
        );
        let width = sizes.iter().map(|p| p.0).fold(0., f32::max);
        let mut bottom = 0.;
        let tops = sizes
            .iter()
            .map(|(_, height)| {
                let top = bottom;
                bottom += height + GAP;
                top
            })
            .collect();
        let outline = outline::outline(&doc);
        let links = outline::page_links(&doc);
        let texts = (0..sizes.len()).map(|_| OnceLock::new()).collect();
        Ok(Self {
            document: doc,
            sizes,
            tops,
            outline,
            links,
            texts,
            width,
            bottom: bottom - GAP,
        })
    }

    fn text(&self, page: usize) -> Option<&PageText> {
        self.texts[page]
            .get_or_init(|| text_layer::extract_page_text(&self.document, page))
            .as_ref()
    }

    fn page_at(&self, y: f32) -> usize {
        self.tops.partition_point(|top| *top <= y).saturating_sub(1)
    }

    fn selection_text(&self, selection: DocumentSelection) -> String {
        selection
            .pages()
            .filter_map(|i| {
                let text = self.text(i)?;
                text.text_for_runs(selection.runs_on(i, text)?)
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

struct Pane {
    book: Arc<BookDocument>,
    reading: Rc<Reading>,
    pages: RefCell<raster::Pages>,
    vertical: ElementRef,
    selection: Signal<Option<(PagePoint, PagePoint)>>,
    offset: Cell<f32>,
    horizontal_offset: Cell<f32>,
    measured: Signal<(f32, f32)>,
    origin: Cell<Point<Points>>,
    pending: Cell<Option<(usize, f32)>>,
    visible: Signal<(usize, usize)>,
    gesture: Cell<u64>,
    dragging: Cell<bool>,
}

impl Pane {
    fn pdf(&self) -> &Pdf {
        let BookDocument::Pdf(pdf) = self.book.as_ref() else {
            unreachable!()
        };
        pdf
    }

    fn width(&self, scale: f32, viewport: f32) -> f32 {
        (self.pdf().width * scale + 2. * INSET).max(viewport)
    }

    fn top(&self, page: usize, scale: f32) -> f32 {
        INSET + self.pdf().tops[page] * scale
    }

    fn location(&self) -> (usize, f32) {
        if let Some(target) = self.pending.get() {
            return target;
        }
        let pdf = self.pdf();
        let z = self.reading.zoom.get_untracked();
        let y = (self.offset.get() - INSET) / z;
        let page = pdf.page_at(y);
        (
            page,
            ((y - pdf.tops[page]) / pdf.sizes[page].1).clamp(0., 1.),
        )
    }

    fn restore(&self) {
        if let Some((page, fraction)) = self.pending.get() {
            let z = self.reading.zoom.get_untracked();
            let offset = if page == 0 && fraction == 0. {
                0.
            } else {
                self.top(page, z) + self.pdf().sizes[page].1 * z * fraction
            };
            self.vertical.scroll_to_offset(px(offset), false);
            if offset == 0. {
                self.pending.set(None);
            }
        }
    }

    fn refresh(&self) {
        let pdf = self.pdf();
        let z = self.reading.zoom.get_untracked();
        let viewport = self.measured.get_untracked();
        if viewport.1 <= 0. {
            return;
        }
        let y = self.offset.get() - INSET;
        let first = pdf.page_at(y / z);
        let last = pdf.page_at((y + viewport.1) / z);
        let start = first.saturating_sub(1);
        let end = (last + 2).min(pdf.sizes.len());
        self.visible.set((start, end));
        self.pages.borrow_mut().show(start..end, z);
    }

    fn scrolled(&self, e: &ScrollEvent) {
        let old = self.offset.replace(e.offset.y.0);
        let z = self.reading.zoom.get_untracked();
        if let Some((page, fraction)) = self.pending.get() {
            let target = (self.top(page, z) + self.pdf().sizes[page].1 * z * fraction)
                .min((e.content_size.height.0 - e.size.height.0).max(0.));
            if (target - e.offset.y.0).abs() < 2. {
                self.pending.set(None);
            }
        }
        if (old - e.offset.y.0).abs() > 0.5 {
            self.clear_selection();
        }
        self.refresh();
        if self.pending.get().is_none() {
            let (page, fraction) = self.location();
            self.reading.record_pdf(page, fraction);
        }
    }

    fn clear_selection(&self) {
        self.gesture.set(self.gesture.get().wrapping_add(1));
        self.dragging.set(false);
        self.selection.set(None);
        self.reading.translation.invalidate();
    }

    fn hit(&self, point: Point<Points>) -> PagePoint {
        let pdf = self.pdf();
        let scale = self.reading.zoom.get_untracked();
        let origin = self.origin.get();
        let y = (point.y.0 - origin.y.0 + self.offset.get() - INSET) / scale;
        let page = pdf.page_at(y);
        let (w, h) = pdf.sizes[page];
        let content_width = self.width(scale, self.measured.get_untracked().0);
        let page_left = (content_width - w * scale) / 2.;
        let x = (point.x.0 - origin.x.0 + self.horizontal_offset.get() - page_left) / (w * scale);
        PagePoint {
            page,
            point: NormPoint {
                x: x.clamp(0., 1.),
                y: ((y - pdf.tops[page]) / h).clamp(0., 1.),
            },
        }
    }

    fn page(self: &Rc<Self>, i: usize) -> impl IntoElement + use<> {
        let (w, h) = self.pdf().sizes[i];
        let z = self.reading.zoom;
        let measured = self.measured;
        let src = self.pages.borrow().images[i];
        let reader = self.clone();
        let column_width = self.pdf().width;
        let top = self.pdf().tops[i];
        view()
            .test_id(&format!("pdf-page-{i}"))
            .absolute()
            .left(move || {
                px(
                    ((column_width * z.get() + 2. * INSET).max(measured.get().0) - w * z.get())
                        / 2.,
                )
            })
            .top(move || px(INSET + top * z.get()))
            .w(move || px(w * z.get()))
            .h(move || px(h * z.get()))
            .bg(pdf_colors::paper())
            .child(image(move || src.get()).w_full().h_full())
            .child(
                view()
                    .absolute()
                    .inset_0()
                    .border(stroke::HAIRLINE)
                    .border_color(ui::hairline)
                    .pointer_events(PointerEvents::None),
            )
            .child(dynamic(move || {
                let mut marks = Vec::new();
                if let Some((anchor, head)) = reader.selection.get() {
                    let s = DocumentSelection { anchor, head };
                    if s.pages().contains(&i)
                        && let Some(text) = reader.pdf().text(i)
                        && let Some(runs) = s.runs_on(i, text)
                    {
                        let scale = z.get();
                        for r in text.rects_for_runs(runs) {
                            marks.push(
                                view()
                                    .absolute()
                                    .left(px(r.x * w * scale))
                                    .top(px(r.y * h * scale))
                                    .w(px(r.w * w * scale))
                                    .h(px(r.h * h * scale))
                                    .bg(pdf_colors::selection()),
                            );
                        }
                    }
                }
                marks
            }))
    }

    fn release(self: &Rc<Self>, event: &ResponderEvent) {
        if !self.dragging.replace(false) {
            return;
        }
        let Some((anchor, _)) = self.selection.get_untracked() else {
            return;
        };
        let head = self.hit(event.page);
        if head == anchor {
            self.selection.set(None);
            if let Some(link) = self.pdf().links[head.page].iter().find(|l| {
                (l.x..=l.x + l.w).contains(&head.point.x)
                    && (l.y..=l.y + l.h).contains(&head.point.y)
            }) {
                match &link.target {
                    outline::LinkTarget::Page(page) => self.reading.jump(*page, 0),
                    outline::LinkTarget::Uri(uri) => {
                        let _answer = open_url(uri.clone());
                    }
                }
            }
            return;
        }
        self.selection.set(Some((anchor, head)));
        let selection = DocumentSelection { anchor, head };
        let book = self.book.clone();
        let pane = self.clone();
        let gesture = self.gesture.get();
        let point = event.page;
        spawn(async move {
            let result = blocking(move || {
                let BookDocument::Pdf(pdf) = book.as_ref() else {
                    unreachable!()
                };
                pdf.selection_text(selection)
            })
            .await;
            if pane.gesture.get() == gesture
                && let Ok(text) = result
            {
                pane.reading.translation.update(text);
                pane.reading.translation.release(point);
            }
        });
    }
}

pub fn pane(reader: Rc<Reading>, book: Arc<BookDocument>) -> impl IntoElement {
    let BookDocument::Pdf(pdf) = book.as_ref() else {
        unreachable!()
    };
    let (_, page, _) = reader.navigation.get_untracked();
    let fraction = reader.pdf_fraction.get();
    let pages = raster::Pages::new(pdf.document.clone());
    let error = pages.error;
    let pane = Rc::new(Pane {
        book,
        reading: reader.clone(),
        pages: RefCell::new(pages),
        vertical: element_ref(),
        selection: signal(None),
        offset: Cell::new(0.),
        horizontal_offset: Cell::new(0.),
        measured: signal((0., 0.)),
        origin: Cell::new(Point::default()),
        pending: Cell::new(Some((page, fraction))),
        visible: signal((0, 0)),
        gesture: Cell::new(0),
        dragging: Cell::new(false),
    });
    let mode = reader.pdf_mode;
    effect({
        let pane = pane.clone();
        move || {
            let (width, height) = pane.measured.get();
            if width <= 1. || height <= 1. {
                return;
            }
            let page = pane.location().0;
            let pdf = pane.pdf();
            let z = match mode.get() {
                PdfSettings::FitWidth => (width - 2. * INSET - 8.) / pdf.width,
                PdfSettings::FitPage => {
                    let (w, h) = pdf.sizes[page];
                    ((width - 2. * INSET - 8.) / w).min((height - 2. * INSET) / h)
                }
                PdfSettings::Zoom(z) => z,
            }
            .clamp(0.25, 4.);
            if z != pane.reading.zoom.get_untracked() {
                pane.pending.set(Some(pane.location()));
                pane.clear_selection();
                pane.reading.zoom.set(z);
            }
            pane.restore();
            pane.refresh();
        }
    });
    effect({
        let pane = pane.clone();
        move || {
            let (epoch, page, _) = pane.reading.navigation.get();
            if epoch == 0 {
                return;
            }
            pane.pending.set(Some((page, 0.)));
            pane.clear_selection();
            pane.restore();
        }
    });
    let z = reader.zoom;
    let width = pane.measured;
    let content = view()
        .flex_shrink_0()
        .w({
            let p = pane.clone();
            move || px(p.width(z.get(), width.get().0))
        })
        .h({
            let p = pane.clone();
            move || {
                let scale = z.get();
                let pdf = p.pdf();
                let last = pdf.sizes.len() - 1;
                px((pdf.bottom * scale + 2. * INSET).max(p.top(last, scale) + width.get().1))
            }
        })
        .on_layout({
            let p = pane.clone();
            move |_: &Bounds<Points>| p.restore()
        })
        .child(dynamic({
            let p = pane.clone();
            move || {
                let (start, end) = p.visible.get();
                (start..end).map(|page| p.page(page)).collect::<Vec<_>>()
            }
        }))
        .claim_touches(TouchClaim::on_start())
        .on_responder_grant({
            let p = pane.clone();
            move |e: &ResponderEvent| {
                p.clear_selection();
                p.dragging.set(true);
                let hit = p.hit(e.page);
                p.selection.set(Some((hit, hit)));
            }
        })
        .on_responder_move({
            let p = pane.clone();
            move |e: &ResponderEvent| {
                if p.dragging.get()
                    && let Some((anchor, _)) = p.selection.get_untracked()
                {
                    p.selection.set(Some((anchor, p.hit(e.page))));
                }
            }
        })
        .on_responder_release({
            let p = pane.clone();
            move |e: &ResponderEvent| p.release(e)
        });
    let vertical = super::scroll::vertical(pane.vertical)
        .test_id("pdf-reading-viewport")
        .w({
            let p = pane.clone();
            move || px(p.width(z.get(), width.get().0))
        })
        .h_full()
        .child(content)
        .on_scroll({
            let p = pane.clone();
            move |e: &ScrollEvent| p.scrolled(e)
        });
    let viewport = element_ref();
    let wheel_remainder = stored(0_f32);
    view()
        .flex_1()
        .min_h(px(0.))
        .bg(color::muted)
        .on_wheel(move |event: &WheelEvent| {
            if !event.modifiers.ctrl {
                return;
            }
            #[cfg(target_os = "windows")]
            let notches = event.delta.points(px(16.)).y.0 / nsh_core::input::ZOOM_NOTCH.0;
            #[cfg(not(target_os = "windows"))]
            let notches = match event.delta {
                WheelDelta::Lines(lines) => lines.y,
                WheelDelta::Points(_) => return,
            };
            let delta = wheel_remainder.get() - notches;
            wheel_remainder.replace(delta.fract());
            let steps = delta.trunc() as i32;
            if steps != 0 {
                reader.adjust_pdf_zoom(steps * 5);
            }
        })
        // NSH routes Ctrl+wheel to pinch listeners before native scrolling.
        .on_pinch_end(move |_: &GestureEvent| {
            wheel_remainder.replace(0.);
        })
        .child(
            scroll()
                .horizontal()
                .flex_1()
                .element_ref(&viewport)
                .on_layout({
                    let p = pane.clone();
                    move |b: &Bounds<Points>| {
                        p.measured.set((b.size.width.0, b.size.height.0));
                        let p = p.clone();
                        let measure = viewport.measure();
                        spawn(async move {
                            if let Some(layout) = measure.await {
                                p.origin.set(layout.page);
                            }
                        });
                    }
                })
                .on_scroll(move |e: &ScrollEvent| {
                    if (pane.horizontal_offset.replace(e.offset.x.0) - e.offset.x.0).abs() > 0.5 {
                        pane.clear_selection();
                    }
                })
                .child(vertical),
        )
        .child(when(
            move || !error.get().is_empty(),
            move || {
                ely_nsh_base::banner()
                    .variant(BannerVariant::Warning)
                    .message(move || SharedString::from(error.get()))
            },
        ))
}
