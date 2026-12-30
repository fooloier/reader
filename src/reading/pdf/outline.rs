//! PDF bookmarks and links. Only explicit page destinations are resolved.

use std::collections::{HashMap, HashSet};

use hayro::hayro_syntax::{
    Pdf,
    object::{Array, Dict, MaybeRef, Name, ObjRef, Rect, String as PdfString},
    page::{Page, Rotation},
};

type PageIndex = HashMap<ObjRef, usize>;
const MAX_ITEMS: usize = 10_000;
const MAX_DEPTH: usize = 32;

pub struct OutlineItem {
    pub title: String,
    pub level: usize,
    pub page: Option<usize>,
}

pub enum LinkTarget {
    Page(usize),
    Uri(String),
}

pub struct PdfLink {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub target: LinkTarget,
}

pub fn navigation(doc: &Pdf) -> (Vec<OutlineItem>, Vec<Vec<PdfLink>>) {
    let xref = doc.xref();
    let catalog = xref.get::<Dict>(xref.root_id());
    let mut index = PageIndex::new();
    if let Some(root) = catalog.as_ref().and_then(|d| d.get_ref("Pages")) {
        walk_pages(doc, root, 0, &mut HashSet::new(), &mut index);
    }

    let mut items = Vec::new();
    let mut visited = HashSet::new();
    let mut stack = Vec::new();
    if let Some(first) = catalog.and_then(|d| d.get::<Dict>("Outlines")?.get_ref("First")) {
        stack.push((first, 0));
    }
    while let Some((id, level)) = stack.pop() {
        if items.len() >= MAX_ITEMS {
            break;
        }
        if !visited.insert(id) {
            continue;
        }
        let Some(item) = xref.get::<Dict>(id.into()) else {
            continue;
        };
        if let Some(title) = item.get::<PdfString>("Title") {
            let dest = item
                .get::<Array>("Dest")
                .or_else(|| item.get::<Dict>("A")?.get::<Array>("D"));
            items.push(OutlineItem {
                title: decode_pdf_string(title.as_bytes()),
                level,
                page: dest.and_then(|d| dest_array_page(&d, &index)),
            });
        }
        if let Some(next) = item.get_ref("Next") {
            stack.push((next, level));
        }
        if level < MAX_DEPTH
            && let Some(child) = item.get_ref("First")
        {
            stack.push((child, level + 1));
        }
    }
    let links = doc.pages().iter().map(|p| page_links(p, &index)).collect();
    (items, links)
}

fn dest_array_page(dest: &Array, page_index: &PageIndex) -> Option<usize> {
    let MaybeRef::Ref(page) = dest.raw_iter().next()? else {
        return None;
    };
    page_index.get(&page).copied()
}

fn page_links(page: &Page<'_>, index: &PageIndex) -> Vec<PdfLink> {
    let cb = page.crop_box();
    let (pw, ph) = (cb.width(), cb.height());
    if !matches!(page.rotation(), Rotation::None) || pw <= 0. || ph <= 0. {
        return vec![];
    }
    let Some(annots) = page.raw().get::<Array>("Annots") else {
        return vec![];
    };
    annots
        .iter::<Dict>()
        .filter_map(|annot| {
            if annot.get::<Name>("Subtype")?.as_str() != "Link" {
                return None;
            }
            let target = link_target(&annot, index)?;
            let r = annot.get::<Rect>("Rect")?;
            let (x0, x1) = (r.x0.min(r.x1), r.x0.max(r.x1));
            let (y0, y1) = (r.y0.min(r.y1), r.y0.max(r.y1));
            // PDF uses a bottom-left origin. The rendered crop box starts at the top left.
            Some(PdfLink {
                x: (((x0 - cb.x0) / pw) as f32).clamp(0., 1.),
                y: (((cb.y1 - y1) / ph) as f32).clamp(0., 1.),
                w: (((x1 - x0) / pw) as f32).clamp(0., 1.),
                h: (((y1 - y0) / ph) as f32).clamp(0., 1.),
                target,
            })
        })
        .collect()
}

