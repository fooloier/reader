pub(super) mod word;

use crate::ui;
use ely_nsh_base::{
    CalloutVariant, IconGlyph, Size as ElySize, SpinnerVariant,
    tokens::{color, size, space, stroke},
};
use nsh_core::prelude::*;
use reader_runtime::translation::{Query, TOTAL_TIMEOUT, TranslationResult, TranslationService};
use std::{cell::Cell, rc::Rc};
use word::selected_word;

#[derive(Clone, PartialEq)]
struct Snapshot {
    text: String,
    body: Option<String>,
    context: Option<String>,
    release: Option<Point<Points>>,
}

#[derive(Clone, PartialEq)]
enum ResultState {
    Closed,
    NoBody,
    Loading(Option<String>),
    Ready(TranslationResult),
    Failed(String),
}

struct Pending {
    request: Spawned<()>,
    timeout: Spawned<()>,
}

#[derive(Clone)]
pub struct Translation {
    service: TranslationService,
    owner: Owner,
    selection: Signal<(String, Option<String>)>,
    snapshot: Signal<Option<Snapshot>>,
    main: Part,
    context: Part,
    size: Signal<Size<Points>>,
    origin: Rc<Cell<Point<Points>>>,
    overlay: Rc<Cell<Option<Bounds<Points>>>>,
}

#[derive(Clone)]
struct Part {
    state: Signal<ResultState>,
    pending: Rc<Cell<Option<Pending>>>,
}

impl Translation {
    pub fn new(service: TranslationService) -> Self {
        Self {
            service,
            owner: Owner::current(),
            selection: signal((String::new(), None)),
            snapshot: signal(None),
            main: Part::new(),
            context: Part::new(),
            size: signal(Size::default()),
            origin: Rc::new(Cell::new(Point::default())),
            overlay: Rc::new(Cell::new(None)),
        }
    }

    pub fn resize(&self, area: ElementRef, size: Size<Points>) {
        let origin = self.origin.clone();
        let measure = area.measure();
        spawn(async move {
            if let Some(layout) = measure.await {
                origin.set(layout.page);
            }
        });
        if self.size.get_untracked() != size {
            self.invalidate();
            self.size.set(size);
        }
    }

    pub fn invalidate(&self) {
        self.selection.set((String::new(), None));
        self.snapshot.set(None);
        self.dismiss();
    }

    pub fn update(&self, text: String, context: Option<String>) {
        self.selection.set((text, context));
    }

    pub fn release(&self, point: Point<Points>) {
        let (text, context) = self.selection.get_untracked();
        self.release_selection(point, text, None, context);
    }

    pub(super) fn relative(&self, point: Point<Points>) -> Point<Points> {
        let origin = self.origin.get();
        Point::new(point.x - origin.x, point.y - origin.y)
    }

    pub fn release_selection(
        &self,
        point: Point<Points>,
        text: String,
        body: Option<String>,
        context: Option<String>,
    ) {
        if !text.trim().is_empty() {
            let release = Some(self.relative(point));
            self.snapshot.set(Some(Snapshot {
                text,
                body,
                context,
                release,
            }));
        }
    }

    pub fn covers(&self, point: Point<Points>) -> bool {
        let point = self.relative(point);
        self.overlay.get().is_some_and(|bounds| {
            let x = point.x - bounds.origin.x;
            let y = point.y - bounds.origin.y;
            (0. ..=bounds.size.width.0).contains(&x.0)
                && (0. ..=bounds.size.height.0).contains(&y.0)
        })
    }

    pub fn copy_source(&self) {
        let text = self
            .snapshot
            .get_untracked()
            .map_or_else(|| self.selection.get_untracked().0, |s| s.text);
        if !text.is_empty() {
            let _answer = set_clipboard_text(text);
        }
    }

    pub fn dismiss(&self) {
        self.main.close();
        self.context.close();
    }

    pub fn translate(&self) {
        if self.main.loading() || self.context.loading() {
            return;
        }
        let snapshot = if let Some(snapshot) = self.snapshot.get_untracked() {
            snapshot
        } else {
            let (text, context) = self.selection.get_untracked();
            if text.trim().is_empty() {
                return;
            }
            let snapshot = Snapshot {
                text,
                context,
                body: None,
                release: None,
            };
            self.snapshot.set(Some(snapshot.clone()));
            snapshot
        };
        let text = snapshot.body.as_deref().unwrap_or(&snapshot.text);
        if text.trim().is_empty() {
            self.main.state.set(ResultState::NoBody);
            return;
        }
        self.owner.run(|| {
            if let Some(word) = selected_word(&snapshot.text) {
                if !self.main.ready() {
                    self.main.start(&self.service, Query::Definitions, word);
                }
                if let Some(context) = &snapshot.context
                    && !self.context.ready()
                {
                    self.context.start(&self.service, Query::Context, context);
                }
            } else {
                self.main.start(&self.service, Query::Text, text);
            }
        });
    }

