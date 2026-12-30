use super::{
    Document, Reading,
    translation::word::{marked_sentence, selected_word},
};
use crate::ui;
use nsh_core::{element::NativeEvent, prelude::*};
use nsh_platform_linux::{
    ComponentContext, Components, NativeComponent,
    gtk4::{self as gtk, gio, glib, prelude::*},
};
use reader_core::EpubSettings;
use reader_runtime::epub::{WEB_ORIGIN, WEB_SCHEME, WebPublication, book_href};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use webkit6::{
    LoadEvent, NavigationPolicyDecision, NavigationType, NetworkSession, PolicyDecisionType,
    ResponsePolicyDecision, Settings, UserContentInjectedFrames, UserStyleLevel, UserStyleSheet,
    WebContext, WebView, prelude::*,
};

const COMPONENT: &str = "reader/epub-webview";
const CSP: &str = concat!(
    "default-src 'none'; style-src reader-epub: 'unsafe-inline'; ",
    "img-src reader-epub: data:; font-src reader-epub: data:; ",
    "base-uri 'none'; form-action 'none'; script-src 'none'; sandbox allow-same-origin allow-scripts",
);

static PUBLICATIONS: Mutex<BTreeMap<u64, Arc<WebPublication>>> = Mutex::new(BTreeMap::new());
static NEXT_PUBLICATION: AtomicU64 = AtomicU64::new(0);

pub(super) fn pane(reader: Rc<Reading>, document: Arc<Document>) -> impl IntoElement {
    let Document::Epub(book) = document.as_ref() else {
        unreachable!()
    };
    let publication = book.publication.clone();
    let id = NEXT_PUBLICATION.fetch_add(1, Ordering::Relaxed);
    PUBLICATIONS.lock().unwrap().insert(id, publication);
    cleanup(move || {
        PUBLICATIONS.lock().unwrap().remove(&id);
    });

    let navigation = reader.navigation;
    let style = reader.epub_style;
    let settings = reader.app.upgrade().unwrap().settings;
    let dark = computed(move || settings.with(|s| s.appearance == reader_core::Appearance::Dark));
    let source = document.clone();
    let session = reader.clone();
    let initial_fraction = reader.epub_fraction.get();
    effect(move || {
        style.get();
        dark.get();
        session.translation.invalidate();
        let (page, block) = session.position.get_untracked();
        let Document::Epub(book) = source.as_ref() else {
            unreachable!()
        };
        session.record_epub(book, page, block);
    });
    let source = document.clone();
    let previous = signal(ui::ChapterEdge::default());
    let next = signal(ui::ChapterEdge::default());
    effect(move || {
        navigation.get();
        previous.set(ui::ChapterEdge::default());
        next.set(ui::ChapterEdge::default());
    });
    let web = nsh_core::element::native(COMPONENT)
        .key(format!("epub-{id}"))
        .test_id("epub-webview")
        .label("EPUB 正文")
        .focusable(true)
        .flex_1()
        .min_h(px(0.))
        .prop("defaults", move || {
            let dark = dark.get();
            let theme = nsh_base::theme();
            let color = |c: AdaptiveColor| {
                if dark {
                    c.dark.to_hex()
                } else {
                    c.light.to_hex()
                }
            };
            let paper = color(theme.background);
            let css = stylesheet(
                &style.get(),
                dark,
                &paper,
                &color(theme.foreground),
                &color(theme.accent),
            );
            json!({"css": css, "paper": paper})
        })
        .prop("source", move || {
            let (epoch, page, block) = navigation.get();
            let Document::Epub(book) = source.as_ref() else {
                unreachable!()
            };
            let url = format!("{WEB_ORIGIN}{}", book.chapters[page].href);
            let fraction = if epoch == 0 { initial_fraction } else { 0. };
            json!([id, url, {
                "epoch":epoch, "block":block, "fraction":fraction,
                "previous": page > 0, "next": page + 1 < book.chapters.len()
            }])
        })
        .on_native_event(move |event: &NativeEvent| {
            let Document::Epub(book) = document.as_ref() else {
                unreachable!()
            };
            let data = &event.data;
            let (epoch, page, _) = navigation.get_untracked();
            if event.name.as_ref() == "escape" {
                if let Some(app) = reader.app.upgrade()
                    && !app.saving.get_untracked()
                {
                    app.dismiss();
                }
                return;
            }
            if event.name.as_ref() == "link" {
                if let Some((page, block)) = data.as_str().and_then(|href| book.destination(href)) {
                    reader.jump(page, block);
                }
                return;
            }
            if data["epoch"].as_u64() != Some(epoch) {
                return;
            }
            let translation = &reader.translation;
            match data["kind"].as_str() {
                Some("edge") => {
                    for (side, edge) in [("previous", previous), ("next", next)] {
                        if data["side"] == side {
                            edge.set(ui::ChapterEdge {
                                left: data["left"].as_f64().unwrap_or_default() as f32,
                                width: data["width"].as_f64().unwrap_or_default() as f32,
                                hovered: true,
                                pressed: data["pressed"] == true,
                            });
                        } else {
                            edge.update(|state| state.hovered = false);
                        }
                    }
                }
                Some("turn") => {
                    let Some(app) = reader.app.upgrade() else {
                        return;
                    };
                    if app.saving.get_untracked()
                        || (data["keyboard"] == true && app.panel.get_untracked().is_some())
                    {
                        return;
                    }
                    match data["side"].as_str() {
                        Some("previous") => reader.step(false),
                        Some("next") => reader.step(true),
                        _ => {}
                    }
                }
                Some("position") => {
                    translation.invalidate();
                    if let Some(block) = data["block"].as_u64().map(|b| b as usize)
                        && block < book.chapters[page].anchors.len()
                        && let Some(fraction) = data["fraction"].as_f64()
                    {
                        reader.epub_fraction.set(fraction.clamp(0., 1.) as f32);
                        reader.record_epub(book, page, block);
                    }
                }
                Some("clear") => translation.invalidate(),
                Some("selection") => {
                    let Some(text) = data["text"].as_str() else {
                        return;
                    };
                    let context = selected_word(text).and_then(|word| {
                        let before = data["before"].as_str()?;
                        let after = data["after"].as_str()?;
                        marked_sentence(
                            &format!("{before}{text}{after}"),
                            before.len() + text.find(word)?,
                            word,
                        )
                    });
                    translation.update(text.to_owned(), context);
                    if let (Some(x), Some(y)) = (data["x"].as_f64(), data["y"].as_f64()) {
                        translation.release_local(Point::new(px(x as f32), px(y as f32)));
                    }
                }
                _ => {}
            }
        });
    view()
        .relative()
        .flex_1()
        .min_h(px(0.))
        .overflow_hidden()
        .child(web)
        .child(ui::chapter_edge(previous, false))
        .child(ui::chapter_edge(next, true))
}

