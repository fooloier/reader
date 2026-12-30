use crate::{
    reading::{Document, Reading},
    settings, shelf,
    ui::{self, Glyph},
};
use anyhow::Result;
use ely_nsh_base::{
    IconGlyph, Size as ElySize, SpinnerVariant, StatusBarVariant,
    tokens::{color, space, stroke},
};
use nsh_core::{
    element::{desktop, pick_paths, set_color_scheme, set_tokens},
    file_dialog::{FileFilter, OpenDialog},
    prelude::*,
};
use reader_core::{Appearance, Book, BookId, Format, Location, Settings, Workspace};
use reader_runtime::{
    AppPaths, Library, library::ImportOutcome, service::Service, translation::TranslationService,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::Duration,
};

#[derive(PartialEq)]
pub(crate) struct Catalog {
    pub ordered: Vec<Book>,
    index: HashMap<BookId, usize>,
}

impl Catalog {
    fn new(ordered: Vec<Book>) -> Rc<Self> {
        let index = ordered.iter().enumerate().map(|(i, b)| (b.id, i)).collect();
        Rc::new(Self { ordered, index })
    }

    fn book(&self, id: BookId) -> Option<&Book> {
        self.index.get(&id).map(|&i| &self.ordered[i])
    }
}

/// Reader 的桌面根组件，挂载时打开本地书库并恢复工作区。
pub struct ReaderApp;

