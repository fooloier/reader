use anyhow::{Context, Result, ensure};
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use roxmltree::Node;
use serde::Serialize;
use std::{borrow::Cow, fs::File, path::Path, sync::Arc};

mod web;
pub use web::{ORIGIN as WEB_ORIGIN, SCHEME as WEB_SCHEME, WebPublication, book_href};

#[derive(Clone, Debug, Serialize)]
pub struct TocEntry {
    pub title: String,
    pub href: String,
    pub depth: usize,
}
#[derive(Clone, Debug, Serialize)]
pub struct Chapter {
    pub href: String,
    pub anchors: Vec<String>,
}
pub struct EpubBook {
    pub chapters: Vec<Chapter>,
    pub toc: Vec<TocEntry>,
    pub publication: Arc<WebPublication>,
}

impl EpubBook {
    pub fn open(path: &Path) -> Result<Self> {
        Self::from_epub(&rbook::Epub::read(File::open(path)?)?)
    }

    pub(crate) fn from_epub(epub: &rbook::Epub) -> Result<Self> {
        let mut chapters = Vec::new();
        let mut publication = WebPublication::default();
        let mut total = 0;
        for entry in epub.spine().iter().filter(|e| e.is_linear()) {
            let entry = entry.manifest_entry().context("EPUB 正文资源缺失")?;
            let content = entry.read_str()?;
            total += content.len();
            ensure!(total < 32 * 1024 * 1024, "EPUB 正文超过 32 MiB 上限");
            let href = canonical_href(entry.href().as_ref());
            chapters.push(publication.add_chapter(&href, &content)?);
        }
        ensure!(!chapters.is_empty(), "EPUB 没有可阅读的章节");
        let mut toc = Vec::new();
        if let Some(root) = epub.toc().contents() {
            for entry in root.flatten() {
                if let Some(href) = entry.href() {
                    toc.push(TocEntry {
                        title: entry.label().into(),
                        href: canonical_href(href.as_ref()),
                        depth: entry.depth().saturating_sub(1),
                    });
                }
            }
        }
        publication.add_assets(epub.manifest())?;
        Ok(Self {
            chapters,
            toc,
            publication: Arc::new(publication),
        })
    }

    pub fn destination(&self, href: &str) -> Option<(usize, usize)> {
        let normalized = canonical_href(href);
        let (path, fragment) = normalized.split_once('#').unwrap_or((&normalized, ""));
        let chapter = self.chapters.iter().position(|c| c.href == path)?;
        if fragment.is_empty() {
            return Some((chapter, 0));
        }
        let fragment = percent_decode_str(fragment).decode_utf8().ok()?;
        let block = self.chapters[chapter]
            .anchors
            .iter()
            .position(|a| a == &fragment)?;
        Some((chapter, block))
    }
}

pub fn encode_component(value: &str) -> String {
    const SAFE: &percent_encoding::AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'~');
    utf8_percent_encode(value, SAFE).to_string()
}

fn canonical_component(value: &str) -> String {
    encode_component(&percent_decode_str(value).decode_utf8_lossy())
}

