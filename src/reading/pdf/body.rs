use super::{DocumentSelection, PageText};
use crate::reading::translation::word::{CONTEXT_SIDE, marked_sentence, selected_word};
use std::collections::HashSet;

impl DocumentSelection {
    pub(crate) fn text<'a>(
        self,
        page: impl Fn(usize) -> Option<&'a PageText>,
    ) -> (String, Option<String>, Option<String>) {
        if self.anchor.page == self.head.page {
            let i = self.anchor.page;
            let Some((page, range)) = page(i).and_then(|p| Some((p, self.runs_on(i, p)?))) else {
                return Default::default();
            };
            let raw = page.text_for_runs(range.clone()).unwrap_or_default();
            let context = selected_word(&raw).and_then(|word| page.word_context(range, word));
            return (raw, None, context);
        }
        let mut pages: Vec<_> = self.pages().map(|i| page(i).map(Layout::new)).collect();
        for i in 1..pages.len() {
            let (before, after) = pages.split_at_mut(i);
            if let (Some(a), Some(b)) = (&mut before[i - 1], &mut after[0]) {
                a.mark_shared_margins(b);
            }
        }
        let mut raw = Vec::new();
        let mut body = Vec::new();
        for (i, layout) in self.pages().zip(pages) {
            let Some(layout) = layout else {
                continue;
            };
            let text = layout.page;
            let Some(range) = self.runs_on(i, text) else {
                continue;
            };
            raw.extend(text.text_for_runs(range.clone()));
            body.extend(PageText::readable_text(
                range.filter(|&j| !layout.skip[j]).map(|j| &text.runs[j]),
            ));
        }
        let raw = raw.join("\n");
        let body = body.join("\n");
        let changed = body != raw;
        (raw, changed.then_some(body), None)
    }
}

struct Layout<'a> {
    page: &'a PageText,
    lines: Vec<Line>,
    skip: Vec<bool>,
}

struct Line {
    ids: Vec<usize>,
    baseline: f32,
    em: f32,
    left: f32,
    right: f32,
}

impl PageText {
    fn word_context(&self, range: std::ops::RangeInclusive<usize>, word: &str) -> Option<String> {
        let (first, last) = range.into_inner();
        let mut lo = first;
        let mut hi = last;
        let adjacent = |i: usize| {
            let a = self.runs[i].rect;
            let b = self.runs[i + 1].rect;
            let dy = b.center_y() - a.center_y();
            let height = a.h.max(b.h);
            dy >= -0.6 * height && dy <= 1.8 * height && b.x - a.right() < 0.08
        };
        while lo > first.saturating_sub(CONTEXT_SIDE) && adjacent(lo - 1) {
            lo -= 1;
        }
        while hi + 1 < self.runs.len() && hi - last < CONTEXT_SIDE && adjacent(hi) {
            hi += 1;
        }
        let prefix = Self::join_runs(&self.runs[lo..=last], false);
        let start = prefix.rfind(word)?;
        if prefix[start + word.len()..]
            .chars()
            .any(char::is_alphanumeric)
        {
            return None;
        }
        let text = Self::join_runs(&self.runs[lo..=hi], false);
        marked_sentence(&text, start, word)
    }

    fn compact_text(&self, ids: &[usize]) -> String {
        ids.iter().map(|&i| self.runs[i].text.as_str()).collect()
    }
}

impl Line {
    fn mark(&self, skip: &mut [bool]) {
        for &i in &self.ids {
            skip[i] = true;
        }
    }

    fn margin_label(&self, page: &PageText) -> (String, Option<u32>) {
        let runs = &page.runs;
        let mut parts = self
            .ids
            .chunk_by(|&a, &b| runs[b].rect.x - runs[a].rect.right() < 0.08);
        if let (Some(left), Some(right), None) = (parts.next(), parts.next(), parts.next()) {
            let (left, right) = (page.compact_text(left), page.compact_text(right));
            if let Some(n) = page_number(&left) {
                return (right, Some(n));
            }
            if let Some(n) = page_number(&right) {
                return (left, Some(n));
            }
        }
        let text = page.compact_text(&self.ids);
        match page_number(&text) {
            Some(n) => (String::new(), Some(n)),
            None => (text, None),
        }
    }

    fn collect_markers(&self, page: &PageText, markers: &mut HashSet<String>) {
        let raised = |i: &usize| {
            let r = &page.runs[*i];
            (r.em < self.em * 0.9 && self.baseline - r.baseline > self.em * 0.18)
                || r.text.starts_with(|c| matches!(c, '①'..='⑳'))
        };
        for group in self.ids.chunk_by(|a, b| raised(a) == raised(b)) {
            if raised(&group[0]) {
                markers.insert(page.compact_text(group));
            }
        }
    }
}

