use crate::ui;
use ely_nsh_base::{
    CalloutVariant, IconGlyph, Size as ElySize, SpinnerVariant,
    tokens::{color, size, space, stroke},
};
use nsh_core::prelude::*;
use reader_runtime::translation::{TOTAL_TIMEOUT, TranslationResult, TranslationService};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, PartialEq)]
struct Snapshot {
    text: String,
    body: Option<String>,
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
    selection: Signal<String>,
    snapshot: Signal<Option<Snapshot>>,
    result: Signal<ResultState>,
    size: Signal<Size<Points>>,
    origin: Rc<Cell<Point<Points>>>,
    overlay: Rc<Cell<Option<Bounds<Points>>>>,
    pending: Rc<Cell<Option<Pending>>>,
}

impl Translation {
    pub fn new(service: TranslationService) -> Self {
        Self {
            service,
            owner: Owner::current(),
            selection: signal(String::new()),
            snapshot: signal(None),
            result: signal(ResultState::Closed),
            size: signal(Size::default()),
            origin: Rc::new(Cell::new(Point::default())),
            overlay: Rc::new(Cell::new(None)),
            pending: Rc::new(Cell::new(None)),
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
        self.selection.set(String::new());
        self.snapshot.set(None);
        self.dismiss();
    }

    pub fn update(&self, text: String) {
        self.selection.set(text);
    }

    pub fn release(&self, point: Point<Points>) {
        self.release_selection(point, self.selection.get_untracked(), None);
    }

    pub fn release_selection(&self, point: Point<Points>, text: String, body: Option<String>) {
        if !text.trim().is_empty() {
            let origin = self.origin.get();
            let release = Some(Point::new(point.x - origin.x, point.y - origin.y));
            self.snapshot.set(Some(Snapshot {
                text,
                body,
                release,
            }));
        }
    }

    pub fn covers(&self, point: Point<Points>) -> bool {
        let origin = self.origin.get();
        self.overlay.get().is_some_and(|bounds| {
            let x = point.x - origin.x - bounds.origin.x;
            let y = point.y - origin.y - bounds.origin.y;
            (0. ..=bounds.size.width.0).contains(&x.0)
                && (0. ..=bounds.size.height.0).contains(&y.0)
        })
    }

    pub fn copy_source(&self) {
        let text = self
            .snapshot
            .get_untracked()
            .map_or_else(|| self.selection.get_untracked(), |s| s.text);
        if !text.is_empty() {
            let _answer = set_clipboard_text(text);
        }
    }

    pub fn dismiss(&self) {
        if let Some(pending) = self.pending.take() {
            pending.request.cancel();
            pending.timeout.cancel();
        }
        self.result.set(ResultState::Closed);
    }

    pub fn translate(&self) {
        if matches!(self.result.get_untracked(), ResultState::Loading(_)) {
            return;
        }
        let text = if let Some(snapshot) = self.snapshot.get_untracked() {
            snapshot.body.unwrap_or(snapshot.text)
        } else {
            let text = self.selection.get_untracked();
            if text.trim().is_empty() {
                return;
            }
            self.snapshot.set(Some(Snapshot {
                text: text.clone(),
                body: None,
                release: None,
            }));
            text
        };
        if text.trim().is_empty() {
            self.result.set(ResultState::NoBody);
            return;
        }
        self.result.set(ResultState::Loading(None));
        let result = self.result;
        let reply = self.service.translate(&text, move |reason| {
            result.set(ResultState::Loading(Some(reason)))
        });
        self.owner.run(|| {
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
        });
    }

    pub fn view(&self) -> impl IntoElement + use<> {
        let snapshot = self.snapshot;
        let size_sig = self.size;
        let result = self.result;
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
            let status = match &state {
                ResultState::NoBody => Some(ui::muted_text("待选择")),
                ResultState::Loading(None) => Some(ui::muted_text("35B 翻译中")),
                ResultState::Loading(Some(_)) => Some(ui::muted_text("正在重试")),
                ResultState::Ready(reply) if reply.fallback => Some(ui::muted_text("备用模型 9B")),
                ResultState::Ready(_) => None,
                ResultState::Failed(_) => {
                    Some(ui::muted_text("错误").text_color(color::destructive))
                }
                ResultState::Closed => unreachable!(),
            };
            let body = match state {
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
                            translator.service.primary_timeout().as_secs()
                        ),
                    }))
                    .into_element(),
                ResultState::Failed(error) => {
                    let translator = translator.clone();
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
                    #[derive(Clone, Copy, PartialEq, Eq)]
                    enum CopyState {
                        Idle,
                        Copied,
                        Failed,
                    }
                    let copied = signal(CopyState::Idle);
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
                                .child(
                                    ely_nsh_base::button()
                                        .test_id("copy-translation")
                                        .label(move || match copied.get() {
                                            CopyState::Idle => SharedString::from("复制译文"),
                                            CopyState::Copied => SharedString::from("已复制"),
                                            CopyState::Failed => {
                                                SharedString::from("复制失败，重试")
                                            }
                                        })
                                        .variant(ely_nsh_base::ButtonVariant::Outline)
                                        .size(ElySize::Small)
                                        .on_press(move || {
                                            let answer = set_clipboard_text(text.clone());
                                            spawn(async move {
                                                let next = match answer.await {
                                                    nsh_core::element::ClipboardWrite::Failed => {
                                                        CopyState::Failed
                                                    }
                                                    _ => CopyState::Copied,
                                                };
                                                copied.set(next);
                                            });
                                        }),
                                ),
                        )
                        .into_element()
                }
                ResultState::Closed => unreachable!(),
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
                                ui::title_text("译文")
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
}