fn canonical_href(value: &str) -> String {
    if value
        .split(['/', '#', '?'])
        .next()
        .is_some_and(|part| part.contains(':'))
        || value.starts_with("//")
    {
        return value.into();
    }
    let (path, fragment) = value
        .split_once('#')
        .map_or((value, None), |(p, f)| (p, Some(f)));
    let path = path.split('?').next().unwrap_or(path);
    let mut parts = Vec::new();
    for part in path.split('/') {
        let part = canonical_component(part);
        match part.as_str() {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    let mut result = format!("/{}", parts.join("/"));
    if let Some(fragment) = fragment {
        result.push('#');
        result.push_str(&canonical_component(fragment));
    }
    result
}

fn xml_entities(content: &str) -> Result<Cow<'_, str>> {
    ensure!(
        content.len() <= 32 * 1024 * 1024,
        "EPUB 章节超过 32 MiB 上限"
    );
    if !content.contains('&') && !content.contains("<!") {
        return Ok(Cow::Borrowed(content));
    }
    let mut output = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(start) = rest.find(['<', '&']) {
        output.push_str(&rest[..start]);
        rest = &rest[start..];
        if rest.starts_with("<!--") || rest.starts_with("<![CDATA[") {
            let end = if rest.starts_with("<!--") {
                "-->"
            } else {
                "]]>"
            };
            let length = rest.find(end).context("EPUB XML 注释或 CDATA 未结束")? + end.len();
            output.push_str(&rest[..length]);
            rest = &rest[length..];
        } else if rest.starts_with("<!DOCTYPE") {
            let mut quote = None;
            let end = rest.char_indices().skip(9).find_map(|(i, c)| {
                match (quote, c) {
                    (None, '\'' | '"') => quote = Some(c),
                    (Some(q), _) if c == q => quote = None,
                    (None, '[' | '>') => return Some((i, c)),
                    _ => {}
                }
                None
            });
            let (end, c) = end.context("EPUB DOCTYPE 未结束")?;
            ensure!(c == '>', "EPUB 不支持自定义 DTD 实体");
            rest = &rest[end + 1..];
        } else if rest.starts_with('&') {
            let length = rest[1..]
                .bytes()
                .take(40)
                .take_while(|c| c.is_ascii_alphanumeric())
                .count()
                + 1;
            if rest.as_bytes().get(length) == Some(&b';')
                && let Some(&(a, b)) = markup5ever::data::NAMED_ENTITIES.get(&rest[1..=length])
            {
                output.push_str(&format!("&#{a};"));
                if b != 0 {
                    output.push_str(&format!("&#{b};"));
                }
                rest = &rest[length + 1..];
                continue;
            }
            output.push('&');
            rest = &rest[1..];
        } else {
            output.push('<');
            rest = &rest[1..];
        }
    }
    output.push_str(rest);
    Ok(Cow::Owned(output))
}

fn parse_xhtml(content: &str) -> Result<roxmltree::Document<'_>> {
    let doc = roxmltree::Document::parse_with_options(
        content,
        roxmltree::ParsingOptions {
            nodes_limit: 100_000,
            ..Default::default()
        },
    )
    .context("EPUB XHTML 无效")?;
    ensure!(
        doc.descendants()
            .all(|node| node.ancestors().take(130).count() <= 128),
        "EPUB XHTML 嵌套超过 128 层"
    );
    Ok(doc)
}

fn chapter_body<'doc, 'input>(
    doc: &'doc roxmltree::Document<'input>,
) -> Result<Node<'doc, 'input>> {
    doc.descendants()
        .find(|n| n.has_tag_name("body"))
        .or_else(|| {
            doc.root_element()
                .has_tag_name("svg")
                .then(|| doc.root_element())
        })
        .context("EPUB 章节缺少正文")
}