/// Only HTTP(S) links without whitespace or control characters may reach the system URL opener.
fn is_safe_external_uri(uri: &str) -> bool {
    !uri.chars().any(|c| c.is_whitespace() || c.is_control())
        && ["http://", "https://"].iter().any(|scheme| {
            uri.as_bytes()
                .get(..scheme.len())
                .is_some_and(|got| got.eq_ignore_ascii_case(scheme.as_bytes()))
        })
}

/// Resolve a `/Link` annotation's target: `/Dest`, or an `/A` action (`/URI` for
/// external links, `/GoTo` for internal jumps).
fn link_target(annot: &Dict, page_index: &PageIndex) -> Option<LinkTarget> {
    if let Some(dest) = annot.get::<Array>("Dest") {
        return dest_array_page(&dest, page_index).map(LinkTarget::Page);
    }
    let action = annot.get::<Dict>("A")?;
    match action.get::<Name>("S").as_ref().map(|n| n.as_str()) {
        Some("URI") => {
            let uri = decode_pdf_string(action.get::<PdfString>("URI")?.as_bytes());
            if !is_safe_external_uri(&uri) {
                // Dropped here rather than at the click: no annotation, no
                // overlay, so a hostile URI never even reads as clickable.
                log::warn!("pdf: dropped link annotation with unsupported URI scheme");
                return None;
            }
            Some(LinkTarget::Uri(uri))
        }
        Some("GoTo") => {
            dest_array_page(&action.get::<Array>("D")?, page_index).map(LinkTarget::Page)
        }
        _ => None,
    }
}

fn walk_pages(
    doc: &Pdf,
    r: ObjRef,
    depth: usize,
    visited: &mut HashSet<ObjRef>,
    map: &mut PageIndex,
) {
    if depth > MAX_DEPTH || !visited.insert(r) {
        return;
    }
    let xref = doc.xref();
    let Some(dict) = xref.get::<Dict>(r.into()) else {
        return;
    };
    // An internal node has `/Kids`; a leaf is a `/Page`.
    if let Some(kids) = dict.get::<Array>("Kids") {
        for kid in kids.raw_iter() {
            if let MaybeRef::Ref(kr) = kid {
                walk_pages(doc, kr, depth + 1, visited, map);
            }
        }
    } else {
        map.insert(r, map.len());
    }
}

/// Decode a PDF text string: UTF-16BE when it carries the BOM, otherwise treated
/// as Latin-1 (a close-enough stand-in for PDFDocEncoding for titles).
fn decode_pdf_string(bytes: &[u8]) -> String {
    let text = if bytes.starts_with(&[0xFE, 0xFF]) {
        reader_runtime::formats::decode_pdf_string(bytes)
    } else {
        bytes.iter().copied().map(char::from).collect()
    };
    text.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16be_bom_decodes() {
        // "Hi" in UTF-16BE with BOM.
        let b = [0xFE, 0xFF, 0x00, b'H', 0x00, b'i'];
        assert_eq!(decode_pdf_string(&b), "Hi");
    }

    #[test]
    fn latin1_decodes_and_trims() {
        assert_eq!(decode_pdf_string(b"  Intro  "), "Intro");
        assert_eq!(decode_pdf_string(&[b'C', 0xE9]), "Cé"); // 0xE9 = é in Latin-1
    }

    #[test]
    fn only_http_uris_survive() {
        assert!(is_safe_external_uri("https://example.com"));
        assert!(is_safe_external_uri("HTTP://EXAMPLE.COM"));
        for bad in [
            "file:///etc/passwd",
            "smb://evil/share",
            "javascript:alert(1)",
            "mailto:a@b.c",
            "//evil.com",
            r"\\evil\share",
            " javascript:alert(1)",
            "java\tscript:x",
            "",
        ] {
            assert!(!is_safe_external_uri(bad), "should reject {bad:?}");
        }
    }
}