    pub fn view(&self) -> impl IntoElement + use<> {
        let snapshot = self.snapshot;
        let size_sig = self.size;
        let result = self.main.state;
        let translator = self.clone();
        dynamic(move || {
            translator.overlay.set(None);
            let snapshot = snapshot.get()?;
            let area_size = size_sig.get();
            let point = snapshot.release;
            let position = |width: f32, height: f32| {
                let x = point.map_or(area_size.width.0 - width - 12., |p| p.x.0 + 8.);
                let y = point.map_or(12., |p| p.y.0 + 8.);
                (
                    x.clamp(0., (area_size.width.0 - width).max(0.)),
                    y.clamp(0., (area_size.height.0 - height).max(0.)),
                )
            };
            let state = result.get();
            if state == ResultState::Closed {
                let width = 64.;
                let height = 32.;
                let (x, y) = position(width, height);
                translator.overlay.set(Some(Bounds::new(
                    Point::new(px(x), px(y)),
                    Size::new(px(width), px(height)),
                )));
                let translator = translator.clone();
                return Some(
                    view()
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(width))
                        .h(px(height))
                        .child(ui::translate_button(move || translator.translate()))
                        .into_element(),
                );
            }
            let width = 396_f32.min(area_size.width.0);
            let height = 248_f32.min(area_size.height.0);
            let (x, y) = position(width, height);
            translator.overlay.set(Some(Bounds::new(
                Point::new(px(x), px(y)),
                Size::new(px(width), px(height)),
            )));
            let close = translator.clone();
            let word = selected_word(&snapshot.text);
            let (status, body) = if word.is_some() {
                let context = translator.context.state.get();
                let status = [&state, &context]
                    .iter()
                    .any(|part| matches!(part, ResultState::Ready(reply) if reply.fallback))
                    .then(|| ui::muted_text("备用模型 9B"));
                (status, translator.dictionary(state, context))
            } else {
                let status = match &state {
                    ResultState::NoBody => Some(ui::muted_text("待选择")),
                    ResultState::Loading(None) => Some(ui::muted_text("35B 翻译中")),
                    ResultState::Loading(Some(_)) => Some(ui::muted_text("正在重试")),
                    ResultState::Ready(reply) if reply.fallback => {
                        Some(ui::muted_text("备用模型 9B"))
                    }
                    ResultState::Ready(_) => None,
                    ResultState::Failed(_) => {
                        Some(ui::muted_text("错误").text_color(color::destructive))
                    }
                    ResultState::Closed => unreachable!(),
                };
                let body = translator.ordinary(state);
                (status, body)
            };
            Some(
                view()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(width))
                    .h(px(height))
                    .rounded(|| nsh_base::theme().radius)
                    .border(stroke::BORDER)
                    .border_color(color::border)
                    .bg(color::popover)
                    .overflow_hidden()
                    .test_id("translation-panel")
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(space::S2)
                            .h(size::PANEL_HEADER)
                            .pl(space::S3)
                            .pr(space::S2)
                            .border_b(stroke::HAIRLINE)
                            .border_color(color::border)
                            .child(
                                ui::title_text(word.unwrap_or("译文").to_owned())
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .flex_1(),
                            )
                            .children(status)
                            .child(ui::tool_button(
                                "close-translation",
                                "关闭",
                                || ui::Glyph::Ely(IconGlyph::Close),
                                move || close.dismiss(),
                            )),
                    )
                    .child(view().flex_1().min_h(px(0.)).p(space::S3).child(body))
                    .into_element(),
            )
        })
    }

    fn ordinary(&self, state: ResultState) -> AnyElement {
        match state {
            ResultState::NoBody => view()
                .flex_1()
                .items_center()
                .justify_center()
                .child(ui::body_text("未检测到正文，请重新选择"))
                .into_element(),
            ResultState::Loading(reason) => view()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(space::S3)
                .child(
                    ely_nsh_base::spinner()
                        .label("正在翻译")
                        .variant(SpinnerVariant::Bars)
                        .size(ElySize::Default),
                )
                .child(ui::muted_text(match reason {
                    Some(reason) => format!("35B {reason}，已切换至 9B"),
                    None => format!(
                        "若 {} 秒内未响应，将自动切换至 9B",
                        self.service.primary_timeout().as_secs()
                    ),
                }))
                .into_element(),
            ResultState::Failed(error) => {
                let translator = self.clone();
                view()
                    .flex_1()
                    .gap(space::S3)
                    .child(
                        ely_nsh_base::callout()
                            .variant(CalloutVariant::Warning)
                            .title("翻译失败")
                            .body(error),
                    )
                    .child(view().flex_row().justify_end().child(ui::accent_button(
                        "retry-translation",
                        "重试",
                        move || translator.translate(),
                    )))
                    .into_element()
            }
            ResultState::Ready(reply) => {
                let text = reply.text.to_string();
                view()
                    .flex_1()
                    .min_h(px(0.))
                    .gap(space::S3)
                    .child(
                        scroll()
                            .flex_1()
                            .child(ui::body_text(text.clone()).select_text()),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_end()
                            .pt(space::S2)
                            .border_t(stroke::HAIRLINE)
                            .border_color(ui::hairline)
                            .child(copy_button(text)),
                    )
                    .into_element()
            }
            ResultState::Closed => unreachable!(),
        }
    }

    fn dictionary(&self, main: ResultState, context: ResultState) -> AnyElement {
        let mut lines = Vec::new();
        let mut copy = Vec::new();
        let mut failed = false;
        for (contextual, part) in [(false, main), (true, context)] {
            let label = if contextual {
                "此处译为"
            } else {
                "常用释义"
            };
            let content = match part {
                ResultState::Closed | ResultState::NoBody => continue,
                ResultState::Loading(reason) => view()
                    .flex_row()
                    .items_center()
                    .gap(space::S2)
                    .child(
                        ely_nsh_base::spinner()
                            .label("正在翻译")
                            .variant(SpinnerVariant::Bars)
                            .size(ElySize::Small),
                    )
                    .child(ui::muted_text(reason.map_or_else(
                        || "翻译中".to_owned(),
                        |why| format!("35B {why}，已切换至 9B"),
                    )))
                    .into_element(),
                ResultState::Ready(reply) => {
                    let text = reply.text.to_string();
                    if contextual {
                        copy.push(format!("{label}：{text}"));
                        ui::heading_text(text)
                            .text_color(color::accent)
                            .select_text()
                            .into_element()
                    } else {
                        copy.push(text.clone());
                        ui::body_text(text).select_text().into_element()
                    }
                }
                ResultState::Failed(error) => {
                    failed = true;
                    ui::muted_text(error)
                        .text_color(color::destructive)
                        .into_element()
                }
            };
            lines.push(
                view()
                    .gap(space::S1)
                    .child(ui::muted_text(label))
                    .child(content),
            );
        }
        let retry = self.clone();
        view()
            .flex_1()
            .min_h(px(0.))
            .gap(space::S3)
            .child(
                scroll()
                    .flex_1()
                    .child(view().gap(space::S3).children(lines)),
            )
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap(space::S2)
                    .pt(space::S2)
                    .border_t(stroke::HAIRLINE)
                    .border_color(ui::hairline)
                    .when(
                        failed && !self.main.loading() && !self.context.loading(),
                        |bar| {
                            bar.child(ui::accent_button(
                                "retry-translation",
                                "重试",
                                move || retry.translate(),
                            ))
                        },
                    )
                    .when(!copy.is_empty(), |bar| {
                        bar.child(copy_button(copy.join("\n")))
                    }),
            )
            .into_element()
    }
}