fn is_paragraph(node: Node<'_, '_>) -> bool {
    const HEADINGS: &[&str] = &["h1", "h2", "h3", "h4", "h5", "h6"];
    const BLOCKS: &[&str] = &["p", "ul", "ol", "table", "blockquote", "pre", "hr", "dt"];
    let text = |tag: &str| HEADINGS.contains(&tag) || BLOCKS.contains(&tag);
    const CONTAINERS: &[&str] = &["div", "section", "article", "figure", "dd"];
    let tag = node.tag_name().name();
    tag == "img"
        || text(tag)
        || (CONTAINERS.contains(&tag)
            && !node.children().any(|child| {
                let tag = child.tag_name().name();
                text(tag)
                    || CONTAINERS.contains(&tag)
                    || matches!(
                        tag,
                        "body" | "main" | "aside" | "nav" | "header" | "footer" | "dl"
                    )
            }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(content: &str) -> Result<Chapter> {
        WebPublication::default().add_chapter("/OPS/one.xhtml", content)
    }

    #[test]
    fn links_and_inline_spacing_survive_in_the_chapter() {
        let mut publication = WebPublication::default();
        let body = r#"<html><body><p id="a">Some <b>bold</b> and <i>italic</i> text.</p><a href="b.xhtml#next">Next</a></body></html>"#;
        publication.add_chapter("/OPS/one.xhtml", body).unwrap();
        let (_, bytes) = publication
            .resource("reader-epub://book/OPS/one.xhtml")
            .unwrap();
        let html = std::str::from_utf8(&bytes).unwrap();
        assert!(html.contains("Some <b>bold</b> and <i>italic</i> text."));
        assert!(html.contains(r#"<a href="b.xhtml#next">Next</a>"#));
    }

    #[test]
    fn svg_and_empty_chapters_have_a_start_position() {
        let mut publication = WebPublication::default();
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><image xlink:href="image%20%23.png"/></svg>"#;
        let cover = publication.add_chapter("/cover.svg", svg).unwrap();
        let (mime, bytes) = publication
            .resource("reader-epub://book/cover.svg")
            .unwrap();
        assert!(mime.starts_with("image/svg+xml"));
        assert_eq!(&*bytes, svg.as_bytes());
        assert_eq!(cover.anchors, [""]);
        assert_eq!(chapter("<html><body/></html>").unwrap().anchors, [""]);
    }

    #[test]
    fn xhtml_entities_and_markup_are_bounded_and_xml_safe() {
        let source = r#"<?xml version="1.0"?><!DOCTYPE html><html><body><p id="&copy;">&amp;nbsp; <![CDATA[&nbsp;]]> &NotEqualTilde;</p><img src="a%20b.png" alt="a &quot; ] ) &amp; b"/></body></html>"#;
        assert_eq!(chapter(source).unwrap().anchors[1], "©");
        let normalized = xml_entities(source).unwrap();
        let doc = parse_xhtml(&normalized).unwrap();
        let text: String = doc
            .descendants()
            .filter(|n| n.is_text())
            .filter_map(|n| n.text())
            .collect();
        assert_eq!(text, "&nbsp; &nbsp; ≂̸");
        assert!(
            chapter(r#"<!DOCTYPE html [<!ENTITY x "boom">]><html><body>&x;</body></html>"#)
                .is_err()
        );
        let deep = format!(
            "<html><body>{}x{}</body></html>",
            "<div>".repeat(130),
            "</div>".repeat(130)
        );
        assert!(chapter(&deep).is_err());
        assert!(chapter("<html><body>&#0;</body></html>").is_err());
        assert!(chapter("<html><body>&custom;</body></html>").is_err());
    }

    #[test]
    fn url_components_resolve_once_and_unknown_fragments_are_disabled() {
        let href = "/OPS/%E4%B8%AD%E6%96%87%20%2520%23.xhtml";
        let mut publication = WebPublication::default();
        let chapter = publication
            .add_chapter(
                href,
                r#"<html><body><p id="节 %20#">目标</p></body></html>"#,
            )
            .unwrap();
        let book = EpubBook {
            chapters: vec![chapter],
            toc: vec![],
            publication: Arc::new(publication),
        };
        assert_eq!(
            book.destination("/OPS/中文%20%2520%23.xhtml#节%20%2520%23"),
            Some((0, 1))
        );
        assert_eq!(book.destination(&format!("{href}#missing")), None);
    }

    #[test]
    fn generated_anchors_do_not_shadow_the_books_ids() {
        let chapter = chapter(r#"<html><body><section><p>first</p><p id="block-0">second</p><div id="outer">before<p id="inner">nested</p>after</div></section></body></html>"#).unwrap();
        assert_eq!(
            chapter.anchors,
            ["", "block-0-", "block-0", "outer", "inner"]
        );
    }
}