impl<'a> Layout<'a> {
    fn new(page: &'a PageText) -> Self {
        let runs = &page.runs;
        let mut ids: Vec<_> = (0..runs.len())
            .filter(|&i| !runs[i].text.trim().is_empty())
            .collect();
        ids.sort_unstable_by(|&a, &b| runs[a].baseline.total_cmp(&runs[b].baseline));
        let mut lines: Vec<Line> = Vec::new();
        for i in ids {
            let run = &runs[i];
            if let Some(line) = lines.last_mut()
                && (run.baseline - line.baseline).abs() <= run.em.max(line.em) * 0.5
            {
                line.ids.push(i);
                if run.em > line.em {
                    line.em = run.em;
                    line.baseline = run.baseline;
                }
                line.left = line.left.min(run.rect.x);
                line.right = line.right.max(run.rect.right());
            } else {
                lines.push(Line {
                    ids: vec![i],
                    baseline: run.baseline,
                    em: run.em,
                    left: run.rect.x,
                    right: run.rect.right(),
                });
            }
        }
        for line in &mut lines {
            line.ids
                .sort_by(|&a, &b| runs[a].rect.x.total_cmp(&runs[b].rect.x).then(a.cmp(&b)));
        }
        let mut layout = Self {
            page,
            lines,
            skip: vec![false; runs.len()],
        };
        layout.mark_footnotes();
        layout
    }

    fn margin(&self, top: bool) -> Option<usize> {
        let last = self.lines.len().checked_sub(1)?;
        let i = if top { 0 } else { last };
        let line = &self.lines[i];
        if (top && line.baseline > 0.12) || (!top && line.baseline < 0.88) {
            return None;
        }
        if last > 0 {
            let inner = &self.lines[if top { 1 } else { last - 1 }];
            if (line.baseline - inner.baseline).abs() < 1.45 * line.em {
                return None;
            }
        }
        Some(i)
    }

    fn mark_shared_margins(&mut self, next: &mut Self) {
        for top in [true, false] {
            let (Some(i), Some(j)) = (self.margin(top), next.margin(top)) else {
                continue;
            };
            let a = &self.lines[i];
            let b = &next.lines[j];
            let x = (a.left + a.right) * 0.5;
            let other_x = (b.left + b.right) * 0.5;
            if (a.baseline - b.baseline).abs() > 0.012
                || (x - other_x).abs().min((x + other_x - 1.).abs()) > 0.04
            {
                continue;
            }
            let (first, n) = a.margin_label(self.page);
            let (second, m) = b.margin_label(next.page);
            if first != second {
                continue;
            }
            let matching = match (n, m) {
                (Some(n), Some(m)) => n.checked_add(1) == Some(m),
                (None, None) => {
                    self.lines.len() > 1
                        && next.lines.len() > 1
                        && first.chars().any(char::is_alphabetic)
                }
                _ => false,
            };
            if matching {
                a.mark(&mut self.skip);
                b.mark(&mut next.skip);
            }
        }
    }

    fn body_size(&self) -> f32 {
        let runs = &self.page.runs;
        let mut sizes: Vec<_> = runs
            .iter()
            .filter(|r| {
                (0.12..0.75).contains(&r.baseline) && r.em > 0. && !r.text.trim().is_empty()
            })
            .map(|r| r.em)
            .collect();
        let mid = sizes.len() / 2;
        if sizes.is_empty() {
            0.
        } else {
            *sizes.select_nth_unstable_by(mid, f32::total_cmp).1
        }
    }

    fn mark_footnotes(&mut self) {
        let runs = &self.page.runs;
        let body = self.body_size();
        let mut markers = HashSet::new();
        let mut previous_note: Option<&Line> = None;
        for (j, line) in self.lines.iter().enumerate() {
            if line.em >= body * 0.95 {
                line.collect_markers(self.page, &mut markers);
            }
            if line.baseline < 0.65 {
                continue;
            }
            let tagged = line.ids.iter().all(|&i| runs[i].note);
            let small = line.em < body * 0.93;
            let continuation = previous_note.is_some_and(|prev| {
                (line.left - prev.left).abs() < 0.06
                    && (line.em - prev.em).abs() < prev.em * 0.12
                    && line.baseline - prev.baseline < prev.em * 1.7
            });
            let separated = j > 0 && line.baseline - self.lines[j - 1].baseline > body * 1.5;
            let starts_note = small
                && separated
                && marker(&self.page.compact_text(&line.ids)).is_some_and(|m| markers.contains(m));
            if tagged || starts_note || (small && continuation) {
                line.mark(&mut self.skip);
                previous_note = Some(line);
            } else {
                previous_note = None;
            }
        }
    }
}

fn marker(text: &str) -> Option<&str> {
    let text = text.trim_start_matches(['[', '(']);
    let first = text.chars().next()?;
    let len = match first {
        '*' | '†' | '‡' | '①'..='⑳' => first.len_utf8(),
        '0'..='9' => text.bytes().take_while(u8::is_ascii_digit).count(),
        _ => return None,
    };
    (len < text.len()).then_some(&text[..len])
}

fn page_number(text: &str) -> Option<u32> {
    let text = text.trim_matches(['-', '–', '—', '·', ' ', '(', ')']);
    let digits = text
        .strip_prefix("Page")
        .or_else(|| text.strip_prefix("page"))
        .or_else(|| text.strip_prefix('第')?.strip_suffix('页'))
        .unwrap_or(text);
    digits.trim().parse().ok()
}
