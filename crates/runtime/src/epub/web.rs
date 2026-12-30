use super::{Chapter, canonical_href, chapter_body, parse_xhtml, xml_entities};
use anyhow::{Context, Result, ensure};
use rbook::epub::manifest::EpubManifest;
use std::{collections::HashMap, sync::Arc};

pub const SCHEME: &str = "reader-epub";
pub const ORIGIN: &str = "reader-epub://book";

#[derive(Default)]
pub struct WebPublication {
    resources: HashMap<String, (&'static str, Arc<[u8]>)>,
}

impl WebPublication {
    pub fn resource(&self, url: &str) -> Option<(&'static str, Arc<[u8]>)> {
        let path = book_href(url)?.split(['#', '?']).next()?;
        self.resources.get(&canonical_href(path)).cloned()
    }

    pub fn image_hrefs(&self) -> impl Iterator<Item = &str> {
        self.resources
            .iter()
            .filter_map(|(href, (mime, _))| mime.starts_with("image/").then_some(href.as_str()))
    }

    pub(super) fn add_chapter(&mut self, href: &str, content: &str) -> Result<Chapter> {
        ensure!(is_package_path(href), "EPUB 章节路径无效");
        let content = xml_entities(content)?;
        let doc = parse_xhtml(&content)?;
        let body = chapter_body(&doc)?;
        let mime = match doc.root_element().tag_name().namespace() {
            Some("http://www.w3.org/2000/svg") => "image/svg+xml; charset=utf-8",
            Some("http://www.w3.org/1999/xhtml") => "application/xhtml+xml; charset=utf-8",
            _ => "text/html; charset=utf-8",
        };
        let ids: std::collections::HashSet<_> = body
            .descendants()
            .filter_map(|node| node.attribute("id").or_else(|| node.attribute("name")))
            .collect();
        let mut anchors = vec![String::new()];
        let mut edits = Vec::new();
        let mut ordinal = 0;
        for node in body.descendants().filter(|node| node.is_element()) {
            let tag = node.tag_name().name();
            let id = node
                .attribute("id")
                .or_else(|| {
                    node.has_tag_name("a")
                        .then(|| node.attribute("name"))
                        .flatten()
                })
                .filter(|id| !id.is_empty());
            let paragraph = matches!(
                tag,
                "p" | "h1"
                    | "h2"
                    | "h3"
                    | "h4"
                    | "h5"
                    | "h6"
                    | "ul"
                    | "ol"
                    | "table"
                    | "blockquote"
                    | "pre"
                    | "hr"
                    | "img"
                    | "dt"
            ) || (matches!(tag, "div" | "section" | "article" | "figure" | "dd")
                && !node.children().any(super::is_block));
            if id.is_none() && !paragraph {
                continue;
            }
            let anchor = id.map(str::to_owned).unwrap_or_else(|| {
                let mut key = format!("block-{ordinal}");
                while ids.contains(key.as_str()) {
                    key.push('-');
                }
                key
            });
            ordinal += usize::from(paragraph);
            let start = node.range().start + 1;
            let end = start
                + content[start..]
                    .find([' ', '\n', '\r', '\t', '/', '>'])
                    .context("EPUB 标签无效")?;
            edits.push((
                end..end,
                format!(" data-reader-block=\"{}\"", anchors.len()),
            ));
            anchors.push(anchor);
        }
        let mut markup = String::with_capacity(content.len());
        let mut cursor = 0;
        for node in doc.descendants().filter(|node| {
            let tag = node.tag_name().name();
            node.is_pi()
                || (tag.eq_ignore_ascii_case("link")
                    && !node.attribute("rel").is_some_and(|rel| {
                        rel.eq_ignore_ascii_case("stylesheet")
                            || rel.eq_ignore_ascii_case("alternate stylesheet")
                    }))
                || (tag.eq_ignore_ascii_case("meta")
                    && node
                        .attributes()
                        .any(|attr| attr.name().eq_ignore_ascii_case("http-equiv")))
        }) {
            edits.push((node.range(), String::new()));
        }
        edits.sort_by_key(|(range, _)| range.start);
        for (range, replacement) in edits {
            if range.start >= cursor {
                markup.push_str(&content[cursor..range.start]);
                markup.push_str(&replacement);
                cursor = range.end;
            }
        }
        markup.push_str(&content[cursor..]);
        self.resources
            .insert(href.to_owned(), (mime, markup.into_bytes().into()));
        Ok(Chapter {
            href: href.to_owned(),
            anchors,
        })
    }

