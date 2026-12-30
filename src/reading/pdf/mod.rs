mod outline;
mod raster;
#[path = "text.rs"]
mod text_layer;

use super::Reading;
use crate::{ui, ui::pdf_colors};
use anyhow::{Result, ensure};
use ely_nsh_base::{BannerVariant, tokens::stroke};
use nsh_core::{
    PointerEvents,
    element::{ScrollEvent, open_url},
    prelude::*,
};
use reader_core::PdfSettings;
use std::{
    cell::Cell,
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
        let mut tops = Vec::with_capacity(sizes.len());
        for &(_, height) in &sizes {
            tops.push(bottom);
            bottom += height + GAP;
        }
        let (outline, links) = outline::navigation(&doc);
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
}

struct Pane {
    pdf: Arc<Pdf>,
    reading: Rc<Reading>,
    pages: raster::Pages,
    vertical: ElementRef,
    selection: Signal<Option<DocumentSelection>>,
    offset: Cell<f32>,
    horizontal_offset: Cell<f32>,
    measured: Signal<(f32, f32)>,
    origin: Cell<Point<Points>>,
    pending: Cell<Option<(usize, f32)>>,
    visible: Signal<(usize, usize, f32)>,
    gesture: Cell<u64>,
    dragging: Cell<bool>,
}

impl Pane {
    fn width(&self, scale: f32, viewport: f32) -> f32 {
        (self.pdf.width * scale + 2. * INSET).max(viewport)
    }

    fn top(&self, page: usize, scale: f32) -> f32 {
        INSET + self.pdf.tops[page] * scale
    }

