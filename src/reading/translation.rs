pub(super) mod word;

use crate::ui;
use ely_nsh_base::{
    CalloutVariant, Size as ElySize, SpinnerVariant,
    tokens::{color, size, space, stroke},
};
use nsh_core::prelude::*;
use reader_runtime::translation::{Query, TOTAL_TIMEOUT, TranslationResult, TranslationService};
use std::rc::Rc;
use word::selected_word;

#[derive(PartialEq)]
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
    selection: Stored<Option<Rc<Snapshot>>>,
    snapshot: Signal<Option<Rc<Snapshot>>>,
    main: Part,
    context: Part,
    size: Signal<Size<Points>>,
    origin: Stored<Point<Points>>,
}

#[derive(Clone)]
struct Part {
    state: Signal<ResultState>,
    pending: Stored<Option<Pending>>,
}

impl Translation {
    pub fn new(service: TranslationService) -> Self {
        Self {
            service,
            owner: Owner::current(),
            selection: stored(None),
            snapshot: signal(None),
            main: Part::new(),
            context: Part::new(),
            size: signal(Size::default()),
            origin: stored(Point::default()),
        }
    }

    pub fn resize(&self, area: ElementRef, size: Size<Points>) {
        let origin = self.origin;
        let measure = area.measure();
        spawn(async move {
            if let Some(layout) = measure.await {
                origin.replace(layout.page);
            }
        });
        if self.size.get_untracked() != size {
            self.invalidate();
            self.size.set(size);
        }
    }

    pub fn invalidate(&self) {
        self.selection.replace(None);
        self.snapshot.set(None);
        self.dismiss();
    }

    pub fn release_selection(
        &self,
        point: Point<Points>,
        text: String,
        body: Option<String>,
        context: Option<String>,
    ) {
        let origin = self.origin.get();
        let release = Some(Point::new(point.x - origin.x, point.y - origin.y));
        self.select(text, body, context, release);
    }

    pub fn select(
        &self,
        text: String,
        body: Option<String>,
        context: Option<String>,
        release: Option<Point<Points>>,
    ) {
        let selection = Rc::new(Snapshot {
            text,
            body,
            context,
            release,
        });
        if release.is_some() && !selection.text.trim().is_empty() {
            self.snapshot.set(Some(selection.clone()));
        }
        self.selection.replace(Some(selection));
    }

    fn current(&self) -> Option<Rc<Snapshot>> {
        self.snapshot
            .get_untracked()
            .or_else(|| self.selection.get())
    }

    pub fn copy_source(&self) {
        if let Some(s) = self.current()
            && !s.text.is_empty()
        {
            let _answer = set_clipboard_text(s.text.clone());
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
        let Some(snapshot) = self.current().filter(|s| !s.text.trim().is_empty()) else {
            return;
        };
        self.snapshot.set(Some(snapshot.clone()));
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
        let translator = self.clone();
        dynamic(move || {
            let snapshot = translator.snapshot.get()?;
            let area = translator.size.get();
            let state = translator.main.state.get();
            let (w, h) = if state == ResultState::Closed {
                (64., 32.)
            } else {
                (396_f32.min(area.width.0), 248_f32.min(area.height.0))
            };
            let (x, y) = snapshot
                .release
                .map_or((area.width.0 - w - 12., 12.), |p| (p.x.0 + 8., p.y.0 + 8.));
            let popup = view()
                .absolute()
                .left(px(x.clamp(0., (area.width.0 - w).max(0.))))
                .top(px(y.clamp(0., (area.height.0 - h).max(0.))))
                .w(px(w))
                .h(px(h));
            let action = translator.clone();
            if state == ResultState::Closed {
                let button = ui::translate_button(move || action.translate());
                return Some(popup.child(button).into_element());
            }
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
                popup
                    .rounded(|| nsh_base::theme().radius)
                    .border(stroke::BORDER)
                    .border_color(color::border)
                    .bg(color::popover)
                    .overflow_hidden()
                    .test_id("translation-panel")
                    .child(
                        ui::row()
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
                            .child(ui::close_button("close-translation", move || {
                                action.dismiss()
                            })),
                    )
                    .child(ui::fill().p(space::S3).child(body))
                    .into_element(),
            )
        })
    }