fn stylesheet(s: &EpubSettings, dark: bool, paper: &str, ink: &str, accent: &str) -> String {
    let mut css = format!(
        r#"
        html {{
            background-color: {paper} !important;
            color-scheme: {} !important;
            margin-inline: 0 !important;
            width: auto !important;
            max-width: none !important;
            padding-inline: max(0px, (100% - {}px) / 2) !important;
            overflow-wrap: anywhere;
            font: {}px/{} sans-serif;
        }}
        body {{ background-color: transparent !important; margin: 1em auto; padding-inline: 24px; }}
        html, body {{ color: {ink} !important; scroll-behavior: auto !important; }}
        p {{ margin-block: {}px; }}
        h1 {{ font-size: 1.4em; line-height: 1.5; margin: 0 0 0.5em; }}
        img, svg {{ max-width: 100%; }}
        a:any-link {{ color: {accent} !important; }}
        "#,
        if dark { "dark" } else { "light" },
        s.width,
        s.size,
        s.line_height,
        16. * s.paragraph_gap
    );
    if dark {
        css.push_str(&format!(r#"
            body :not(svg, svg *) {{ color: {ink} !important; background-color: transparent !important; }}
            body :is(a:any-link, a:any-link *, em, blockquote, blockquote *) {{ color: {accent} !important; }}
            blockquote {{ border-color: {accent} !important; }}
        "#));
    }
    let defaults = EpubSettings::default();
    if s.font != defaults.font {
        css.push_str(&format!(
            "body, body :not(code,pre,kbd,samp) {{font-family: {}, serif !important;}}",
            json!(s.font)
        ));
    }
    if s.size != defaults.size {
        css.push_str(&format!(
            "html, body, p {{font-size:{}px !important;}}",
            s.size
        ));
    }
    if s.line_height != defaults.line_height {
        css.push_str(&format!(
            "body, p {{line-height:{} !important;}}",
            s.line_height
        ));
    }
    if s.paragraph_gap != defaults.paragraph_gap {
        css.push_str(&format!(
            "p {{margin-block:{}px !important;}}",
            16. * s.paragraph_gap
        ));
    }
    css
}

pub(crate) fn register(components: &Components) {
    components.register(
        COMPONENT,
        Rc::new(|context| Box::new(EpubWebView::new(context))),
    );
}

#[derive(Default)]
struct Source {
    publication: Option<Arc<WebPublication>>,
    url: String,
    position: Value,
}

struct EpubWebView {
    web: WebView,
    source: Rc<RefCell<Source>>,
}

impl EpubWebView {
    fn new(context: ComponentContext) -> Self {
        let source = Rc::new(RefCell::new(Source::default()));
        // Unset Xft DPI can make WebKitGTK calculate NaN zoom on the second view.
        if let Some(settings) = gtk::Settings::default()
            && settings.gtk_xft_dpi() <= 0
        {
            settings.set_gtk_xft_dpi(96 * 1024);
        }
        let web_context = WebContext::new();
        if let Some(manager) = web_context.security_manager() {
            manager.register_uri_scheme_as_secure(WEB_SCHEME);
            manager.register_uri_scheme_as_cors_enabled(WEB_SCHEME);
        }
        web_context.register_uri_scheme(WEB_SCHEME, {
            let source = source.clone();
            move |request| {
                let resource = request
                    .uri()
                    .and_then(|url| source.borrow().publication.as_ref()?.resource(&url));
                let Some((mime, bytes)) =
                    resource.filter(|_| request.http_method().as_deref().unwrap_or("GET") == "GET")
                else {
                    request.finish_error(&mut glib::Error::new(
                        gio::IOErrorEnum::NotFound,
                        "EPUB 资源不存在",
                    ));
                    return;
                };
                let length = bytes.len() as i64;
                let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(bytes));
                request.finish(&stream, length, Some(mime));
            }
        });

        let settings = Settings::new();
        settings.set_enable_dns_prefetching(false);
        settings.set_enable_javascript_markup(false);
        settings.set_enable_back_forward_navigation_gestures(false);
        let session = NetworkSession::new_ephemeral();
        session.connect_download_started(|_, download| download.cancel());
        let web = WebView::builder()
            .web_context(&web_context)
            .network_session(&session)
            .settings(&settings)
            .default_content_security_policy(CSP)
            .build();
        let manager = web.user_content_manager().unwrap();
        manager.connect_script_message_received(Some("reader"), {
            let context = context.clone();
            move |_, value| {
                if let Some(data) = value.to_json(0).and_then(|s| serde_json::from_str(&s).ok()) {
                    context.emit("reading", data);
                }
            }
        });
        manager.register_script_message_handler("reader", Some(WORLD));
        web.connect_load_changed({
            let source = source.clone();
            move |web, event| {
                if event == LoadEvent::Finished
                    && web.uri().as_deref() == Some(&source.borrow().url)
                {
                    evaluate(
                        web,
                        &format!(
                            "({})({})",
                            include_str!("epub.js"),
                            source.borrow().position
                        ),
                    );
                }
            }
        });
        web.connect_permission_request(|_, request| {
            request.deny();
            true
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed({
            let context = context.clone();
            move |_, key, _, _| {
                if key == gtk::gdk::Key::Escape {
                    context.emit("escape", Value::Null);
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            }
        });
        web.add_controller(keys);
        web.connect_decide_policy({
            let source = source.clone();
            move |_, decision, kind| {
                if kind == PolicyDecisionType::Response
                    && decision
                        .downcast_ref::<ResponsePolicyDecision>()
                        .is_some_and(|d| d.is_mime_type_supported())
                {
                    return false;
                }
                if kind == PolicyDecisionType::NavigationAction
                    && let Some(action) = decision
                        .downcast_ref::<NavigationPolicyDecision>()
                        .and_then(|d| d.navigation_action())
                    && let Some(url) = action.request().and_then(|r| r.uri())
                    && let Some(href) = book_href(&url)
                {
                    if action.navigation_type() == NavigationType::LinkClicked {
                        context.emit("link", json!(href));
                    } else if source.borrow().url == url {
                        return false;
                    }
                }
                decision.ignore();
                true
            }
        });
        let wheel = gtk::EventControllerScroll::new(
            gtk::EventControllerScrollFlags::BOTH_AXES | gtk::EventControllerScrollFlags::KINETIC,
        );
        wheel.set_propagation_phase(gtk::PropagationPhase::Capture);
        wheel.connect_scroll(move |ctrl, dx, dy| {
            if dy == 0. || dx.abs() > dy.abs() {
                return glib::Propagation::Proceed;
            }
            let Some(web) = ctrl.widget().and_downcast::<WebView>() else {
                return glib::Propagation::Proceed;
            };
            if ctrl.unit() == gtk::gdk::ScrollUnit::Wheel {
                const WHEEL_STEP: f64 = 96.;
                evaluate(&web, &format!("window.readerWheel?.({})", dy * WHEEL_STEP));
            } else {
                let delta = dy * super::scroll::TOUCHPAD_GAIN as f64;
                evaluate(&web, &format!("window.readerTouchpad?.({delta})"));
            }
            glib::Propagation::Stop
        });
        wheel.connect_decelerate(|ctrl, vx, vy| {
            if vy.abs() <= vx.abs() || ctrl.unit() != gtk::gdk::ScrollUnit::Surface {
                return;
            }
            if let Some(web) = ctrl.widget().and_downcast::<WebView>() {
                let velocity = vy as f32 * super::scroll::TOUCHPAD_GAIN / 1000.;
                let delta = nsh_core::scroll::projected(
                    px(0.),
                    velocity,
                    nsh_core::scroll::rate(&Default::default()),
                )
                .0;
                evaluate(&web, &format!("window.readerTouchpad?.({delta}, true)"));
            }
        });
        web.add_controller(wheel);
        web.connect_map({
            let source = source.clone();
            move |web| {
                let url = source.borrow().url.clone();
                if !url.is_empty() && web.uri().as_deref() != Some(url.as_str()) {
                    web.load_uri(&url);
                }
            }
        });
        Self { web, source }
    }
}

const WORLD: &str = "reader";
fn evaluate(web: &WebView, js: &str) {
    web.evaluate_javascript(js, Some(WORLD), None, None::<&gio::Cancellable>, |res| {
        if let Err(error) = res {
            log::warn!("EPUB 阅读脚本失败：{error}");
        }
    });
}

impl NativeComponent for EpubWebView {
    fn widget(&self) -> gtk::Widget {
        self.web.clone().upcast()
    }

    fn set_prop(&mut self, name: &str, value: Option<&Value>) {
        if name == "defaults"
            && let Some(style) = value
            && let Some(css) = style["css"].as_str()
            && let Some(manager) = self.web.user_content_manager()
        {
            if let Some(color) = style["paper"]
                .as_str()
                .and_then(|s| gtk::gdk::RGBA::parse(s).ok())
            {
                self.web.set_background_color(&color);
            }
            manager.remove_all_style_sheets();
            manager.add_style_sheet(&UserStyleSheet::new(
                css,
                UserContentInjectedFrames::TopFrame,
                UserStyleLevel::User,
                &[],
                &[],
            ));
        }
        if name == "source"
            && let Some([id, url, position]) = value.and_then(Value::as_array).map(Vec::as_slice)
            && let (Some(id), Some(url)) = (id.as_u64(), url.as_str())
        {
            let publication = PUBLICATIONS.lock().unwrap().get(&id).cloned();
            *self.source.borrow_mut() = Source {
                publication,
                url: url.to_owned(),
                position: position.clone(),
            };
            if self.web.is_mapped() {
                if self.web.uri().as_deref() != Some(url) {
                    self.web.load_uri(url);
                } else if !self.web.is_loading() {
                    evaluate(&self.web, &format!("window.readerJump?.({position})"));
                }
            }
        }
    }

    fn focus(&mut self, _: nsh_platform_linux::FocusDirection) -> bool {
        self.web.grab_focus()
    }
}