    pub(super) fn add_assets(&mut self, manifest: EpubManifest<'_>) -> Result<()> {
        let mut total = 0;
        for entry in manifest.iter() {
            let href = canonical_href(entry.href().as_ref());
            let Some(mime) = asset_type(entry.media_type()) else {
                continue;
            };
            if !is_package_path(&href) || self.resources.contains_key(&href) {
                continue;
            }
            let bytes = entry.read_bytes()?;
            total += bytes.len();
            ensure!(
                total < 64 * 1024 * 1024,
                "EPUB 样式、字体与图片资源超过 64 MiB 上限"
            );
            self.resources.insert(href, (mime, bytes.into()));
        }
        Ok(())
    }
}

pub fn book_href(url: &str) -> Option<&str> {
    url.strip_prefix(ORIGIN)
        .filter(|path| path.starts_with('/') && !path.starts_with("//"))
}

fn is_package_path(href: &str) -> bool {
    href.starts_with('/') && !href.starts_with("//") && !href.contains('#')
}

fn asset_type(mime: &str) -> Option<&'static str> {
    Some(match mime {
        "text/css" => "text/css",
        "image/avif" => "image/avif",
        "image/gif" => "image/gif",
        "image/jpeg" => "image/jpeg",
        "image/png" => "image/png",
        "image/svg+xml" => "image/svg+xml",
        "image/webp" => "image/webp",
        "font/woff" | "application/x-font-woff" | "application/font-woff" => "font/woff",
        "font/woff2" | "application/font-woff2" => "font/woff2",
        "font/otf" | "application/x-font-otf" | "application/vnd.ms-opentype" => "font/otf",
        "font/ttf" | "application/x-font-ttf" => "font/ttf",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn web_chapter_keeps_xhtml_styles_and_explicit_anchors() {
        let mut web = WebPublication::default();
        let chapter = web
            .add_chapter(
                "/OPS/Text/chapter.xhtml",
                r#"<!DOCTYPE html SYSTEM "https://example.test/xhtml.dtd">
            <html xmlns="http://www.w3.org/1999/xhtml"><head>
            <link rel="prefetch" href="https://example.test/resource"/>
            <meta http-equiv="refresh" content="0; url=file:///etc/passwd"/>
            <link rel="stylesheet" href="../Styles/layout.css"/>
            </head><body><div id="章节" class="original">A&nbsp;<ruby>字<rt>じ</rt></ruby>
            <img src="../Images/cover%20art.png"/></div></body></html>"#,
            )
            .unwrap();
        assert_eq!(chapter.anchors[1], "章节");
        let (mime, bytes) = web
            .resource("reader-epub://book/OPS/Text/chapter.xhtml")
            .unwrap();
        assert!(mime.starts_with("application/xhtml+xml"));
        let markup = std::str::from_utf8(&bytes).unwrap();
        assert!(markup.contains(r#"href="../Styles/layout.css""#));
        assert!(markup.contains(r#"src="../Images/cover%20art.png""#));
        assert!(markup.contains("<ruby>字<rt>じ</rt></ruby>"));
        assert!(!markup.contains("example.test"));
        assert!(!markup.contains("file:///"));
    }

    #[test]
    fn web_resources_are_scoped_to_the_package_origin() {
        let mut web = WebPublication::default();
        let href = canonical_href("/OPS/Styles/原书.css");
        web.resources
            .insert(href, ("text/css", Arc::from(&b"body {}"[..])));
        assert!(
            web.resource("reader-epub://book/OPS/Styles/%E5%8E%9F%E4%B9%A6.css?v=1")
                .is_some()
        );
        for url in [
            "https://book/OPS/Styles/原书.css",
            "reader-epub://books/OPS/Styles/原书.css",
            "reader-epub://book@example.test/OPS/Styles/原书.css",
            "reader-epub://book/OPS/../secret.css",
            "file:///OPS/Styles/原书.css",
        ] {
            assert!(web.resource(url).is_none(), "{url}");
        }
        assert!(asset_type("text/javascript").is_none());
        assert!(asset_type("text/html").is_none());
    }
}