impl Component for ReaderApp {
    type Props = ();
    type Event = NoEvent;
    fn view(_: (), _: Scope<NoEvent>) -> impl IntoElement {
        if nsh_base::theme().color("tab-strip").is_none() {
            set_tokens(crate::reader_tokens());
        }
        let mut attributes = nsh_core::desktop::WindowAttributes::default();
        attributes.close_on_press = Some(false);
        attributes.min_size = Some(Some(Size::new(px(680.), px(480.))));
        let ready = computed(|| nsh_base::theme().color("tab-strip").is_some());
        desktop::window()
            .id("reader")
            .title("Reader 阅读器")
            .default_size(Size::new(px(1100.), px(800.)))
            .attributes(attributes)
            .content(move || {
                when(ready, || match State::load() {
                    Ok(app) => content(app).into_element(),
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

enum BookChange {
    Opened,
    Imported(Vec<ImportOutcome>),
    Renamed,
    Deleted(BookId),
}

pub(crate) struct State {
    pub(crate) books: Signal<Rc<Catalog>>,
    pub(crate) settings: Signal<Settings>,
    workspace: Signal<Workspace>,
    active: Memo<Option<BookId>>,
    pub(crate) panel: Signal<Option<Panel>>,
    status: Signal<Option<ui::Notice>>,
    pub(crate) busy: Signal<bool>,
    pub(crate) saving: Signal<bool>,
    pub(crate) paths: AppPaths,
    pub(crate) translations: TranslationService,
    pub(crate) reading: Signal<Option<Rc<Reading>>>,
    pub(crate) widths: [Signal<f32>; 4],
    documents: RefCell<HashMap<BookId, Document>>,
    locations: RefCell<HashMap<BookId, Location>>,
    service: Service,
    owner: Owner,
    position_writes: RefCell<HashMap<BookId, nsh_core::element::Spawned<()>>>,
    dismiss_notice: Cell<Option<Spawned<()>>>,
    books_requested: Cell<u64>,
    books_applied: Cell<u64>,
}

impl State {
    fn load() -> Result<Rc<Self>> {
        let paths = AppPaths::native()?;
        let (library, books, settings, workspace) = Library::load(paths.clone())?;
        let diagnostics = library.diagnostics();
        let workspace = signal(workspace);
        let app = Rc::new(Self {
            books: signal(Catalog::new(books)),
            settings: signal(settings),
            workspace,
            active: computed(move || workspace.with(|ws| ws.active)),
            panel: signal(None),
            status: signal(None),
            busy: signal(false),
            saving: signal(false),
            reading: signal(None),
            widths: [96., 340., 240., 120.].map(signal),
            documents: RefCell::new(HashMap::new()),
            locations: RefCell::new(HashMap::new()),
            translations: translations(&paths),
            paths,
            service: Service::new(library),
            owner: Owner::current(),
            position_writes: RefCell::new(HashMap::new()),
            dismiss_notice: Cell::new(None),
            books_requested: Cell::new(0),
            books_applied: Cell::new(0),
        });
        let settings = app.settings;
        effect(move || {
            set_color_scheme(match settings.with(|s| s.appearance) {
                Appearance::Light => nsh_core::platform::Appearance::Light,
                Appearance::Dark => nsh_core::platform::Appearance::Dark,
            });
        });
        if !diagnostics.is_empty() {
            app.warn(diagnostics.join("；"));
        }
        Ok(app)
    }

    fn warn(&self, message: String) {
        self.notify(message, true);
    }

    fn notify(&self, message: String, warning: bool) {
        self.status.set(Some(ui::Notice {
            message: message.into(),
            warning,
        }));
        let status = self.status;
        let timeout = set_timeout(Duration::from_secs(8), move || status.set(None));
        if let Some(previous) = self.dismiss_notice.replace(Some(timeout)) {
            previous.cancel();
        }
    }

    pub(crate) fn book(&self, id: BookId) -> Option<Book> {
        self.books.with_untracked(|books| books.book(id).cloned())
    }

    fn has_book(&self, id: BookId) -> bool {
        self.books
            .with_untracked(|books| books.index.contains_key(&id))
    }

    fn with_reader(&self, f: impl FnOnce(&Reading)) {
        if self.panel.get_untracked().is_none()
            && let Some(reader) = self.reading.get_untracked()
        {
            f(&reader);
        }
    }

    pub(crate) fn dismiss(&self) {
        if self.panel.get_untracked().is_some() {
            self.panel.set(None);
        } else if let Some(reader) = self.reading.get_untracked() {
            reader.translation.dismiss();
        }
    }

    pub(crate) fn location(&self, book: &Book) -> Option<Location> {
        self.locations
            .borrow()
            .get(&book.id)
            .cloned()
            .or_else(|| book.location.clone())
    }

    pub(crate) fn record(self: &Rc<Self>, id: BookId, location: Location) {
        if self.saving.get_untracked() || !self.has_book(id) {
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

    fn save(self: &Rc<Self>, change: impl FnOnce(&mut Library) -> Result<()> + Send + 'static) {
        let job = self.service.submit(change);
        let app = self.clone();
        spawn(async move {
            if let Err(error) = job.await {
                app.warn(format!("操作失败：{error}"));
            }
        });
    }

    fn edit_tabs(self: &Rc<Self>, change: impl FnOnce(&mut Workspace)) {
        self.panel.set(None);
        self.workspace.update(change);
        let workspace = self.workspace.get_untracked();
        self.save(move |lib| lib.save_workspace(&workspace));
    }

    fn change_books<F>(
        self: &Rc<Self>,
        action: &'static str,
        change: F,
    ) -> impl Future<Output = ()> + use<F>
    where
        F: FnOnce(&mut Library) -> Result<BookChange> + Send + 'static,
    {
        let revision = self.books_requested.get() + 1;
        self.books_requested.set(revision);
        let job = self
            .service
            .submit(move |lib| Ok((change(lib)?, lib.books()?)));
        let app = self.clone();
        async move {
            let (change, books) = match job.await {
                Ok(value) => value,
                Err(error) => return app.warn(format!("{action}失败：{error}")),
            };
            if let BookChange::Deleted(id) = change {
                app.locations.borrow_mut().remove(&id);
                app.close(id);
            }
            if revision > app.books_applied.get() {
                app.books_applied.set(revision);
                app.books.set(Catalog::new(books));
            }
            match change {
                BookChange::Imported(outcomes) => app.imported(outcomes),
                BookChange::Renamed => app.panel.set(None),
                _ => {}
            }
        }
    }

    pub(crate) fn open(self: &Rc<Self>, id: BookId) {
        if self.saving.get_untracked() || !self.has_book(id) {
            return;
        }
        self.edit_tabs(|ws| ws.open(id));
        spawn(self.change_books("更新书架", move |lib| {
            lib.record_open(id)?;
            Ok(BookChange::Opened)
        }));
    }

    fn close(self: &Rc<Self>, id: BookId) {
        self.edit_tabs(|ws| ws.close(id));
        self.documents.borrow_mut().remove(&id);
        if let Some(task) = self.position_writes.borrow_mut().remove(&id) {
            task.cancel();
        }
        if let Some(location) = self.locations.borrow().get(&id).cloned() {
            self.save(move |lib| lib.save_location(id, &location));
        }
    }

    pub(crate) fn configure(self: &Rc<Self>, change: impl FnOnce(&mut Settings)) {
        self.settings.update(change);
        let settings = self.settings.get_untracked();
        self.save(move |lib| lib.save_settings(&settings));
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
                    app.notify("正在导入书籍…".into(), false);
                    app.change_books("导入", move |lib| {
                        Ok(BookChange::Imported(lib.import(&paths)))
                    })
                    .await
                }
                Ok(_) => {}
                Err(error) => app.warn(format!("无法打开文件选择器：{error:?}")),
            }
            app.busy.set(false);
        });
    }

    fn imported(self: &Rc<Self>, outcomes: Vec<ImportOutcome>) {
        let mut counts = HashMap::new();
        let mut failures = Vec::new();
        for outcome in &outcomes {
            *counts.entry(outcome.status.as_str()).or_insert(0usize) += 1;
            if let Some(error) = &outcome.error {
                failures.push(format!("{}：{error}", outcome.path.display()));
            }
            if outcome.status == "restored"
                && let Some(id) = outcome.id
            {
                self.documents.borrow_mut().remove(&id);
                if self.active.get_untracked() == Some(id) {
                    reload(self.clone(), Some(id));
                }
            }
        }
        let count = |status: &str| counts.get(status).copied().unwrap_or_default();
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
        self.notify(summary, failed > 0);
    }

    pub(crate) fn rename(self: &Rc<Self>, id: BookId, title: String) {
        spawn(self.change_books("重命名", move |lib| {
            lib.rename(id, &title)?;
            Ok(BookChange::Renamed)
        }));
    }

    pub(crate) fn delete(self: &Rc<Self>, id: BookId) {
        spawn(self.change_books("删除", move |lib| {
            lib.delete(id)?;
            Ok(BookChange::Deleted(id))
        }));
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
        self.panel
            .update(|open| *open = (open.as_ref() != Some(&panel)).then_some(panel));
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
    let job = blocking(move || Document::open(format, &path));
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
    let handle = stored(app.clone());
    let active = app.active;
    effect(move || reload(handle.get(), active.get()));
    desktop::set_quit_mode(nsh_core::desktop::QuitMode::Explicit);
    desktop::on_quit_request(move || handle.get().quit());
    desktop::current_window().on_close_press(move |_| handle.get().quit());
    shortcuts(app.clone());

    let workspace = app.workspace;
    let books = app.books;
    let tabs = computed(move || {
        let books = books.get();
        workspace.with(|ws| {
            ws.tabs
                .iter()
                .filter_map(|id| {
                    let book = books.book(*id)?;
                    Some((*id, book.display_title.clone()))
                })
                .collect::<Vec<_>>()
        })
    });
    let panel = app.panel;
    let reading = app.reading;
    let status = app.status;
    let saving = app.saving;
    let home = move || active.get().is_none();
    let tab_strip = nsh_base::tabs()
        .orientation(Some(nsh_core::geometry::Axis::Horizontal))
        .flex_row()
        .items_center()
        .h_full()
        .gap(space::S1)
        .px(space::S2)
        .test_id("book-tabs")
        .child(
            ui::tab_group(home).child(ui::tab_button("shelf-tab", "书架", home, move || {
                handle.get().edit_tabs(|ws| ws.active = None)
            })),
        )
        .child(dynamic(move || {
            tabs.get()
                .into_iter()
                .map(|(id, title)| {
                    let selected = move || active.get() == Some(id);
                    let close = format!("关闭《{title}》");
                    let tab =
                        ui::tab_button(&format!("tab-{}", id.0), title, selected, move || {
                            handle.get().edit_tabs(|ws| ws.active = Some(id))
                        });
                    let button = ui::tab_close_button(
                        &format!("close-{}", id.0),
                        close,
                        selected,
                        move || handle.get().close(id),
                    );
                    ui::tab_group(selected)
                        .child(tab.pr(space::S1))
                        .child(button)
                })
                .collect::<Vec<_>>()
        }));
    let header = ui::row()
        .flex_shrink_0()
        .h(px(42.))
        .bg(ui::tab_strip)
        .child(ui::brand_mark().ml(space::S3).mr(space::S2))
        .child(ui::toolbar_divider())
        .child(scroll().horizontal().flex_1().h_full().child(tab_strip));
    let body = ui::fill()
        .z_index(-1)
        .flex_row()
        .child(dynamic(move || match panel.get() {
            Some(Panel::Contents) => reading.get().map(|r| r.contents(panel).into_element()),
            _ => None,
        }))
        .child(view().flex_1().min_w(px(0.)).child(dynamic(move || {
            match active.get() {
                None => shelf::content(handle.get()).into_element(),
                Some(_) => match reading.get() {
                    Some(reader) => reader.view().into_element(),
                    None => ui::centered()
                        .gap(space::S3)
                        .child(spinner("正在打开书籍"))
                        .child(ui::mono_muted("正在打开书籍…"))
                        .into_element(),
                },
            }
        })))
        .child(dynamic(move || match panel.get()? {
            Panel::Settings => active
                .get()
                .map(|_| settings::reading_panel(handle.get()).into_element()),
            Panel::Rename(id) => {
                shelf::rename_dialog(handle.get(), id).map(IntoElement::into_element)
            }
            Panel::Delete(id) => {
                shelf::delete_dialog(handle.get(), id).map(IntoElement::into_element)
            }
            Panel::Contents => None,
        }));
    view()
        .flex_1()
        .min_w(px(680.))
        .min_h(px(480.))
        .bg(color::background)
        .child(header)
        .child(toolbar(app.clone()))
        .child(body)
        .child(when(
            move || status.with(Option::is_some),
            move || ui::notice(status),
        ))
        .child(status_bar(app))
        .child(when(saving, || {
            view()
                .absolute()
                .inset_0()
                .items_center()
                .justify_center()
                .gap(space::S4)
                .bg(color::background)
                .child(spinner("正在保存"))
                .child(ui::title_text("正在保存阅读位置和设置，请稍候…"))
        }))
}

fn spinner(label: &'static str) -> impl IntoElement {
    ely_nsh_base::spinner()
        .label(label)
        .variant(SpinnerVariant::Blocks)
        .size(ElySize::Large)
}

fn shortcuts(app: Rc<State>) {
    let bind = |keys: &[&str], action: fn(&Rc<State>)| {
        for &key in keys {
            let app = app.clone();
            on_key(key, move |_| {
                if !app.saving.get_untracked() {
                    action(&app);
                }
            });
        }
    };
    bind(&["ctrl+o"], |app| app.choose_import(false));
    bind(&["ctrl+shift+o"], |app| app.choose_import(true));
    bind(&["ctrl+,"], |app| app.toggle_panel(Panel::Settings));
    bind(&["escape"], |app| app.dismiss());
    bind(&["ctrl+w"], |app| {
        if app.panel.get_untracked().is_none()
            && let Some(id) = app.active.get_untracked()
        {
            app.close(id);
        }
    });
    bind(&["left", "pageup"], |app| {
        app.with_reader(|r| r.step(false))
    });
    bind(&["right", "pagedown"], |app| {
        app.with_reader(|r| r.step(true))
    });
    bind(&["ctrl+shift+t"], |app| {
        app.with_reader(|r| r.translation.translate())
    });
    bind(&["ctrl+c"], |app| {
        app.with_reader(|r| r.translation.copy_source())
    });
}

fn toolbar(app: Rc<State>) -> impl IntoElement {
    let active = app.active;
    let busy = app.busy;
    let panel = app.panel;
    let preferences = app.settings;
    let reading = app.reading;
    let app = stored(app);
    let imports = [
        ("import-files", "导入文件…", IconGlyph::File, false),
        ("import-folder", "导入文件夹…", IconGlyph::Folder, true),
    ];
    let theme = ui::toggle_button(
        "theme",
        move || match preferences.with(|s| s.appearance) {
            Appearance::Light => ("切换到深色模式", Glyph::MOON),
            Appearance::Dark => ("切换到浅色模式", Glyph::SUN),
        },
        move || settings::toggle_theme(&app.get()),
    );
    let settings = ui::tool_button("settings", "设置…", IconGlyph::Settings, move || {
        app.get().toggle_panel(Panel::Settings)
    })
    .selected(move || panel.get() == Some(Panel::Settings));
    ui::toolbar_strip()
        .child(
            ui::leading_group().children(imports.map(|(id, label, icon, folder)| {
                ui::tool_button(id, label, icon, move || app.get().choose_import(folder))
                    .disabled(busy)
            })),
        )
        .child(ui::toolbar_divider())
        .child(dynamic(move || match active.get() {
            None => shelf::layout_button(app.get()).into_element(),
            Some(_) => ui::toolbar_group()
                .child(
                    ui::tool_button("toc", "书签", Glyph::SIDEBAR, move || {
                        app.get().toggle_panel(Panel::Contents)
                    })
                    .selected(move || panel.get() == Some(Panel::Contents)),
                )
                .child(dynamic(move || {
                    reading.get().map(|r| r.toolbar().into_element())
                }))
                .into_element(),
        }))
        .child(view().flex_1())
        .child(ui::toolbar_divider())
        .child(ui::toolbar_group().child(theme).child(settings))
}

fn status_bar(app: Rc<State>) -> impl IntoElement {
    let active = app.active;
    let books = app.books;
    let settings = app.settings;
    let busy = app.busy;
    let reading = app.reading;
    let format = move |id| books.with(|list| list.book(id).map(|book| book.format));
    ely_nsh_base::status_bar()
        .label("状态栏")
        .variant(StatusBarVariant::Bar)
        .border_t(stroke::HAIRLINE)
        .border_color(ui::hairline)
        .message(move || {
            if busy.get() {
                return SharedString::from("正在导入书籍…");
            }
            match active.get() {
                None => SharedString::default(),
                Some(id) => books
                    .with(|list| {
                        list.book(id)
                            .map(|book| SharedString::from(book.display_title.clone()))
                    })
                    .unwrap_or_else(|| SharedString::from("阅读中")),
            }
        })
        .items(move || match active.get() {
            None => vec!["藏书".into(), "视图".into()],
            Some(id) => {
                let metric = if format(id) == Some(Format::Pdf) {
                    "缩放"
                } else {
                    "字号"
                };
                vec!["格式".into(), "进度".into(), metric.into()]
            }
        })
        .values(move || match active.get() {
            None => {
                let count = books.with(|books| books.ordered.len());
                let layout = match settings.with(|s| s.shelf) {
                    reader_core::ShelfLayout::Cards => SharedString::from("卡片"),
                    reader_core::ShelfLayout::List => SharedString::from("列表"),
                };
                vec![SharedString::from(format!("{count} 本")), layout]
            }
            Some(id) => {
                let format = format(id);
                let label = format.map_or_else(|| "--".into(), |f| f.extension().to_uppercase());
                let Some(reader) = reading.get() else {
                    return vec![label.into(), "--".into(), "--".into()];
                };
                let metric = match format {
                    Some(Format::Pdf) => format!("{}%", ui::zoom_percent(reader.zoom.get())),
                    Some(Format::Epub) => format!("{:.0}pt", reader.epub_style.with(|s| s.size)),
                    None => "--".into(),
                };
                vec![label.into(), reader.progress_text(), metric.into()]
            }
        })
        .on_select(move |index: &u32| match (active.get_untracked(), *index) {
            (None, 1) => shelf::toggle_layout(&app),
            (Some(_), 1) => app.toggle_panel(Panel::Contents),
            (Some(_), 2) => app.toggle_panel(Panel::Settings),
            _ => {}
        })
}
