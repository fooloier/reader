use crate::{
    controls::icon,
    reading::{CoverImages, ReaderState, ReadingSession},
    shelf::ShelfTable,
};
use anyhow::Result;
use gpui_kit::{
    component::{
        tab::{Tab, TabBar},
        table::TableState,
        *,
    },
    prelude::*,
    *,
};
use reader_core::{Appearance, Book, BookId, Settings, ShelfLayout, Workspace};
use reader_runtime::{AppPaths, Library, service::Service};
use std::{collections::HashMap, path::PathBuf, time::Duration};

actions!(
    reader,
    [
        ImportFiles,
        ImportFolder,
        OpenSettings,
        CloseBook,
        Quit,
        Previous,
        Next
    ]
);

pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    crate::shelf::init(cx);
    let keys = if cfg!(target_os = "macos") {
        ["cmd-o", "cmd-shift-o", "cmd-,", "cmd-w", "cmd-q"]
    } else {
        ["ctrl-o", "ctrl-shift-o", "ctrl-,", "ctrl-w", "ctrl-q"]
    };
    cx.bind_keys([
        KeyBinding::new(keys[0], ImportFiles, Some("Reader")),
        KeyBinding::new(keys[1], ImportFolder, Some("Reader")),
        KeyBinding::new(keys[2], OpenSettings, Some("Reader")),
        KeyBinding::new(keys[3], CloseBook, Some("Reader")),
        KeyBinding::new(keys[4], Quit, Some("Reader")),
        KeyBinding::new("left", Previous, Some("Reader && !Input")),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-shift-t"
            } else {
                "ctrl-shift-t"
            },
            crate::reading::translation::TranslateSelection,
            Some("Reader"),
        ),
        KeyBinding::new("right", Next, Some("Reader && !Input")),
        KeyBinding::new("pageup", Previous, Some("Reader && !Input")),
        KeyBinding::new("pagedown", Next, Some("Reader && !Input")),
    ]);
}