    fn location(&self) -> (usize, f32) {
        if let Some(target) = self.pending.get() {
            return target;
        }
        let pdf = &self.pdf;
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
                self.top(page, z) + self.pdf.sizes[page].1 * z * fraction
            };
            self.vertical.scroll_to_offset(px(offset), false);
            if offset == 0. {
                self.pending.set(None);
            }
        }
    }

    fn refresh(&self) {
        let pdf = &self.pdf;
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
        self.visible.set((start, end, z));
    }

    fn scrolled(&self, e: &ScrollEvent) {
        let old = self.offset.replace(e.offset.y.0);
        let z = self.reading.zoom.get_untracked();
        if let Some((page, fraction)) = self.pending.get() {
            let target = (self.top(page, z) + self.pdf.sizes[page].1 * z * fraction)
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
            self.reading.record(page, 0, fraction);
        }
    }

    fn clear_selection(&self) {
        self.gesture.set(self.gesture.get().wrapping_add(1));
        self.dragging.set(false);
        self.selection.set(None);
        self.reading.translation.invalidate();
    }

    fn hit(&self, point: Point<Points>) -> PagePoint {
        let pdf = &self.pdf;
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

    fn page(&self, i: usize, scale: f32) -> impl IntoElement + use<> {
        let (w, h) = self.pdf.sizes[i];
        let measured = self.measured;
        let src = self.pages.image(i, scale);
        let selection = self.selection;
        let pdf = self.pdf.clone();
        let column_width = self.pdf.width * scale + 2. * INSET;
        view()
            .test_id(&format!("pdf-page-{i}"))
            .absolute()
            .left(move || px((column_width.max(measured.get().0) - w * scale) / 2.))
            .top(px(self.top(i, scale)))
            .w(px(w * scale))
            .h(px(h * scale))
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
                let Some(s) = selection.get().filter(|s| s.pages().contains(&i)) else {
                    return Vec::new();
                };
                let Some(text) = pdf.text(i) else {
                    return Vec::new();
                };
                s.runs_on(i, text)
                    .into_iter()
                    .flat_map(|range| text.rects_for_runs(range))
                    .map(|r| {
                        view()
                            .absolute()
                            .left(px(r.x * w * scale))
                            .top(px(r.y * h * scale))
                            .w(px(r.w * w * scale))
                            .h(px(r.h * h * scale))
                            .bg(pdf_colors::selection())
                    })
                    .collect()
            }))
    }

    fn release(self: &Rc<Self>, event: &ResponderEvent) {
        if !self.dragging.replace(false) {
            return;
        }
        let Some(DocumentSelection { anchor, .. }) = self.selection.get_untracked() else {
            return;
        };
        let head = self.hit(event.page);
        if head == anchor {
            self.selection.set(None);
            if let Some(link) = self.pdf.links[head.page].iter().find(|l| {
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
        let selection = DocumentSelection { anchor, head };
        self.selection.set(Some(selection));
        let pdf = self.pdf.clone();
        let pane = self.clone();
        let gesture = self.gesture.get();
        let point = event.page;
        spawn(async move {
            let result = blocking(move || selection.text(|i| pdf.text(i))).await;
            if pane.gesture.get() == gesture
                && let Ok((raw, body, context)) = result
            {
                pane.reading
                    .translation
                    .release_selection(point, raw, body, context);
            }
        });
    }
}

pub fn pane(reader: Rc<Reading>, pdf: Arc<Pdf>) -> impl IntoElement {
    let (_, page, _) = reader.navigation.get_untracked();
    let fraction = reader.fraction.get();
    let pages = raster::Pages::new(pdf.document.clone());
    let error = pages.error;
    let pane = Rc::new(Pane {
        pdf,
        reading: reader.clone(),
        pages,
        vertical: element_ref(),
        selection: signal(None),
        offset: Cell::new(0.),
        horizontal_offset: Cell::new(0.),
        measured: signal((0., 0.)),
        origin: Cell::new(Point::default()),
        pending: Cell::new(Some((page, fraction))),
        visible: signal((0, 0, 0.)),
        gesture: Cell::new(0),
        dragging: Cell::new(false),
    });
    let vertical = pane.vertical;
    let measured = pane.measured;
    let visible = pane.visible;
    let zoom = reader.zoom;
    let pane = stored(pane);
    effect(move || {
        let (width, height) = measured.get();
        if width <= 1. || height <= 1. {
            return;
        }
        let pane = pane.get();
        let location = pane.location();
        let available = width - 2. * INSET - 8.;
        let z = match pane.reading.pdf_mode.get() {
            PdfSettings::FitWidth => available / pane.pdf.width,
            PdfSettings::FitPage => {
                let (w, h) = pane.pdf.sizes[location.0];
                (available / w).min((height - 2. * INSET) / h)
            }
            PdfSettings::Zoom(z) => z,
        }
        .clamp(0.25, 4.);
        if z != zoom.get_untracked() {
            pane.pending.set(Some(location));
            pane.clear_selection();
            zoom.set(z);
        }
        pane.restore();
        pane.refresh();
    });
    effect(move || {
        let pane = pane.get();
        let (epoch, page, _) = pane.reading.navigation.get();
        if epoch != 0 {
            pane.pending.set(Some((page, 0.)));
            pane.clear_selection();
            pane.restore();
        }
    });
    let width = move || px(pane.get().width(zoom.get(), measured.get().0));
    let pages = move || {
        let (start, end, scale) = visible.get();
        (start..end).map(|i| (i, scale)).collect::<Vec<_>>()
    };
    let content = view()
        .flex_shrink_0()
        .w(width)
        .h(move || {
            let scale = zoom.get();
            let p = pane.get();
            let last = p.pdf.sizes.len() - 1;
            px((p.pdf.bottom * scale + 2. * INSET).max(p.top(last, scale) + measured.get().1))
        })
        .on_layout(move |_: &Bounds<Points>| pane.get().restore())
        .child(each(
            pages,
            |&(i, scale): &(usize, f32)| (i, scale.to_bits()),
            move |item, _| {
                let (i, scale) = item.get_untracked();
                pane.get().page(i, scale)
            },
        ))
        .claim_touches(TouchClaim::on_start())
        .on_responder_grant(move |e: &ResponderEvent| {
            let p = pane.get();
            p.clear_selection();
            p.dragging.set(true);
            let anchor = p.hit(e.page);
            p.selection.set(Some(DocumentSelection {
                anchor,
                head: anchor,
            }));
        })
        .on_responder_move(move |e: &ResponderEvent| {
            let p = pane.get();
            if p.dragging.get()
                && let Some(mut s) = p.selection.get_untracked()
            {
                s.head = p.hit(e.page);
                p.selection.set(Some(s));
            }
        })
        .on_responder_release(move |e: &ResponderEvent| pane.get().release(e));
    let vertical = super::scroll::vertical(vertical)
        .test_id("pdf-reading-viewport")
        .w(width)
        .h_full()
        .child(content)
        .on_scroll(move |e: &ScrollEvent| pane.get().scrolled(e));
    let viewport = element_ref();
    let wheel_remainder = stored(0_f32);
    ui::fill()
        .bg(|| nsh_base::theme().color("pdf-canvas").expect("pdf-canvas"))
        .on_wheel(move |event: &WheelEvent| {
            let (true, WheelDelta::Lines(lines)) = (event.modifiers.ctrl, event.delta) else {
                return;
            };
            let delta = wheel_remainder.get() - lines.y;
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
                .on_layout(move |b: &Bounds<Points>| {
                    measured.set((b.size.width.0, b.size.height.0));
                    let measure = viewport.measure();
                    spawn(async move {
                        if let Some(layout) = measure.await {
                            pane.get().origin.set(layout.page);
                        }
                    });
                })
                .on_scroll(move |e: &ScrollEvent| {
                    let pane = pane.get();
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
