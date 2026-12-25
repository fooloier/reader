//! PDF glyph extraction and selection in normalized page coordinates.

#[path = "body.rs"]
mod body;

use std::ops::RangeInclusive;

use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, SoftMask, TransformExt, interpret_page,
};
use hayro::hayro_syntax::object::Dict;
use kurbo::{BezPath, Point, Rect, Shape};

use super::Document;

/// A rectangle in normalized page coordinates: each component is a fraction (0..1) of
/// the page's width/height, origin at the top-left. Resolution- and zoom-independent,
/// so a host maps it to the on-screen page rect at paint time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NormRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl NormRect {
    fn right(&self) -> f32 {
        self.x + self.w
    }
    fn bottom(&self) -> f32 {
        self.y + self.h
    }
    fn center_y(&self) -> f32 {
        self.y + self.h / 2.0
    }
}

/// A point in normalized page coordinates (0..1 of width/height, top-left origin).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NormPoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct PagePoint {
    pub page: usize,
    pub point: NormPoint,
}

#[derive(Clone, Copy)]
pub(crate) struct DocumentSelection {
    pub anchor: PagePoint,
    pub head: PagePoint,
}

impl DocumentSelection {
    pub fn pages(self) -> RangeInclusive<usize> {
        self.anchor.page.min(self.head.page)..=self.anchor.page.max(self.head.page)
    }

    pub fn runs_on(self, page: usize, text: &PageText) -> Option<RangeInclusive<usize>> {
        if !self.pages().contains(&page) || text.is_empty() {
            return None;
        }
        let (start, end) = if self.anchor.page <= self.head.page {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        };
        let first = if start.page == page {
            text.nearest_run(start.point)?
        } else {
            0
        };
        let last = if end.page == page {
            text.nearest_run(end.point)?
        } else {
            text.runs.len() - 1
        };
        Some(first.min(last)..=first.max(last))
    }
}

/// The result of a drag selection: the selected text (as a single-line quote), which
/// occurrence of that quote on the page it is (so it re-locates unambiguously), and
/// the rects to draw while selecting.
#[derive(Clone, Debug)]
#[cfg(test)]
pub struct Selection {
    pub quote: String,
    pub occurrence: usize,
    pub rects: Vec<NormRect>,
}

/// Squared distance from a normalized point to a rect (0 if inside).
fn dist2(p: NormPoint, r: NormRect) -> f32 {
    let dx = (r.x - p.x).max(p.x - r.right()).max(0.0);
    let dy = (r.y - p.y).max(p.y - r.bottom()).max(0.0);
    dx * dx + dy * dy
}

/// One extracted glyph cluster: its text (usually one char; a ligature may be
/// several) and its bounding rect on the page.
struct Run {
    text: String,
    rect: NormRect,
    baseline: f32,
    em: f32,
    space_before: bool,
    note: bool,
}

/// A device that ignores everything except glyphs, recording each one's unicode text
/// and normalized bounding rect — the entire text layer in one interpret pass.
struct Collector {
    runs: Vec<Run>,
    next_x: Option<f64>,
    page_w: f32,
    page_h: f32,
    note_stack: Vec<bool>,
}

impl<'a> Device<'a> for Collector {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}

    fn begin_marked_content(&mut self, tag: &[u8], _: Option<&Dict<'_>>) {
        let note = matches!(tag, b"Note" | b"FENote") || self.note_stack.last() == Some(&true);
        self.note_stack.push(note);
    }

    fn end_marked_content(&mut self) {
        self.note_stack.pop();
    }

    fn draw_glyph_run(
        &mut self,
        run: &GlyphRun<'_, 'a>,
        props: DrawProps<'a>,
        // Note: we record *all* glyphs, including `Invisible` ones — that's the
        // searchable text layer over scanned/OCR'd page images.
        _draw_mode: &DrawMode,
    ) {
        for glyph in run.glyphs() {
            // Mirrors hayro's own renderer: text space → device.
            self.glyph(glyph, props.transform * glyph.transform());
        }
    }
}

