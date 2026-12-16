use crate::{
    reading::{Document, Reading},
    settings, shelf,
    ui::{self, Glyph},
};
use anyhow::Result;
use ely_nsh_base::{
    BannerVariant, IconGlyph, Size as ElySize, SpinnerVariant, StatusBarVariant,
    tokens::{color, space, stroke},
};
use nsh_core::{
    element::{desktop, pick_paths, set_color_scheme, set_tokens},
    file_dialog::{FileFilter, OpenDialog},
    prelude::*,
};
use reader_core::{Appearance, Book, BookId, Format, Location, Settings, Workspace};
use reader_runtime::{AppPaths, Library, service::Service, translation::TranslationService};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

struct Boot {
    books: Vec<Book>,
    settings: Settings,
    workspace: Workspace,
    paths: AppPaths,
    service: Service,
    diagnostics: Vec<String>,
}
impl Boot {
    fn load() -> Result<Self> {
        let library = Library::open(AppPaths::native()?)?;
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

/// Reader 的桌面根组件，挂载时打开本地书库并恢复工作区。
pub struct ReaderApp;

impl Component for ReaderApp {
    type Props = ();
    type Event = NoEvent;
    fn view(_: (), _: Scope<NoEvent>) -> impl IntoElement {
        if nsh_base::theme().color("ely-disabled").is_none() {
            set_tokens(
                ely_nsh_base::theme::tokens("orthographic").expect("ELY Orthographic theme"),
            );
        }
        let mut attributes = nsh_core::desktop::WindowAttributes::default();
        attributes.close_on_press = Some(false);
        attributes.min_size = Some(Some(Size::new(px(680.), px(480.))));
        let ready = computed(|| nsh_base::theme().color("ely-disabled").is_some());
        desktop::window()
            .id("reader")
            .title("Reader 阅读器")
            .default_size(Size::new(px(1100.), px(800.)))
            .attributes(attributes)
            .content(move || {
                when(ready, || match Boot::load() {
                    Ok(boot) => content(State::new(boot)).into_element(),
                    Err(error) => {
                        desktop::current_window().on_close_press(|_| desktop::quit());
                        text(format!("无法打开书库：{error:#}"))
                            .p_6()
                            .into_element()
                    }
                })
            })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Panel {
    Settings,
    Contents,
    Rename(BookId),
    Delete(BookId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StatusTone {
    Info,
    Warning,
}

pub(crate) struct State {
    pub(crate) books: Signal<Vec<Book>>,
    pub(crate) settings: Signal<Settings>,
    pub(crate) workspace: Signal<Workspace>,
    pub(crate) active: Memo<Option<BookId>>,
    pub(crate) panel: Signal<Option<Panel>>,
    pub(crate) status: Signal<Option<(StatusTone, String)>>,
    pub(crate) busy: Signal<bool>,
    pub(crate) saving: Signal<bool>,
    pub(crate) paths: AppPaths,
    pub(crate) translations: TranslationService,
    pub(crate) reading: Signal<Option<Rc<Reading>>>,
    pub(crate) widths: [Signal<f32>; 4],
    documents: RefCell<HashMap<BookId, Arc<Document>>>,
    locations: RefCell<HashMap<BookId, Location>>,
    service: Service,
    owner: Owner,
    position_writes: RefCell<HashMap<BookId, nsh_core::element::Spawned<()>>>,
    status_epoch: Cell<u64>,
    books_requested: Cell<u64>,
    books_applied: Cell<u64>,
}

impl State {
    fn new(boot: Boot) -> Rc<Self> {
        let workspace = signal(boot.workspace);
        let app = Rc::new(Self {
            books: signal(boot.books),
            settings: signal(boot.settings),
            workspace,
            active: computed(move || workspace.get().active),
            panel: signal(None),
            status: signal(None),
            busy: signal(false),
            saving: signal(false),
            reading: signal(None),
            widths: [96., 340., 240., 120.].map(signal),
            documents: RefCell::new(HashMap::new()),
            locations: RefCell::new(HashMap::new()),
            translations: translations(&boot.paths),
            paths: boot.paths,
            service: boot.service,
            owner: Owner::current(),
            position_writes: RefCell::new(HashMap::new()),
            status_epoch: Cell::new(0),
            books_requested: Cell::new(0),
            books_applied: Cell::new(0),
        });
        let settings = app.settings;
        effect(move || {
            set_color_scheme(match settings.get().appearance {
                Appearance::Light => nsh_core::platform::Appearance::Light,
                Appearance::Dark => nsh_core::platform::Appearance::Dark,
            });
        });
        if !boot.diagnostics.is_empty() {
            app.warn(boot.diagnostics.join("；"));
        }
        app
    }

    pub(crate) fn message(self: &Rc<Self>, message: impl Into<String>) {
        self.notify(StatusTone::Info, message);
    }

    pub(crate) fn warn(self: &Rc<Self>, message: impl Into<String>) {
        self.notify(StatusTone::Warning, message);
    }

    fn notify(self: &Rc<Self>, tone: StatusTone, message: impl Into<String>) {
        self.status.set(Some((tone, message.into())));
        let epoch = self.status_epoch.get() + 1;
        self.status_epoch.set(epoch);
        let app = self.clone();
        set_timeout(Duration::from_secs(8), move || {
            if app.status_epoch.get() == epoch {
                app.status.set(None);
            }
        });
    }

    pub(crate) fn book(&self, id: BookId) -> Option<Book> {
        self.books
            .with_untracked(|books| books.iter().find(|book| book.id == id).cloned())
    }

    pub(crate) fn location(&self, book: &Book) -> Option<Location> {
        self.locations
            .borrow()
            .get(&book.id)
            .cloned()
            .or_else(|| book.location.clone())
    }

    pub(crate) fn record(self: &Rc<Self>, id: BookId, location: Location) {
        if self.saving.get_untracked() || self.book(id).is_none() {
            return;
        }
        if self.locations.borrow().get(&id) == Some(&location) {
            return;
        }
        self.locations.borrow_mut().insert(id, location.clone());
        let app = self.clone();
        let task = self.owner.run(|| {
            spawn(async move {
                timer(Duration::from_millis(350)).await;
                app.position_writes.borrow_mut().remove(&id);
                if !app.saving.get_untracked() {
                    let result = app
                        .service
                        .submit(move |lib| lib.save_location(id, &location))
                        .await;
                    if let Err(error) = result {
                        app.warn(format!("无法保存阅读位置：{error}"));
                    }
                }
            })
        });
        if let Some(previous) = self.position_writes.borrow_mut().insert(id, task) {
            previous.cancel();
        }
    }

    fn report(self: &Rc<Self>, job: impl Future<Output = Result<()>> + 'static) {
        let app = self.clone();
        spawn(async move {
            if let Err(error) = job.await {
                app.warn(format!("操作失败：{error}"));
            }
        });
    }

    fn persist_workspace(self: &Rc<Self>) {
        let workspace = self.workspace.get_untracked();
        self.report(
            self.service
                .submit(move |lib| lib.save_workspace(&workspace)),
        );
    }

    fn request_books(&self) -> u64 {
        let revision = self.books_requested.get() + 1;
        self.books_requested.set(revision);
        revision
    }

    fn show_books(&self, revision: u64, books: Vec<Book>) {
        if revision > self.books_applied.get() {
            self.books_applied.set(revision);
            self.books.set(books);
        }
    }

    pub(crate) fn open(self: &Rc<Self>, id: BookId) {
        if self.saving.get_untracked() || self.book(id).is_none() {
            return;
        }
        self.panel.set(None);
        self.workspace.update(|ws| ws.open(id));
        self.persist_workspace();
        let revision = self.request_books();
        let job = self.service.submit(move |lib| {
            lib.record_open(id)?;
            lib.books()
        });
        let app = self.clone();
        spawn(async move {
            match job.await {
                Ok(books) => app.show_books(revision, books),
                Err(error) => app.warn(format!("更新书架失败：{error}")),
            }
        });
    }

    pub(crate) fn activate(self: &Rc<Self>, id: Option<BookId>) {
        self.panel.set(None);
        self.workspace.update(|ws| ws.active = id);
        self.persist_workspace();
    }

    fn close(self: &Rc<Self>, id: BookId) {
        self.panel.set(None);
        self.workspace.update(|ws| ws.close(id));
        self.documents.borrow_mut().remove(&id);
        if let Some(task) = self.position_writes.borrow_mut().remove(&id) {
            task.cancel();
        }
        self.persist_workspace();
        if let Some(location) = self.locations.borrow().get(&id).cloned() {
            self.report(
                self.service
                    .submit(move |lib| lib.save_location(id, &location)),
            );
        }
    }

    pub(crate) fn configure(self: &Rc<Self>, change: impl FnOnce(&mut Settings)) {
        self.settings.update(change);
        let settings = self.settings.get_untracked();
        self.report(self.service.submit(move |lib| lib.save_settings(&settings)));
    }

    pub(crate) fn choose_import(self: &Rc<Self>, folder: bool) {
        if self.busy.get_untracked()
            || self.saving.get_untracked()
            || self.panel.get_untracked().is_some()
        {
            return;
        }
        self.busy.set(true);
        let prompt = if folder {
            OpenDialog::folders().title("导入文件夹")
        } else {
            OpenDialog::files()
                .title("导入 PDF 或 EPUB")
                .filter(FileFilter::new("PDF / EPUB", ["pdf", "epub"]))
        };
        let app = self.clone();
        spawn(async move {
            match pick_paths(prompt.multiple(true).button_label("导入")).await {
                Ok(Some(paths)) if !paths.is_empty() && !app.saving.get_untracked() => {
                    app.import(paths).await
                }
                Ok(_) => {}
                Err(error) => app.warn(format!("无法打开文件选择器：{error:?}")),
            }
            app.busy.set(false);
        });
    }

    async fn import(self: &Rc<Self>, paths: Vec<PathBuf>) {
        self.message("正在导入书籍…");
        let revision = self.request_books();
        match self
            .service
            .submit(move |lib| {
                let outcomes = lib.import(&paths);
                Ok((outcomes, lib.books()?))
            })
            .await
        {
            Ok((outcomes, books)) => {
                self.show_books(revision, books);
                let count = |status| outcomes.iter().filter(|r| r.status == status).count();
                let failures = outcomes
                    .iter()
                    .filter_map(|r| {
                        r.error
                            .as_ref()
                            .map(|e| format!("{}：{e}", r.path.display()))
                    })
                    .collect::<Vec<_>>();
                for id in outcomes
                    .iter()
                    .filter(|r| r.status == "restored")
                    .filter_map(|r| r.id)
                {
                    self.documents.borrow_mut().remove(&id);
                    if self.active.get_untracked() == Some(id) {
                        reload(self.clone(), Some(id));
                    }
                }
                let failed = count("failed");
                let summary = format!(
                    "已导入 {} 本，已恢复 {} 本，跳过 {} 本重复书籍及 {} 项非书籍或嵌套链接，失败 {} 项。{}",
                    count("imported"),
                    count("restored"),
                    count("duplicate"),
                    count("skipped"),
                    failed,
                    failures.join("；")
                );
                if failed > 0 {
                    self.warn(summary);
                } else {
                    self.message(summary);
                }
            }
            Err(error) => self.warn(format!("导入失败：{error}")),
        }
    }

    pub(crate) fn rename(self: &Rc<Self>, id: BookId, title: String) {
        let revision = self.request_books();
        let job = self.service.submit(move |lib| {
            lib.rename(id, &title)?;
            lib.books()
        });
        let app = self.clone();
        spawn(async move {
            match job.await {
                Ok(books) => {
                    app.show_books(revision, books);
                    app.panel.set(None);
                }
                Err(error) => app.warn(format!("重命名失败：{error}")),
            }
        });
    }

    pub(crate) fn delete(self: &Rc<Self>, id: BookId) {
        let revision = self.request_books();
        let job = self.service.submit(move |lib| {
            lib.delete(id)?;
            lib.books()
        });
        let app = self.clone();
        spawn(async move {
            match job.await {
                Ok(books) => {
                    app.locations.borrow_mut().remove(&id);
                    app.close(id);
                    app.show_books(revision, books);
                }
                Err(error) => app.warn(format!("删除失败：{error}")),
            }
        });
    }

    fn quit(self: &Rc<Self>) {
        if self.saving.get_untracked() {
            return;
        }
        self.saving.set(true);
        self.panel.set(None);
        let settings = self.settings.get_untracked();
        let workspace = self.workspace.get_untracked();
        let locations = self.locations.borrow().clone();
        let app = self.clone();
        let job = self.service.submit(move |lib| {
            for book in lib.books()? {
                if let Some(location) = locations.get(&book.id) {
                    lib.save_location(book.id, location)?;
                }
            }
            lib.save_settings(&settings)?;
            lib.save_workspace(&workspace)
        });
        spawn(async move {
            match job.await {
                Ok(()) => desktop::quit(),
                Err(error) => {
                    desktop::cancel_quit_request();
                    app.saving.set(false);
                    app.warn(format!("退出保存失败：{error}。请检查数据目录后重试退出。"));
                }
            }
        });
    }

    pub(crate) fn toggle_panel(&self, panel: Panel) {
        self.panel.update(|open| {
            *open = if open.as_ref() == Some(&panel) {
                None
            } else {
                Some(panel)
            }
        });
    }
}

fn translations(paths: &AppPaths) -> TranslationService {
    #[cfg(feature = "test-support")]
    if let Ok(endpoint) = std::env::var("READER_TEST_TRANSLATION_ENDPOINT") {
        return TranslationService::local(&paths.cache, endpoint);
    }
    TranslationService::new(&paths.cache)
}

fn reload(app: Rc<State>, id: Option<BookId>) {
    app.reading.set(None);
    let Some(book) = id.and_then(|id| app.book(id)) else {
        return;
    };
    if let Some(doc) = app.documents.borrow().get(&book.id).cloned() {
        app.reading.set(Some(Reading::new(&app, book, Ok(doc))));
        return;
    }
    let path = app.paths.books().join(&book.filename);
    let format = book.format;
    let job = blocking(move || Document::open(format, &path).map(Arc::new));
    spawn(async move {
        let result = job.await.map_err(anyhow::Error::from).and_then(|doc| doc);
        if app.active.get_untracked() != Some(book.id) {
            return;
        }
        if let Ok(doc) = &result {
            app.documents.borrow_mut().insert(book.id, doc.clone());
        }
        app.reading.set(Some(Reading::new(&app, book, result)));
    });
}

fn content(app: Rc<State>) -> impl IntoElement {
    let owner = app.clone();
    effect(move || reload(owner.clone(), owner.active.get()));
    desktop::set_quit_mode(nsh_core::desktop::QuitMode::Explicit);
    desktop::on_quit_request({
        let app = app.clone();
        move || app.quit()
    });
    desktop::current_window().on_close_press({
        let app = app.clone();
        move |_| app.quit()
    });
    shortcuts(app.clone());
    #[cfg(target_os = "macos")]
    macos_menu(app.clone());

    let workspace = app.workspace;
    let active = app.active;
    let books = app.books;
    let tabs = computed(move || {
        let books = books.get();
        workspace.with(|ws| {
            ws.tabs
                .iter()
                .filter_map(|id| {
                    let book = books.iter().find(|book| book.id == *id)?;
                    Some((*id, book.display_title.clone()))
                })
                .collect::<Vec<_>>()
        })
    });
    let reading = app.reading;
    let panel = app.panel;
    let status = app.status;
    let saving = app.saving;
    view()
        .flex_1()
        .min_w(px(680.))
        .min_h(px(480.))
        .bg(color::background)
        .child(
            view()
                .flex_row()
                .flex_shrink_0()
                .items_end()
                .h(px(42.))
                .bg(color::background)
                .border_b(stroke::BORDER)
                .border_color(color::foreground)
                .child(ui::brand_mark())
                .child(
                    scroll().horizontal().flex_1().h_full().child(
                        nsh_base::tabs()
                            .orientation(Some(nsh_core::geometry::Axis::Horizontal))
                            .flex_row()
                            .items_end()
                            .h_full()
                            .gap(space::S1)
                            .px(space::S2)
                            .test_id("book-tabs")
                            .child(ui::folder_tab_group(move || active.get().is_none()).child(
                                ui::folder_tab_button(
                                    "shelf-tab",
                                    "书架",
                                    move || active.get().is_none(),
                                    {
                                        let app = app.clone();
                                        move || app.activate(None)
                                    },
                                ),
                            ))
                            .child(dynamic({
                                let app = app.clone();
                                move || {
                                    tabs.get()
                                        .into_iter()
                                        .map(|(id, title)| {
                                            let close_title = format!("关闭《{title}》");
                                            let app = app.clone();
                                            let is_active = move || active.get() == Some(id);
                                            ui::folder_tab_group(is_active)
                                                .child(
                                                    ui::folder_tab_button(
                                                        &format!("tab-{}", id.0),
                                                        title,
                                                        is_active,
                                                        {
                                                            let app = app.clone();
                                                            move || app.activate(Some(id))
                                                        },
                                                    )
                                                    .pr(space::S1),
                                                )
                                                .child(ui::tab_close_button(
                                                    &format!("close-{}", id.0),
                                                    close_title,
                                                    move || app.close(id),
                                                ))
                                        })
                                        .collect::<Vec<_>>()
                                }
                            })),
                    ),
                ),
        )
        .child(toolbar(app.clone()))
        .child(
            view()
                .z_index(-1)
                .flex_row()
                .flex_1()
                .min_h(px(0.))
                .child(dynamic({
                    let app = app.clone();
                    move || match panel.get() {
                        Some(Panel::Contents) => reading
                            .get()
                            .map(|session| session.contents(app.clone()).into_element()),
                        _ => None,
                    }
                }))
                .child(view().flex_1().min_w(px(0.)).child(dynamic({
                    let app = app.clone();
                    move || match active.get() {
                        None => shelf::view(app.clone()).into_element(),
                        Some(_) => match reading.get() {
                            Some(reader) => reader.view().into_element(),
                            None => view()
                                .flex_1()
                                .items_center()
                                .justify_center()
                                .gap(space::S3)
                                .child(
                                    ely_nsh_base::spinner()
                                        .label("正在打开书籍")
                                        .variant(SpinnerVariant::Blocks)
                                        .size(ElySize::Large),
                                )
                                .child(ui::mono_muted("正在打开书籍…"))
                                .into_element(),
                        },
                    }
                })))
                .child(dynamic({
                    let app = app.clone();
                    move || match panel.get() {
                        Some(Panel::Settings) => active
                            .get()
                            .map(|_| settings::reading_panel(app.clone()).into_element()),
                        Some(Panel::Rename(id)) => {
                            shelf::rename_dialog(app.clone(), id).map(|value| value.into_element())
                        }
                        Some(Panel::Delete(id)) => {
                            shelf::delete_dialog(app.clone(), id).map(|value| value.into_element())
                        }
                        Some(Panel::Contents) | None => None,
                    }
                })),
        )
        .child(when(move || status.get().is_some(), {
            let app = app.clone();
            move || {
                view().test_id("app-status").child(
                    ely_nsh_base::banner()
                        .message(move || {
                            SharedString::from(status.get().map(|(_, msg)| msg).unwrap_or_default())
                        })
                        .dismiss("关闭")
                        .variant(move || match status.get() {
                            Some((StatusTone::Warning, _)) => BannerVariant::Warning,
                            _ => BannerVariant::Info,
                        })
                        .on_dismiss({
                            let app = app.clone();
                            move || app.status.set(None)
                        }),
                )
            }
        }))
        .child(status_bar(app.clone()))
        .child(when(saving, || {
            view()
                .absolute()
                .inset_0()
                .items_center()
                .justify_center()
                .gap(space::S4)
                .bg(color::background)
                .child(
                    ely_nsh_base::spinner()
                        .label("正在保存")
                        .variant(SpinnerVariant::Blocks)
                        .size(ElySize::Large),
                )
                .child(ui::title_text("正在保存阅读位置和设置，请稍候…"))
        }))
}

#[cfg(target_os = "macos")]
fn macos_menu(app: Rc<State>) {
    use nsh_core::{desktop::MenuRole, element::desktop::MenuItem};
    desktop::set_application_menu(vec![
        MenuItem::submenu(
            "Reader",
            [
                MenuItem::new("设置…").shortcut("mod+,").on_select({
                    let app = app.clone();
                    move || app.toggle_panel(Panel::Settings)
                }),
                MenuItem::separator(),
                MenuItem::role(MenuRole::Quit),
            ],
        ),
        MenuItem::submenu(
            "文件",
            [
                MenuItem::new("导入文件…").shortcut("mod+o").on_select({
                    let app = app.clone();
                    move || app.choose_import(false)
                }),
                MenuItem::new("导入文件夹…")
                    .shortcut("mod+shift+o")
                    .on_select({
                        let app = app.clone();
                        move || app.choose_import(true)
                    }),
                MenuItem::new("关闭当前标签").shortcut("mod+w").on_select({
                    let app = app.clone();
                    move || {
                        if let Some(id) = app.active.get_untracked() {
                            app.close(id);
                        }
                    }
                }),
            ],
        ),
        MenuItem::submenu(
            "编辑",
            [
                MenuRole::Undo,
                MenuRole::Redo,
                MenuRole::Cut,
                MenuRole::Copy,
                MenuRole::Paste,
                MenuRole::SelectAll,
            ]
            .map(MenuItem::role),
        ),
        MenuItem::submenu(
            "显示",
            [
                MenuItem::new("切换明暗主题").on_select({
                    let app = app.clone();
                    move || settings::toggle_theme(&app)
                }),
                MenuItem::role(MenuRole::ToggleFullScreen),
            ],
        ),
        MenuItem::submenu(
            "窗口",
            [
                MenuItem::role(MenuRole::Minimize),
                MenuItem::role(MenuRole::Zoom),
            ],
        ),
    ]);
}

fn shortcuts(app: Rc<State>) {
    #[derive(Clone, Copy)]
    enum Command {
        ImportFiles,
        ImportFolder,
        Settings,
        CloseTab,
        Dismiss,
        Previous,
        Next,
        Translate,
        Copy,
    }
    use Command::*;
    for (key, command) in [
        ("mod+o", ImportFiles),
        ("mod+shift+o", ImportFolder),
        ("mod+,", Settings),
        ("mod+w", CloseTab),
        ("escape", Dismiss),
        ("left", Previous),
        ("pageup", Previous),
        ("right", Next),
        ("pagedown", Next),
        ("mod+shift+t", Translate),
        ("mod+c", Copy),
    ] {
        let app = app.clone();
        on_key(key, move |_| {
            if app.saving.get_untracked() {
                return;
            }
            let reading = app.reading.get_untracked();
            let has_panel = app.panel.get_untracked().is_some();
            match command {
                ImportFiles => app.choose_import(false),
                ImportFolder => app.choose_import(true),
                Settings => app.toggle_panel(Panel::Settings),
                CloseTab if !has_panel => {
                    if let Some(id) = app.active.get_untracked() {
                        app.close(id);
                    }
                }
                Dismiss if has_panel => app.panel.set(None),
                Dismiss => {
                    if let Some(reader) = reading {
                        reader.dismiss_translation();
                    }
                }
                Previous | Next if !has_panel => {
                    if let Some(reader) = reading {
                        reader.step(matches!(command, Next));
                    }
                }
                Translate if !has_panel => {
                    if let Some(reader) = reading {
                        reader.translate();
                    }
                }
                Copy if !has_panel => {
                    if let Some(reader) = reading {
                        reader.copy();
                    }
                }
                _ => {}
            }
        });
    }
}

fn toolbar(app: Rc<State>) -> impl IntoElement {
    let active = app.active;
    let busy = app.busy;
    let panel = app.panel;
    let preferences = app.settings;
    ui::toolbar_strip()
        .child(
            ui::toolbar_group()
                .child(
                    ui::tool_button(
                        "import-files",
                        "导入文件…",
                        || Glyph::Ely(IconGlyph::File),
                        {
                            let app = app.clone();
                            move || app.choose_import(false)
                        },
                    )
                    .disabled(busy),
                )
                .child(
                    ui::tool_button(
                        "import-folder",
                        "导入文件夹…",
                        || Glyph::Ely(IconGlyph::Folder),
                        {
                            let app = app.clone();
                            move || app.choose_import(true)
                        },
                    )
                    .disabled(busy),
                ),
        )
        .child(ui::toolbar_divider())
        .child(dynamic({
            let app = app.clone();
            move || match active.get() {
                None => shelf::layout_button(app.clone()).into_element(),
                Some(_) => ui::toolbar_group()
                    .child(
                        ui::tool_button("toc", "书签", || Glyph::Sidebar, {
                            let app = app.clone();
                            move || app.toggle_panel(Panel::Contents)
                        })
                        .selected(move || panel.get() == Some(Panel::Contents)),
                    )
                    .child(dynamic({
                        let reading = app.reading;
                        move || reading.get().map(|reader| reader.toolbar().into_element())
                    }))
                    .into_element(),
            }
        }))
        .child(view().flex_1())
        .child(ui::toolbar_divider())
        .child(
            ui::toolbar_group()
                .child(ui::tool_button(
                    "theme",
                    "切换明暗主题",
                    move || {
                        if preferences.with(|s| s.appearance) == Appearance::Light {
                            Glyph::Moon
                        } else {
                            Glyph::Sun
                        }
                    },
                    {
                        let app = app.clone();
                        move || settings::toggle_theme(&app)
                    },
                ))
                .child(
                    ui::tool_button(
                        "settings",
                        "设置…",
                        || Glyph::Ely(IconGlyph::Settings),
                        move || app.toggle_panel(Panel::Settings),
                    )
                    .selected(move || panel.get() == Some(Panel::Settings)),
                ),
        )
}

fn status_bar(app: Rc<State>) -> impl IntoElement {
    let active = app.active;
    let books = app.books;
    let settings = app.settings;
    let busy = app.busy;
    let reading = app.reading;
    ely_nsh_base::status_bar()
        .label("状态栏")
        .variant(StatusBarVariant::Bar)
        .message(move || {
            if busy.get() {
                return SharedString::from("正在导入书籍…");
            }
            match active.get() {
                None => SharedString::from("书库就绪"),
                Some(id) => books
                    .with(|list| {
                        list.iter()
                            .find(|book| book.id == id)
                            .map(|book| SharedString::from(book.display_title.clone()))
                    })
                    .unwrap_or_else(|| SharedString::from("阅读中")),
            }
        })
        .items(move || match active.get() {
            None => vec!["藏书".into(), "视图".into(), "外观".into()],
            Some(id) => {
                let is_pdf = books.with(|list| {
                    list.iter()
                        .find(|book| book.id == id)
                        .is_some_and(|book| book.format == Format::Pdf)
                });
                vec![
                    "格式".into(),
                    "进度".into(),
                    if is_pdf {
                        "缩放".into()
                    } else {
                        "字号".into()
                    },
                    "外观".into(),
                ]
            }
        })
        .values(move || {
            let appearance = match settings.with(|s| s.appearance) {
                Appearance::Light => SharedString::from("浅色"),
                Appearance::Dark => SharedString::from("深色"),
            };
            match active.get() {
                None => {
                    let count = books.with(Vec::len);
                    let layout = match settings.with(|s| s.shelf) {
                        reader_core::ShelfLayout::Cards => SharedString::from("卡片"),
                        reader_core::ShelfLayout::List => SharedString::from("列表"),
                    };
                    vec![
                        SharedString::from(format!("{count} 本")),
                        layout,
                        appearance,
                    ]
                }
                Some(id) => {
                    let format = books.with(|list| {
                        list.iter()
                            .find(|book| book.id == id)
                            .map(|book| book.format)
                    });
                    let format_label = match format {
                        Some(Format::Pdf) => SharedString::from("PDF"),
                        Some(Format::Epub) => SharedString::from("EPUB"),
                        None => SharedString::from("--"),
                    };
                    let progress = reading
                        .get()
                        .map(|r| r.progress_text())
                        .unwrap_or_else(|| SharedString::from("--"));
                    let metric = match format {
                        Some(Format::Pdf) => reading
                            .get()
                            .map(|r| {
                                SharedString::from(format!("{}%", ui::zoom_percent(r.zoom.get())))
                            })
                            .unwrap_or_else(|| SharedString::from("--")),
                        _ => SharedString::from(format!("{:.0}pt", settings.with(|s| s.epub.size))),
                    };
                    vec![format_label, progress, metric, appearance]
                }
            }
        })
        .on_select(move |index: &u32| match (active.get_untracked(), *index) {
            (None, 1) => app.configure(|s| {
                s.shelf = match s.shelf {
                    reader_core::ShelfLayout::Cards => reader_core::ShelfLayout::List,
                    reader_core::ShelfLayout::List => reader_core::ShelfLayout::Cards,
                };
            }),
            (None, 2) => settings::toggle_theme(&app),
            (Some(_), 1) => app.toggle_panel(Panel::Contents),
            (Some(_), 2) => app.toggle_panel(Panel::Settings),
            (Some(_), 3) => settings::toggle_theme(&app),
            _ => {}
        })
}

pub(crate) fn format_of(app: &State) -> Option<Format> {
    app.active
        .get()
        .and_then(|id| app.book(id))
        .map(|book| book.format)
}