impl Part {
    fn new() -> Self {
        Self {
            state: signal(ResultState::Closed),
            pending: Rc::new(Cell::new(None)),
        }
    }

    fn loading(&self) -> bool {
        matches!(self.state.get_untracked(), ResultState::Loading(_))
    }

    fn ready(&self) -> bool {
        matches!(self.state.get_untracked(), ResultState::Ready(_))
    }

    fn close(&self) {
        if let Some(pending) = self.pending.take() {
            pending.request.cancel();
            pending.timeout.cancel();
        }
        self.state.set(ResultState::Closed);
    }

    fn start(&self, service: &TranslationService, query: Query, text: &str) {
        self.state.set(ResultState::Loading(None));
        let result = self.state;
        let reply = service.translate(query, text, move |reason| {
            result.set(ResultState::Loading(Some(reason)))
        });
        let pending = self.pending.clone();
        let timeout = set_timeout(TOTAL_TIMEOUT, move || {
            if let Some(active) = pending.take() {
                active.request.cancel();
                result.set(ResultState::Failed("翻译超时，请稍后重试。".into()));
            }
        });
        let pending = self.pending.clone();
        let request = spawn(async move {
            let reply = reply.await;
            if let Some(active) = pending.take() {
                active.timeout.cancel();
                result.set(match reply {
                    Ok(translation) => ResultState::Ready(translation),
                    Err(error) => ResultState::Failed(error),
                });
            }
        });
        self.pending.set(Some(Pending { request, timeout }));
    }
}

fn copy_button(text: String) -> impl IntoElement {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum CopyState {
        Idle,
        Copied,
        Failed,
    }
    let copied = signal(CopyState::Idle);
    ely_nsh_base::button()
        .test_id("copy-translation")
        .label(move || match copied.get() {
            CopyState::Idle => SharedString::from("复制译文"),
            CopyState::Copied => SharedString::from("已复制"),
            CopyState::Failed => SharedString::from("复制失败，重试"),
        })
        .variant(ely_nsh_base::ButtonVariant::Outline)
        .size(ElySize::Small)
        .on_press(move || {
            let answer = set_clipboard_text(text.clone());
            spawn(async move {
                let next = match answer.await {
                    nsh_core::element::ClipboardWrite::Failed => CopyState::Failed,
                    _ => CopyState::Copied,
                };
                copied.set(next);
            });
        })
}