impl Collector {
    fn glyph(&mut self, glyph: &Glyph<'_>, m: kurbo::Affine) {
        let text = match glyph.as_unicode() {
            Some(BfString::Char(c)) => c.to_string(),
            Some(BfString::String(s)) => s,
            None => return, // no unicode → can't match against a quote; skip
        };
        // On-page bbox: the glyph outline transformed by `m`. Device space here is
        // page points with a top-left origin (we run at scale 1 with
        // `initial_transform(true)`).
        // Keep the PDF's own whitespace glyphs (normalized to one space): they mark
        // real word boundaries, so words aren't run together and — crucially — a font's
        // intra-word letter-spacing isn't mistaken for a space. They have no outline,
        // so use a thin box at the pen origin.
        let (text, bbox) = if text.chars().all(char::is_whitespace) {
            let p = m.translation();
            (" ".to_string(), Rect::new(p.x, p.y, p.x + 1.0, p.y + 1.0))
        } else {
            let bbox = match glyph {
                Glyph::Outline(o) => {
                    // Transform the glyph-space bbox corners by `m`, take their extent.
                    let gb = o.outline().bounding_box();
                    let corners = [
                        m * Point::new(gb.x0, gb.y0),
                        m * Point::new(gb.x1, gb.y0),
                        m * Point::new(gb.x1, gb.y1),
                        m * Point::new(gb.x0, gb.y1),
                    ];
                    let mut min = corners[0];
                    let mut max = corners[0];
                    for c in &corners[1..] {
                        min.x = min.x.min(c.x);
                        min.y = min.y.min(c.y);
                        max.x = max.x.max(c.x);
                        max.y = max.y.max(c.y);
                    }
                    Rect::new(min.x, min.y, max.x, max.y)
                }
                // Type3 glyphs (rare: procedural/bitmap) — point box at the pen origin.
                Glyph::Type3(_) => {
                    let p = m.translation();
                    Rect::new(p.x, p.y - 1.0, p.x + 1.0, p.y)
                }
            };
            (text, bbox)
        };
        if self.page_w <= 0.0 || self.page_h <= 0.0 {
            return;
        }
        let rect = NormRect {
            x: (bbox.x0 as f32 / self.page_w).clamp(0.0, 1.0),
            y: (bbox.y0 as f32 / self.page_h).clamp(0.0, 1.0),
            w: ((bbox.x1 - bbox.x0) as f32 / self.page_w).clamp(0.0, 1.0),
            h: ((bbox.y1 - bbox.y0) as f32 / self.page_h).clamp(0.0, 1.0),
        };
        let [a, _, c, d, x, y] = m.as_coeffs();
        // Hayro scales glyphs from a 1000-unit em before applying the text transform.
        let em = (c.hypot(d) * 1000.) as f32 / self.page_h;
        // PDF TJ can advance the pen instead of drawing a space. Measure the extra
        // advance, excluding the blank margins already built into the glyphs.
        let space_before = a > 0. && self.next_x.is_some_and(|next| x - next >= 160. * a);
        let advance = match glyph {
            Glyph::Outline(g) => g.advance_width(),
            Glyph::Type3(g) => g.advance_width(),
        };
        self.next_x = advance
            .filter(|&width| width > 0.)
            .map(|width| x + a * f64::from(width));
        self.runs.push(Run {
            text,
            rect,
            baseline: y as f32 / self.page_h,
            em,
            space_before,
            note: self.note_stack.last() == Some(&true),
        });
    }
}