pub struct Boot {
    pub books: Vec<Book>,
    pub settings: Settings,
    pub workspace: Workspace,
    pub paths: AppPaths,
    pub service: Service,
    pub diagnostics: Vec<String>,
}
impl Boot {
    pub fn load(library: Library) -> Result<Self> {
        Ok(Self {
            books: library.books()?,
            settings: library.settings()?,
            workspace: library.workspace()?,
            diagnostics: library.diagnostics(),
            paths: library.paths.clone(),
            service: Service::new(library),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shutdown {
    Running,
    Saving,
    Saved,
}

const STATUS_DURATION: Duration = Duration::from_secs(8);

struct StatusMessage {
    text: String,
    _expiry: Task<()>,
}

pub struct ReaderApp {
    pub books: Vec<Book>,
    pub settings: Settings,
    pub workspace: Workspace,
    pub sessions: HashMap<BookId, Entity<ReadingSession>>,
    status: Option<StatusMessage>,
    pub busy: bool,
    pub paths: AppPaths,
    pub service: Service,
    focus: FocusHandle,
    books_requested: u64,
    books_applied: u64,
    _focus_lost: Subscription,
    pub(crate) shelf_table: Entity<TableState<ShelfTable>>,
    pub(crate) covers: Entity<CoverImages>,
    pub(crate) settings_focus: FocusHandle,
    pub(crate) toc_focus: FocusHandle,
    pub(crate) shutdown: Shutdown,
    pub(crate) sheet_subscription: Option<Subscription>,
    pub overlay: Option<&'static str>,
}

impl ReaderApp {
    #[cfg(all(test, feature = "test-support"))]
    pub(crate) fn status_text(&self) -> &str {
        self.status
            .as_ref()
            .map_or("", |status| status.text.as_str())
    }
    pub(crate) fn show_status(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.status = None;
        let expiry = cx.background_executor().timer(STATUS_DURATION);
        self.status = Some(StatusMessage {
            text: text.into(),
            _expiry: cx.spawn(async move |this, cx| {
                expiry.await;
                let _ = this.update(cx, |this, cx| this.clear_status(cx));
            }),
        });
        cx.notify();
    }
    fn clear_status(&mut self, cx: &mut Context<Self>) {
        self.status = None;
        cx.notify();
    }
    pub(crate) fn step_reading(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shutdown != Shutdown::Running
            || window.has_active_sheet(cx)
            || window.has_active_dialog(cx)
            || window.has_focused_input(cx)
        {
            return;
        }
        if let Some(session) = self.workspace.active.and_then(|id| self.sessions.get(&id)) {
            session.update(cx, |v, cx| v.step(forward, cx));
        }
    }
    #[cfg(feature = "test-support")]
    pub fn is_ready(&self, cx: &App) -> bool {
        self.workspace
            .active
            .and_then(|id| self.sessions.get(&id))
            .is_none_or(|session| match &session.read(cx).state {
                ReaderState::Epub(_) => true,
                ReaderState::Pdf(pdf) => pdf.read(cx).is_viewport_ready(),
                _ => false,
            })
    }

    pub fn new(mut boot: Boot, window: &mut Window, cx: &mut Context<Self>) -> Self {
        if boot.settings.epub.font != ".SystemUIFont"
            && !cx
                .text_system()
                .all_font_names()
                .contains(&boot.settings.epub.font)
        {
            boot.settings.epub.font = ".SystemUIFont".into();
        }
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let focus_lost = cx.on_focus_lost(window, |this, window, cx| {
            let target = window.focus_lost_restore_target(cx).unwrap_or_else(|| {
                if this.workspace.active.is_none()
                    && this.settings.shelf == ShelfLayout::List
                    && !this.books.is_empty()
                {
                    this.shelf_table.focus_handle(cx)
                } else {
                    this.focus.clone()
                }
            });
            window.focus(&target, cx);
        });
        Theme::change(
            match boot.settings.appearance {
                Appearance::Light => ThemeMode::Light,
                Appearance::Dark => ThemeMode::Dark,
            },
            Some(window),
            cx,
        );
        let owner = cx.weak_entity();
        let shelf_table = cx.new(|cx| {
            TableState::new(
                ShelfTable::new(boot.books.clone(), owner, boot.paths.cache.clone(), window),
                window,
                cx,
            )
            .col_movable(false)
            .col_selectable(false)
            .sortable(false)
        });
        cx.set_global(crate::reading::translation::Translations(
            reader_runtime::translation::TranslationService::new(&boot.paths.cache),
        ));
        let mut this = Self {
            shelf_table,
            books: boot.books,
            settings: boot.settings,
            workspace: boot.workspace,
            sessions: HashMap::new(),
            status: None,
            busy: false,
            paths: boot.paths,
            service: boot.service,
            books_requested: 0,
            books_applied: 0,
            focus,
            _focus_lost: focus_lost,
            covers: CoverImages::new(cx),
            settings_focus: cx.focus_handle().tab_stop(true),
            toc_focus: cx.focus_handle().tab_stop(true),
            shutdown: Shutdown::Running,
            sheet_subscription: None,
            overlay: None,
        };
        if !boot.diagnostics.is_empty() {
            this.show_status(boot.diagnostics.join("；"), cx);
        }
        for id in this.workspace.tabs.clone() {
            this.create_session(id, cx);
        }
        this.activate_reading(cx);
        let owner = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let _ = owner.update(cx, |this, cx| this.begin_shutdown(window, cx));
            false
        });
        this
    }
    fn activate_reading(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = self.workspace.active.and_then(|id| self.sessions.get(&id)) {
            session.update(cx, |session, cx| session.activate(cx));
        }
    }
    fn deactivate_reading(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = self.workspace.active.and_then(|id| self.sessions.get(&id)) {
            session.update(cx, |session, cx| session.deactivate(cx));
        }
    }
    pub(crate) fn create_session(&mut self, id: BookId, cx: &mut Context<Self>) {
        if self.sessions.contains_key(&id) {
            return;
        }
        if let Some(book) = self.books.iter().find(|b| b.id == id).cloned() {
            let session = cx.new(|cx| {
                ReadingSession::new(
                    book,
                    self.paths.clone(),
                    self.settings.clone(),
                    self.service.clone(),
                    cx,
                )
            });
            self.sessions.insert(id, session);
        }
    }
    pub fn open_book(&mut self, id: BookId, window: &mut Window, cx: &mut Context<Self>) {
        if self.shutdown != Shutdown::Running || !self.books.iter().any(|book| book.id == id) {
            return;
        }
        window.focus(&self.focus, cx);
        self.create_session(id, cx);
        self.deactivate_reading(cx);
        self.workspace.open(id);
        self.activate_reading(cx);
        self.persist_workspace(cx);
        let revision = self.request_books();
        let job = self.service.submit(move |library| {
            library.record_open(id)?;
            library.books()
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(books) => this.apply_books(revision, books, cx),
                    Err(error) => this.show_status(format!("更新书架失败：{error}"), cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn retry_restored_session(&mut self, id: BookId, cx: &mut Context<Self>) {
        let Some(session) = self.sessions.get(&id) else {
            return;
        };
        let retry = match &session.read(cx).state {
            ReaderState::Failed(_) | ReaderState::Loading => true,
            ReaderState::Pdf(pdf) => {
                let pdf = pdf.read(cx);
                pdf.load_error().is_some() || (pdf.page_count() == 0 && !pdf.is_locked())
            }
            ReaderState::Epub(_) => false,
        };
        if retry {
            self.sessions.remove(&id);
            self.create_session(id, cx);
            if self.workspace.active == Some(id) {
                self.activate_reading(cx);
            }
        }
    }
    pub(crate) fn request_books(&mut self) -> u64 {
        self.books_requested += 1;
        self.books_requested
    }
    pub(crate) fn apply_books(
        &mut self,
        revision: u64,
        mut books: Vec<Book>,
        cx: &mut Context<Self>,
    ) {
        if revision > self.books_applied {
            let locations = self
                .books
                .iter()
                .map(|book| (book.id, &book.location))
                .collect::<HashMap<_, _>>();
            for book in &mut books {
                if let Some(location) = locations.get(&book.id) {
                    book.location.clone_from(location);
                }
            }
            self.books_applied = revision;
            self.books = books;
            self.sync_shelf(cx);
        }
    }
    pub fn close_book(&mut self, id: BookId, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.retire_session(id, window, cx);
        self.workspace.close(id);
        self.activate_reading(cx);
        self.persist_workspace(cx);
        cx.notify();
    }
    pub(crate) fn retire_session(
        &mut self,
        id: BookId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(session) = self.sessions.remove(&id) {
            session.update(cx, |v, cx| v.close(window, cx));
            let position = session.read(cx).position.clone();
            if let Some(book) = self.books.iter_mut().find(|book| book.id == id) {
                book.location = position.clone();
            }
            if let Some(position) = position {
                let job = self
                    .service
                    .submit(move |library| library.save_location(id, &position));
                self.report(job, cx);
            }
        }
    }
    pub(crate) fn begin_shutdown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shutdown != Shutdown::Running {
            return;
        }
        self.shutdown = Shutdown::Saving;
        window.close_dialog(cx);
        window.close_sheet(cx);
        for id in self.sessions.keys().copied().collect::<Vec<_>>() {
            self.retire_session(id, window, cx);
        }
        let positions = self
            .books
            .iter()
            .filter_map(|book| book.location.clone().map(|p| (book.id, p)))
            .collect::<Vec<_>>();
        let workspace = self.workspace.clone();
        let settings = self.settings.clone();
        let job = self.service.submit(move |library| {
            let existing = library.books()?;
            for (id, position) in positions {
                if existing.iter().any(|b| b.id == id) {
                    library.save_location(id, &position)?;
                }
            }
            library.save_settings(&settings)?;
            library.save_workspace(&workspace)
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        this.shutdown = Shutdown::Saved;
                        cx.quit();
                    }
                    Err(error) => {
                        this.shutdown = Shutdown::Running;
                        this.show_status(
                            format!("退出保存失败：{error}。请检查数据目录后重试退出。"),
                            cx,
                        );
                        for id in this.workspace.tabs.clone() {
                            this.create_session(id, cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn persist_workspace(&mut self, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        let job = self
            .service
            .submit(move |library| library.save_workspace(&workspace));
        self.report(job, cx);
    }
    pub fn report(
        &mut self,
        job: impl Future<Output = Result<()>> + 'static,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            if let Err(e) = job.await {
                let _ = this.update(cx, |this, cx| {
                    this.show_status(format!("操作失败：{e}"), cx);
                });
            }
        })
        .detach();
    }
    pub fn update_settings(
        &mut self,
        settings: Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings = settings;
        Theme::change(
            match self.settings.appearance {
                Appearance::Light => ThemeMode::Light,
                Appearance::Dark => ThemeMode::Dark,
            },
            Some(window),
            cx,
        );
        for session in self.sessions.values() {
            session.update(cx, |v, cx| v.configure(&self.settings, cx));
        }
        let settings = self.settings.clone();
        let job = self
            .service
            .submit(move |library| library.save_settings(&settings));
        self.report(job, cx);
        cx.notify();
    }
    pub(crate) fn choose_import(&mut self, folder: bool, cx: &mut Context<Self>) {
        if self.busy || self.shutdown != Shutdown::Running {
            return;
        }
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: true,
            prompt: Some(
                if folder {
                    "导入文件夹"
                } else {
                    "导入 PDF 或 EPUB"
                }
                .into(),
            ),
        });
        cx.spawn(async move |this, cx| match prompt.await {
            Ok(Ok(Some(paths))) => {
                let _ = this.update(cx, |this, cx| this.import(paths, cx));
            }
            Ok(Ok(None)) => {}
            error => {
                let _ = this.update(cx, |this, cx| {
                    this.show_status(format!("无法打开文件选择器：{error:?}"), cx);
                });
            }
        })
        .detach();
    }
    pub fn import(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if self.busy || self.shutdown != Shutdown::Running {
            return;
        }
        self.busy = true;
        self.show_status("正在导入书籍…", cx);
        let revision = self.request_books();
        let job = self.service.submit(move |library| {
            let results = library.import(&paths);
            Ok((results, library.books()?))
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok((results, books)) => {
                        this.apply_books(revision, books, cx);
                        let imported = results.iter().filter(|r| r.status == "imported").count();
                        let mut restored = 0;
                        for id in results.iter().filter(|r| r.status == "restored").filter_map(|r| r.id) {
                            restored += 1;
                            this.retry_restored_session(id, cx);
                        }
                        let recovery = if restored > 0 {
                            format!("，已恢复 {restored} 本")
                        } else {
                            String::new()
                        };
                        let duplicates = results.iter().filter(|r| r.status == "duplicate").count();
                        let skipped = results.iter().filter(|r| r.status == "skipped").count();
                        let failures = results
                            .iter()
                            .filter(|r| r.status == "failed")
                            .filter_map(|r| {
                                r.error
                                    .as_ref()
                                    .map(|e| format!("{}：{e}", r.path.display()))
                            })
                            .collect::<Vec<_>>();
                        this.show_status(format!(
                            "已导入 {imported} 本{recovery}，跳过 {duplicates} 本重复书籍及 {skipped} 项非书籍或嵌套链接，失败 {} 项。{}",
                            failures.len(),
                            failures.join("；")
                        ), cx);
                    }
                    Err(e) => this.show_status(format!("导入失败：{e}"), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
impl Render for ReaderApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.shutdown != Shutdown::Running {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(cx.theme().background)
                .text_color(cx.theme().foreground)
                .child("正在保存阅读位置和设置，请稍候…")
                .into_any_element();
        }
        let selected = self
            .workspace
            .active
            .and_then(|id| self.workspace.tabs.iter().position(|b| *b == id))
            .map(|i| i + 1)
            .unwrap_or(0);
        let mut tabs = vec![Tab::new().label("书架").aria_label("书架")];
        for id in &self.workspace.tabs {
            if let Some(book) = self.books.iter().find(|b| b.id == *id) {
                let id = *id;
                tabs.push(
                    Tab::new().label(book.display_title.clone()).suffix(
                        icon(
                            SharedString::from(format!("close-{}", id.0)),
                            IconName::Close,
                            format!("关闭《{}》", book.display_title),
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_book(id, window, cx);
                            },
                        )),
                    ),
                );
            }
        }
        let content =
            if let Some(session) = self.workspace.active.and_then(|id| self.sessions.get(&id)) {
                session.clone().into_any_element()
            } else {
                self.shelf(window, cx).into_any_element()
            };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .track_focus(&self.focus)
            .key_context("Reader")
            .on_action(cx.listener(|this, _: &ImportFiles, _, cx| this.choose_import(false, cx)))
            .on_action(cx.listener(|this, _: &ImportFolder, _, cx| this.choose_import(true, cx)))
            .on_action(
                cx.listener(|this, _: &OpenSettings, window, cx| this.settings_sheet(window, cx)),
            )
            .on_action(cx.listener(|this, _: &CloseBook, window, cx| {
                if let Some(id) = this.workspace.active {
                    this.close_book(id, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Quit, window, cx| this.begin_shutdown(window, cx)))
            .on_action(
                cx.listener(|this, _: &Previous, window, cx| this.step_reading(false, window, cx)),
            )
            .on_action(cx.listener(
                |this, _: &crate::reading::translation::TranslateSelection, _, cx| {
                    if let Some(session) =
                        this.workspace.active.and_then(|id| this.sessions.get(&id))
                    {
                        session
                            .read(cx)
                            .translation
                            .clone()
                            .update(cx, |overlay, cx| overlay.begin(cx));
                    }
                },
            ))
            .on_action(
                cx.listener(|this, _: &Next, window, cx| this.step_reading(true, window, cx)),
            )
            .child(
                TabBar::new("book-tabs")
                    .selected_index(selected)
                    .children(tabs)
                    .on_click(cx.listener(|this, index, window, cx| {
                        window.focus(&this.focus, cx);
                        this.deactivate_reading(cx);
                        this.workspace.active = if *index == 0 {
                            None
                        } else {
                            this.workspace.tabs.get(index - 1).copied()
                        };
                        this.activate_reading(cx);
                        this.persist_workspace(cx);
                        cx.notify();
                    })),
            )
            .child(self.toolbar(cx))
            .child(div().flex_1().min_h_0().child(content))
            .when_some(self.status.as_ref(), |view, status| {
                view.child(
                    h_flex()
                        .flex_shrink_0()
                        .px_4()
                        .py_2()
                        .gap_2()
                        .child(crate::controls::observed(
                            div()
                                .id("app-status")
                                .role(Role::Status)
                                .aria_label(status.text.clone())
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .max_h_24()
                                .overflow_hidden()
                                .child(status.text.clone()),
                        ))
                        .child(
                            icon("dismiss-status", IconName::Close, "关闭状态消息")
                                .on_click(cx.listener(|this, _, _, cx| this.clear_status(cx))),
                        ),
                )
            })
            .into_any_element()
    }
}