    fn ordinary(&self, state: ResultState) -> AnyElement {
        match state {
            ResultState::NoBody => ui::centered()
                .child(ui::body_text("未检测到正文，请重新选择"))
                .into_element(),
            ResultState::Loading(reason) => {
                loading(reason, Some(self.service.primary_timeout().as_secs()))
            }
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
                result_panel(ui::body_text(text.clone()).select_text(), None, Some(text))
            }
            ResultState::Closed => unreachable!(),
        }
    }

    fn dictionary(&self, main: ResultState, context: ResultState) -> AnyElement {
        let mut lines = Vec::new();
        let mut copy = Vec::new();
        let mut failed = false;
        for (label, contextual, part) in [("常用释义", false, main), ("此处译为", true, context)]
        {
            let content = match part {
                ResultState::Closed | ResultState::NoBody => continue,
                ResultState::Loading(reason) => loading(reason, None),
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
        let can_retry = failed && !self.main.loading() && !self.context.loading();
        result_panel(
            view().gap(space::S3).children(lines),
            can_retry.then(|| self.clone()),
            (!copy.is_empty()).then(|| copy.join("\n")),
        )
    }
}

fn loading(reason: Option<String>, seconds: Option<u64>) -> AnyElement {
    let (panel, size) = match seconds {
        Some(_) => (ui::centered().gap(space::S3), ElySize::Default),
        None => (ui::row().gap(space::S2), ElySize::Small),
    };
    let label = match (reason, seconds) {
        (Some(reason), _) => format!("35B {reason}，已切换至 9B"),
        (_, Some(s)) => format!("若 {s} 秒内未响应，将自动切换至 9B"),
        _ => "翻译中".to_owned(),
    };
    let spinner = ely_nsh_base::spinner()
        .label("正在翻译")
        .variant(SpinnerVariant::Bars)
        .size(size);
    panel
        .child(spinner)
        .child(ui::muted_text(label))
        .into_element()
}

fn result_panel(
    content: impl IntoElement,
    retry: Option<Translation>,
    copy: Option<String>,
) -> AnyElement {
    ui::fill()
        .gap(space::S3)
        .child(scroll().flex_1().child(content))
        .child(
            ui::row()
                .justify_end()
                .gap(space::S2)
                .pt(space::S2)
                .border_t(stroke::HAIRLINE)
                .border_color(ui::hairline)
                .children(retry.map(|translator| {
                    ui::accent_button("retry-translation", "重试", move || {
                        translator.translate()
                    })
                }))
                .children(copy.map(copy_button)),
        )
        .into_element()
}

impl Part {
    fn new() -> Self {
        Self {
            state: signal(ResultState::Closed),
            pending: stored(None),
        }
    }

    fn loading(&self) -> bool {
        matches!(self.state.get_untracked(), ResultState::Loading(_))
    }

    fn ready(&self) -> bool {
        matches!(self.state.get_untracked(), ResultState::Ready(_))
    }

    fn close(&self) {
        if let Some(pending) = self.pending.replace(None) {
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
        let pending = self.pending;
        let timeout = set_timeout(TOTAL_TIMEOUT, move || {
            if let Some(active) = pending.replace(None) {
                active.request.cancel();
                result.set(ResultState::Failed("翻译超时，请稍后重试。".into()));
            }
        });
        let request = spawn(async move {
            let reply = reply.await;
            if let Some(active) = pending.replace(None) {
                active.timeout.cancel();
                result.set(match reply {
                    Ok(translation) => ResultState::Ready(translation),
                    Err(error) => ResultState::Failed(error),
                });
            }
        });
        self.pending.replace(Some(Pending { request, timeout }));
    }
}

fn copy_button(text: String) -> impl IntoElement {
    let label = signal(SharedString::from("复制译文"));
    ui::outline_button("copy-translation", label, move || {
        let answer = set_clipboard_text(text.clone());
        spawn(async move {
            let next = match answer.await {
                nsh_core::element::ClipboardWrite::Failed => "复制失败，重试",
                _ => "已复制",
            };
            label.set(next.into());
        });
    })
}