/// Extract the text layer of page `index` (0-based). Runs a non-rasterizing
/// interpret pass — cheaper than rendering, but still parses the page, so a host
/// should cache the result. Returns `None` if the page doesn't exist.
pub fn extract_page_text(doc: &Document, index: usize) -> Option<PageText> {
    let page = doc.pages().get(index)?;
    let (page_w, page_h) = page.render_dimensions();
    // Scale 1 + `initial_transform(true)` → device space is page points, top-left
    // origin, which we normalize by the page size.
    let initial = page.initial_transform(true).to_kurbo();
    let cache = InterpreterCache::new();
    let mut ctx = Context::new(
        initial,
        Rect::new(0.0, 0.0, page_w as f64, page_h as f64),
        &cache,
        page.xref(),
        InterpreterSettings::default(),
    );
    let mut collector = Collector {
        runs: Vec::new(),
        next_x: None,
        page_w,
        page_h,
        note_stack: Vec::new(),
    };
    interpret_page(page, &mut ctx, &mut collector);
    Some(PageText::new(collector.runs))
}

/// A page's extracted text: the runs in draw order, plus a whitespace-stripped,
/// lowercased index for robust quote matching.
pub struct PageText {
    runs: Vec<Run>,
    /// Lowercased, whitespace-removed concatenation of every run's text — what
    /// [`locate`](PageText::locate) searches.
    #[cfg(test)]
    letters: String,
    /// `owner[b]` is the run index that produced byte `b` of `letters` (byte-aligned,
    /// so byte offsets from `find` / slicing map straight to runs, even across
    /// multi-byte chars).
    #[cfg(test)]
    owner: Vec<usize>,
}

impl PageText {
    fn new(runs: Vec<Run>) -> Self {
        #[cfg(test)]
        let (letters, owner) = {
            let mut letters = String::new();
            let mut owner = Vec::new();
            for (ri, run) in runs.iter().enumerate() {
                for ch in run.text.chars() {
                    if ch.is_whitespace() {
                        continue;
                    }
                    for lc in ch.to_lowercase() {
                        let before = letters.len();
                        letters.push(lc);
                        // One owner entry per *byte*, so byte indices from `find` /
                        // slicing line up with `owner` even for multi-byte (non-ASCII)
                        // chars — otherwise a byte index can land mid-char and panic.
                        for _ in before..letters.len() {
                            owner.push(ri);
                        }
                    }
                }
            }
            (letters, owner)
        };
        Self {
            runs,
            #[cfg(test)]
            letters,
            #[cfg(test)]
            owner,
        }
    }

    /// Whether the page has any extractable text (false for pure scans with no OCR
    /// layer — the host should then fall back to area markup).
    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    /// The whitespace-stripped, lowercased search key for `s` — the same normalization
    /// `letters` is built with, so a key produced here matches against it.
    #[cfg(test)]
    fn search_key(s: &str) -> String {
        s.chars()
            .filter(|c| !c.is_whitespace())
            .flat_map(|c| c.to_lowercase())
            .collect()
    }

    /// A readable reconstruction of the page text (spaces inserted on horizontal
    /// gaps, newlines on baseline changes). For search / display — `locate` uses the
    /// whitespace-insensitive index instead.
    #[cfg(test)]
    pub fn text(&self) -> String {
        Self::join_runs(&self.runs, true)
    }

    /// Walk `runs`, appending each run's text with a break inserted between two *real*
    /// glyphs (the PDF's own space glyphs carry word breaks, so spaces are excluded from
    /// the compare — an unreliable space rect mustn't force a break). With `newlines`, a
    /// baseline change becomes a newline and a horizontal gap a space (the readable
    /// reconstruction); without it, either one becomes a single space (the one-line join).
    fn join_runs<'a>(runs: impl IntoIterator<Item = &'a Run>, newlines: bool) -> String {
        let mut out = String::new();
        let mut prev: Option<&Run> = None;
        for run in runs {
            if !run.text.trim().is_empty() {
                if let Some(p) = prev {
                    let line_h = run.rect.h.max(p.rect.h).max(0.001);
                    let new_line = (run.rect.center_y() - p.rect.center_y()).abs() > line_h * 0.6;
                    let gap = run.space_before || run.rect.x - p.rect.right() > line_h * 0.6;
                    if newlines {
                        if new_line {
                            out.push('\n');
                        } else if gap && !out.ends_with(|c: char| c.is_whitespace()) {
                            out.push(' ');
                        }
                    } else if new_line || gap {
                        out.push(' ');
                    }
                }
                prev = Some(run);
            }
            out.push_str(&run.text);
        }
        out
    }

    /// Locate the `occurrence`-th (0-based) case- and whitespace-insensitive match of
    /// `needle` on the page and return one normalized rect per line it spans (so a
    /// wrapped quote highlights as multiple line boxes). Empty if not found.
    #[cfg(test)]
    pub fn locate(&self, needle: &str, occurrence: usize) -> Vec<NormRect> {
        let key = Self::search_key(needle);
        if key.is_empty() {
            return Vec::new();
        }
        // Find the nth occurrence's byte range in `letters`.
        let mut from = 0;
        let mut hit = None;
        for _ in 0..=occurrence {
            match self.letters[from..].find(&key) {
                Some(rel) => {
                    let start = from + rel;
                    hit = Some(start);
                    from = start + 1;
                }
                None => {
                    hit = None;
                    break;
                }
            }
        }
        let Some(start) = hit else {
            return Vec::new();
        };
        let end = start + key.len();
        // Map the matched byte range to the set of runs it covers (in order).
        let mut run_ids: Vec<usize> = self.owner[start..end].to_vec();
        run_ids.dedup();
        self.group_lines(run_ids)
    }

    /// Every (non-overlapping) case- and whitespace-insensitive match of `needle` on
    /// the page, each as one normalized rect per line it spans (for find-in-PDF).
    /// Matches are returned in reading order. (`search` feature.)
    #[cfg(test)]
    fn find_matches(&self, needle: &str) -> Vec<Vec<NormRect>> {
        let key = Self::search_key(needle);
        if key.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut from = 0;
        while let Some(rel) = self.letters[from..].find(&key) {
            let start = from + rel;
            let end = start + key.len();
            let mut run_ids: Vec<usize> = self.owner[start..end].to_vec();
            run_ids.dedup();
            out.push(self.group_lines(run_ids));
            from = end; // non-overlapping
        }
        out
    }

    /// Merge a set of run indices into one rect per text line (runs sharing a
    /// baseline), so a multi-line match yields one box per line.
    fn group_lines(&self, run_ids: impl IntoIterator<Item = usize>) -> Vec<NormRect> {
        let mut rects: Vec<NormRect> = run_ids.into_iter().map(|i| self.runs[i].rect).collect();
        // Reading order: top-to-bottom, then left-to-right.
        rects.sort_by(|a, b| {
            a.y.partial_cmp(&b.y)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal))
        });
        let mut lines: Vec<NormRect> = Vec::new();
        for r in rects {
            if let Some(last) = lines.last_mut() {
                let line_h = last.h.max(r.h).max(0.001);
                if (r.center_y() - last.center_y()).abs() <= line_h * 0.6 {
                    // Same line — extend the union.
                    let x = last.x.min(r.x);
                    let y = last.y.min(r.y);
                    let right = last.right().max(r.right());
                    let bottom = last.bottom().max(r.bottom());
                    *last = NormRect {
                        x,
                        y,
                        w: right - x,
                        h: bottom - y,
                    };
                    continue;
                }
            }
            lines.push(r);
        }
        lines
    }

    /// The index of the run nearest a normalized point (0 distance if inside it).
    fn nearest_run(&self, p: NormPoint) -> Option<usize> {
        self.runs
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                dist2(p, a.rect)
                    .partial_cmp(&dist2(p, b.rect))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(i, _)| i)
    }

    /// The text of runs `lo..=hi` joined into one line (gaps and line breaks become
    /// spaces), suitable for storing as a one-line quote.
    #[cfg(test)]
    fn runs_text(&self, lo: usize, hi: usize) -> String {
        let out = Self::join_runs(&self.runs[lo..=hi], false);
        // Collapse recorded + inserted spaces to single spaces, trim.
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// Which occurrence (0-based) of `quote` on the page the run at `lo` begins — so
    /// the stored highlight re-locates to the right match.
    #[cfg(test)]
    fn occurrence_at(&self, lo: usize, quote: &str) -> usize {
        let key = Self::search_key(quote);
        if key.is_empty() {
            return 0;
        }
        let start = self.owner.iter().position(|&r| r == lo).unwrap_or(0);
        self.letters
            .get(..start)
            .map_or(0, |s| s.matches(&key).count())
    }

    /// The text a drag from `from` to `to` covers, for copying: line breaks kept,
    /// each line's spaces collapsed. `None` if there's no text there.
    #[cfg(test)]
    pub fn selected_text(&self, from: NormPoint, to: NormPoint) -> Option<String> {
        let i0 = self.nearest_run(from)?;
        let i1 = self.nearest_run(to)?;
        self.text_for_runs(i0.min(i1)..=i0.max(i1))
    }

    pub(crate) fn text_for_runs(&self, runs: RangeInclusive<usize>) -> Option<String> {
        Self::readable_text(&self.runs[runs])
    }

    fn readable_text<'a>(runs: impl IntoIterator<Item = &'a Run>) -> Option<String> {
        let raw = Self::join_runs(runs, true);
        let text = raw
            .lines()
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect::<Vec<_>>()
            .join("\n");
        (!text.trim().is_empty()).then_some(text)
    }

    pub(crate) fn rects_for_runs(&self, runs: RangeInclusive<usize>) -> Vec<NormRect> {
        if self.runs[runs.clone()]
            .iter()
            .all(|run| run.text.trim().is_empty())
        {
            return Vec::new();
        }
        self.group_lines(runs)
    }

    /// Resolve a drag from `from` to `to` into a [`Selection`]: the run range between
    /// the nearest glyphs (draw order ≈ reading order), its one-line quote, the
    /// occurrence index, and the rects to draw. `None` if there's no text or the
    /// selection is empty.
    #[cfg(test)]
    pub fn select(&self, from: NormPoint, to: NormPoint) -> Option<Selection> {
        let i0 = self.nearest_run(from)?;
        let i1 = self.nearest_run(to)?;
        let (lo, hi) = (i0.min(i1), i0.max(i1));
        let quote = self.runs_text(lo, hi);
        if quote.trim().is_empty() {
            return None;
        }
        let occurrence = self.occurrence_at(lo, &quote);
        let rects = self.group_lines(lo..=hi);
        Some(Selection {
            quote,
            occurrence,
            rects,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, x: f32, y: f32, w: f32, h: f32) -> Run {
        Run {
            text: text.to_string(),
            rect: NormRect { x, y, w, h },
            baseline: y + h,
            em: h,
            space_before: false,
            note: false,
        }
    }

    // "Hello World" on one line, then "second" on the next.
    fn sample() -> PageText {
        PageText::new(vec![
            run("Hello", 0.10, 0.10, 0.10, 0.02),
            run("World", 0.22, 0.10, 0.10, 0.02),
            run("second", 0.10, 0.14, 0.12, 0.02),
        ])
    }

    #[test]
    fn locate_ignores_case_and_whitespace() {
        let pt = sample();
        // "hello world" with a space matches "Hello"+"World" (no space stored).
        let rects = pt.locate("hello world", 0);
        assert_eq!(rects.len(), 1); // one line
        let r = rects[0];
        // Spans from Hello's x to World's right edge.
        assert!((r.x - 0.10).abs() < 1e-4);
        assert!((r.right() - 0.32).abs() < 1e-4);
    }

    #[test]
    fn selected_text_keeps_line_breaks() {
        let pt = sample();
        let from = NormPoint { x: 0.11, y: 0.11 };
        let to = NormPoint { x: 0.2, y: 0.15 };
        assert_eq!(
            pt.selected_text(from, to).as_deref(),
            Some("Hello World\nsecond")
        );
    }

    #[test]
    fn selected_text_keeps_line_breaks_around_blank_runs_in_both_directions() {
        let pt = PageText::new(vec![
            run("Hello", 0.1, 0.1, 0.1, 0.02),
            run(" ", 0.21, 0.1, 0.02, 0.02),
            run("world", 0.1, 0.2, 0.1, 0.02),
            run(" ", 0.21, 0.2, 0.02, 0.02),
        ]);
        let from = NormPoint { x: 0.11, y: 0.11 };
        let to = NormPoint { x: 0.22, y: 0.21 };
        assert_eq!(pt.selected_text(from, to).as_deref(), Some("Hello\nworld"));
        assert_eq!(pt.selected_text(to, from).as_deref(), Some("Hello\nworld"));
    }

    #[test]
    fn cross_page_highlights_follow_run_order_in_both_directions() {
        let text = PageText::new(vec![
            run("first", 0.9, 0.8, 0.05, 0.02),
            run("middle", 0.5, 0.4, 0.08, 0.02),
            run("last", 0.05, 0.1, 0.05, 0.02),
        ]);
        let inside_middle = NormPoint { x: 0.54, y: 0.41 };
        let first = PagePoint {
            page: 2,
            point: inside_middle,
        };
        let last = PagePoint {
            page: 5,
            point: inside_middle,
        };
        let empty = PageText::new(Vec::new());
        let rects = |indices: &[usize]| {
            indices
                .iter()
                .map(|&i| text.runs[i].rect)
                .collect::<Vec<_>>()
        };
        for (anchor, head) in [(first, last), (last, first)] {
            let selection = DocumentSelection { anchor, head };
            let highlighted = |page| {
                selection
                    .runs_on(page, &text)
                    .map(|runs| text.rects_for_runs(runs))
            };
            assert_eq!(highlighted(1), None);
            assert_eq!(highlighted(2), Some(rects(&[2, 1])));
            assert_eq!(highlighted(3), Some(rects(&[2, 1, 0])));
            assert!(selection.runs_on(4, &empty).is_none());
            assert_eq!(highlighted(5), Some(rects(&[1, 0])));
            assert_eq!(highlighted(6), None);
        }
    }

    fn select(
        pages: &[PageText],
        start: (usize, usize),
        end: (usize, usize),
    ) -> (String, Option<String>) {
        let point = |(page, index): (usize, usize)| {
            let rect = pages[page].runs[index].rect;
            PagePoint {
                page,
                point: NormPoint {
                    x: rect.x + rect.w / 2.,
                    y: rect.center_y(),
                },
            }
        };
        let anchor = point(start);
        let head = point(end);
        let forward = DocumentSelection { anchor, head }.text(|i| pages.get(i));
        let reverse = DocumentSelection {
            anchor: head,
            head: anchor,
        }
        .text(|i| pages.get(i));
        assert_eq!(forward, reverse);
        (forward.0, forward.1)
    }

    #[test]
    fn cross_page_checks_whole_lines_but_returns_only_selected_runs_in_draw_order() {
        let page = |number, x| {
            PageText::new(vec![
                run("Chapter", 0.4, 0.03, 0.2, 0.012),
                run("before", 0.1, 0.4, 0.3, 0.02),
                run("after", 0.1, 0.2, 0.3, 0.02),
                run(number, x, 0.95, 0.02, 0.012),
            ])
        };
        let pages = [page("19", 0.9), page("20", 0.08), page("21", 0.9)];
        assert_eq!(
            select(&pages, (0, 2), (2, 1)),
            (
                "after\n19\nChapter\nbefore\nafter\n20\nChapter\nbefore".into(),
                Some("after\nbefore\nafter\nbefore".into())
            )
        );
        assert_eq!(
            select(&pages, (0, 3), (1, 0)),
            ("19\nChapter".into(), Some(String::new()))
        );
        assert_eq!(select(&pages, (0, 2), (0, 3)), ("after\n19".into(), None));
    }

    #[test]
    fn cross_page_recognizes_mirrored_running_titles_and_circled_notes() {
        let pages = [
            PageText::new(vec![
                run("书名", 0.08, 0.03, 0.12, 0.015),
                run("32", 0.88, 0.03, 0.04, 0.015),
                run("正文", 0.1, 0.3, 0.2, 0.02),
                run("①", 0.3, 0.3, 0.02, 0.02),
                run("①注释", 0.1, 0.85, 0.2, 0.014),
            ]),
            PageText::new(vec![
                run("33", 0.08, 0.03, 0.04, 0.015),
                run("书名", 0.8, 0.03, 0.12, 0.015),
                run("续文", 0.1, 0.2, 0.2, 0.02),
            ]),
        ];
        assert_eq!(
            select(&pages, (0, 2), (1, 2)).1.as_deref(),
            Some("正文①\n续文")
        );
    }

    #[test]
    fn cross_page_keeps_unconfirmed_numbers_lists_and_repeated_body_lines() {
        let page = |year, item| {
            PageText::new(vec![
                run("Repeated body", 0.1, 0.07, 0.3, 0.02),
                run("next line", 0.1, 0.094, 0.3, 0.02),
                run("paragraph", 0.1, 0.5, 0.3, 0.02),
                run(year, 0.1, 0.8, 0.2, 0.012),
                run(item, 0.1, 0.9, 0.3, 0.012),
            ])
        };
        let pages = [
            page("2026 results", "1. list item"),
            page("2025 results", "2. list item"),
        ];
        assert_eq!(select(&pages, (0, 0), (1, 4)).1, None);
    }

    #[test]
    fn cross_page_matches_the_whole_note_marker_even_outside_the_selection() {
        let pages = [
            PageText::new(vec![
                run("Body", 0.1, 0.3, 0.2, 0.02),
                run("12", 0.3, 0.3, 0.02, 0.012),
                run("end", 0.1, 0.6, 0.2, 0.02),
                run("1. item", 0.1, 0.72, 0.2, 0.014),
                run("12. footnote", 0.1, 0.81, 0.2, 0.014),
                run("continued", 0.11, 0.83, 0.2, 0.014),
                run("2026", 0.5, 0.96, 0.05, 0.014),
            ]),
            PageText::new(vec![]),
            sample(),
        ];
        assert_eq!(
            select(&pages, (0, 2), (2, 0)).1.as_deref(),
            Some("end\n1. item\n2026\nHello")
        );
        assert_eq!(
            select(&pages, (0, 4), (0, 5)),
            ("12. footnote\ncontinued".into(), None)
        );
    }

    #[test]
    fn locate_missing_is_empty() {
        assert!(sample().locate("absent", 0).is_empty());
    }

    #[test]
    fn locate_occurrence_index() {
        let pt = PageText::new(vec![
            run("cat", 0.1, 0.1, 0.06, 0.02),
            run("cat", 0.1, 0.2, 0.06, 0.02),
        ]);
        assert_eq!(pt.locate("cat", 0)[0].y, 0.1);
        assert_eq!(pt.locate("cat", 1)[0].y, 0.2);
        assert!(pt.locate("cat", 2).is_empty());
    }

    #[test]
    fn multi_line_match_yields_a_rect_per_line() {
        // "Helloworldsecond" spans two lines (Hello+World on line 1, second on line 2).
        let rects = sample().locate("HelloWorldsecond", 0);
        assert_eq!(rects.len(), 2);
        assert!(rects[0].y < rects[1].y);
    }

    #[test]
    fn text_reconstruction_inserts_space_and_newline() {
        let t = sample().text();
        assert_eq!(t, "Hello World\nsecond");
    }

    #[test]
    fn word_context_crosses_a_space_at_the_baseline_of_short_letters() {
        let page = PageText::new(vec![
            run("My ", 0.10, 0.10, 0.09, 0.02),
            run("bank", 0.19, 0.10, 0.10, 0.02),
            run(" ", 0.29, 0.12, 0.002, 0.002),
            run("account", 0.30, 0.111, 0.12, 0.009),
        ]);
        for (i, sentence) in [(1, "My <w>bank</w> account"), (3, "My bank <w>account</w>")] {
            let point = PagePoint {
                page: 0,
                point: NormPoint {
                    x: page.runs[i].rect.x + 0.01,
                    y: page.runs[i].rect.center_y(),
                },
            };
            let selection = DocumentSelection {
                anchor: point,
                head: point,
            };
            assert_eq!(selection.text(|_| Some(&page)).2.as_deref(), Some(sentence));
        }
    }

    #[test]
    fn letter_spacing_keeps_words_whole_and_recorded_space_breaks_them() {
        // Tracked "Counters for": the letters have small intra-word gaps that must NOT
        // split (the old 0.25*line_h gap heuristic mis-read them as spaces — "Co u nte
        // rs"), and the PDF's own space glyph (text " ", sitting low at the baseline so
        // its center_y differs from the letters') provides the single word break —
        // without forcing a line break (it must be excluded from the baseline compare).
        let mut runs = Vec::new();
        for (i, c) in "Counters".chars().enumerate() {
            runs.push(run(
                &c.to_string(),
                0.10 + i as f32 * 0.025,
                0.10,
                0.02,
                0.02,
            ));
        }
        runs.push(run(" ", 0.30, 0.125, 0.002, 0.002));
        for (i, c) in "for".chars().enumerate() {
            runs.push(run(
                &c.to_string(),
                0.31 + i as f32 * 0.025,
                0.10,
                0.02,
                0.02,
            ));
        }
        let pt = PageText::new(runs);
        assert_eq!(pt.text(), "Counters for");
        // And a drag across both words yields the same clean, single-spaced quote.
        let sel = pt
            .select(
                NormPoint { x: 0.105, y: 0.11 },
                NormPoint { x: 0.370, y: 0.11 },
            )
            .unwrap();
        assert_eq!(sel.quote, "Counters for");
    }

    #[test]
    fn select_spans_runs_into_a_quote() {
        let pt = sample();
        // Drag from inside "Hello" to inside "World".
        let sel = pt
            .select(
                NormPoint { x: 0.12, y: 0.11 },
                NormPoint { x: 0.27, y: 0.11 },
            )
            .unwrap();
        assert_eq!(sel.quote, "Hello World");
        assert_eq!(sel.occurrence, 0);
        assert_eq!(sel.rects.len(), 1);
    }

    #[test]
    fn select_occurrence_counts_earlier_matches() {
        let pt = PageText::new(vec![
            run("cat", 0.1, 0.1, 0.06, 0.02),
            run("cat", 0.1, 0.2, 0.06, 0.02),
        ]);
        // Selecting the second "cat" reports occurrence 1.
        let sel = pt
            .select(NormPoint { x: 0.12, y: 0.2 }, NormPoint { x: 0.14, y: 0.2 })
            .unwrap();
        assert_eq!(sel.quote, "cat");
        assert_eq!(sel.occurrence, 1);
    }

    #[test]
    fn find_matches_returns_all_occurrences_in_reading_order() {
        let pt = PageText::new(vec![
            run("cat", 0.1, 0.1, 0.06, 0.02),
            run("dog", 0.1, 0.2, 0.06, 0.02),
            run("cat", 0.1, 0.3, 0.06, 0.02),
        ]);
        let ms = pt.find_matches("CAT"); // case-insensitive
        assert_eq!(ms.len(), 2);
        assert_eq!(ms[0][0].y, 0.1); // first occurrence, top
        assert_eq!(ms[1][0].y, 0.3); // second, lower
        assert!(pt.find_matches("zebra").is_empty());
    }
}
