use crate::{AppPaths, formats};
use anyhow::{Context, Result, bail, ensure};
use reader_core::{Book, BookId, Format, Location, Settings, Workspace};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, Serialize)]
pub struct ImportOutcome {
    pub path: PathBuf,
    pub status: String,
    pub id: Option<BookId>,
    pub error: Option<String>,
}

impl ImportOutcome {
    fn failure(path: PathBuf, status: &str, error: impl ToString) -> Self {
        Self {
            path,
            status: status.into(),
            id: None,
            error: Some(error.to_string()),
        }
    }
}

pub struct Library {
    pub paths: AppPaths,
    db: Connection,
    _lock: File,
    diagnostics: std::cell::RefCell<Vec<String>>,
}

impl Library {
    pub fn open(paths: AppPaths) -> Result<Self> {
        Ok(Self::load(paths)?.0)
    }
    pub fn load(paths: AppPaths) -> Result<(Self, Vec<Book>, Settings, Workspace)> {
        paths.create()?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(paths.data.join("library.lock"))?;
        lock.try_lock()
            .context("书库正在被另一个 Reader 进程使用")?;
        let mut db = Connection::open(paths.data.join("library.sqlite3"))?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;
            CREATE TABLE IF NOT EXISTS books(id INTEGER PRIMARY KEY AUTOINCREMENT, digest TEXT UNIQUE NOT NULL, format TEXT NOT NULL, metadata TEXT NOT NULL, title TEXT NOT NULL, filename TEXT NOT NULL UNIQUE, cover TEXT, location TEXT);")?;
        if db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 0 {
            let migration = db.transaction()?;
            migration.execute_batch(
                "ALTER TABLE books ADD COLUMN recency INTEGER NOT NULL DEFAULT 0;
                UPDATE books SET recency=id;
                CREATE INDEX books_recency ON books(recency DESC, id DESC);
                PRAGMA user_version=1;",
            )?;
            migration.commit()?;
        }
        let mut library = Self {
            paths,
            db,
            _lock: lock,
            diagnostics: Default::default(),
        };
        let books = library.recover()?;
        let settings = library.settings()?;
        let workspace = library.workspace()?;
        Ok((library, books, settings, workspace))
    }
    pub fn diagnostics(&self) -> Vec<String> {
        self.diagnostics.borrow().clone()
    }
    pub fn books(&self) -> Result<Vec<Book>> {
        let mut query = self.db.prepare("SELECT id,digest,format,metadata,title,filename,cover,location FROM books ORDER BY recency DESC, id DESC")?;
        query.query_and_then([], decode_book)?.collect()
    }
    pub fn book(&self, id: BookId) -> Result<Book> {
        let mut query = self.db.prepare_cached(
            "SELECT id,digest,format,metadata,title,filename,cover,location FROM books WHERE id=?1",
        )?;
        let mut rows = query.query([id.0])?;
        decode_book(rows.next()?.context("书籍已被删除")?)
    }
    pub fn path(&self, book: &Book) -> PathBuf {
        self.paths.books().join(&book.filename)
    }
    pub fn import(&mut self, roots: &[PathBuf]) -> Vec<ImportOutcome> {
        let mut files = Vec::new();
        let mut results = Vec::new();
        for root in roots {
            collect_files(root, 0, &mut 0, &mut files, &mut results);
        }
        files.sort();
        files.dedup();
        results.extend(files.into_iter().map(|path| match self.import_file(&path) {
            Ok((id, status)) => ImportOutcome {
                path,
                id: Some(id),
                status: status.into(),
                error: None,
            },
            Err(e) => ImportOutcome::failure(path, "failed", e),
        }));
        results
    }
    fn import_file(&mut self, source: &Path) -> Result<(BookId, &'static str)> {
        let format = file_format(source).context("仅支持 PDF 和 EPUB")?;
        let mut input = File::open(source)?;
        ensure!(
            input.metadata()?.len() <= 512 * 1024 * 1024,
            "文件超过 512 MiB 导入上限"
        );
        let staging = self.paths.data.join("staging/import.tmp");
        let mut output = File::create(&staging)?;
        let mut hash = Sha256::new();
        let mut buffer = [0u8; 65536];
        loop {
            let count = input.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            hash.update(&buffer[..count]);
            output.write_all(&buffer[..count])?;
        }
        output.sync_all()?;
        drop(output);
        let digest = format!("{:x}", hash.finalize());
        if let Some((id, filename)) = self
            .db
            .query_row(
                "SELECT id,filename FROM books WHERE digest=?1",
                [&digest],
                |row| Ok((BookId(row.get(0)?), row.get::<_, String>(1)?)),
            )
            .optional()?
        {
            let target = self.paths.books().join(filename);
            match fs::symlink_metadata(&target) {
                Ok(metadata) => {
                    ensure!(
                        metadata.is_file(),
                        "托管路径不是普通文件：{}",
                        target.display()
                    );
                    fs::remove_file(&staging)?;
                    return Ok((id, "duplicate"));
                }
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    fs::rename(&staging, &target)?;
                    sync_directory(&self.paths.books())?;
                    return Ok((id, "restored"));
                }
                Err(error) => return Err(error.into()),
            }
        }
        let fallback = source.file_stem().unwrap_or_default().to_string_lossy();
        let (metadata, cover) = formats::inspect_book(&staging, format, &fallback, true)?;
        let filename = managed_name(&digest, &metadata.title, format);
        let target = self.paths.books().join(&filename);
        fs::rename(&staging, &target)?;
        sync_directory(&self.paths.books())?;
        let cover_name = if let Some(bytes) = cover {
            let name = format!("{digest}.png");
            atomic_write(&self.paths.cache.join(&name), &bytes)?;
            Some(name)
        } else {
            None
        };
        let inserted = self.db.execute("INSERT INTO books(digest,format,metadata,title,filename,cover,recency) SELECT ?1,?2,?3,?4,?5,?6,COALESCE(MAX(recency),0)+1 FROM books", params![digest, format.extension(), serde_json::to_string(&metadata)?, metadata.title, filename, cover_name]);
        if let Err(e) = inserted {
            let _ = fs::remove_file(target);
            return Err(e.into());
        }
        Ok((BookId(self.db.last_insert_rowid()), "imported"))
    }
    pub fn record_open(&mut self, id: BookId) -> Result<()> {
        let updated = self.db.execute(
            "UPDATE books SET recency=(SELECT COALESCE(MAX(recency),0)+1 FROM books) WHERE id=?1",
            [id.0],
        )?;
        ensure!(updated == 1, "书籍已被删除");
        Ok(())
    }
    pub fn rename(&mut self, id: BookId, title: &str) -> Result<Book> {
        let title = title.trim();
        ensure!(
            !title.is_empty() && title.chars().count() <= 200,
            "书名须为 1 到 200 个字符"
        );
        let book = self.book(id)?;
        let filename = managed_name(&book.digest, title, book.format);
        let old = self.path(&book);
        let new = self.paths.books().join(&filename);
        if old != new {
            fs::copy(&old, &new)?;
            File::open(&new)?.sync_all()?;
            sync_directory(&self.paths.books())?;
        }
        self.db.execute(
            "UPDATE books SET title=?1,filename=?2 WHERE id=?3",
            params![title, filename, id.0],
        )?;
        if old != new {
            fs::remove_file(old)?;
        }
        self.book(id)
    }
    pub fn delete(&mut self, id: BookId) -> Result<()> {
        let book = self.book(id)?;
        self.db.execute("DELETE FROM books WHERE id=?1", [id.0])?;
        self.write_workspace(&self.workspace()?)?;
        remove_if_exists(&self.path(&book))?;
        if let Some(cover) = book.cover {
            remove_if_exists(&self.paths.cache.join(cover))?;
        }
        Ok(())
    }
    pub fn save_location(&mut self, id: BookId, location: &Location) -> Result<()> {
        let book = self.book(id)?;
        ensure!(location.matches(book.format), "阅读位置与格式不匹配");
        self.db.execute(
            "UPDATE books SET location=?1 WHERE id=?2",
            params![serde_json::to_string(location)?, id.0],
        )?;
        Ok(())
    }
    pub fn settings(&self) -> Result<Settings> {
        self.read_json(&self.paths.config.join("settings.json"), Settings::is_valid)
    }
    pub fn save_settings(&mut self, value: &Settings) -> Result<()> {
        ensure!(value.is_valid(), "阅读设置超出范围");
        atomic_write(
            &self.paths.config.join("settings.json"),
            &serde_json::to_vec_pretty(value)?,
        )
    }
    pub fn workspace(&self) -> Result<Workspace> {
        let value = self.read_json(&self.paths.state.join("workspace.json"), |_| true)?;
        self.valid_workspace(value)
    }
    fn valid_workspace(&self, mut value: Workspace) -> Result<Workspace> {
        let mut query = self.db.prepare_cached("SELECT 1 FROM books WHERE id=?1")?;
        let mut valid = std::collections::HashSet::new();
        for &id in &value.tabs {
            if query.exists([id.0])? {
                valid.insert(id);
            }
        }
        value.retain(|id| valid.contains(&id));
        Ok(value)
    }
    pub fn save_workspace(&mut self, value: &Workspace) -> Result<()> {
        self.write_workspace(&self.valid_workspace(value.clone())?)
    }
    fn write_workspace(&self, value: &Workspace) -> Result<()> {
        atomic_write(
            &self.paths.state.join("workspace.json"),
            &serde_json::to_vec_pretty(value)?,
        )
    }
    fn recover(&mut self) -> Result<Vec<Book>> {
        for entry in fs::read_dir(self.paths.data.join("staging"))? {
            let path = entry?.path();
            if path.is_file() {
                fs::remove_file(path)?;
            }
        }
        let books = self.books()?;
        for book in &books {
            let path = self.path(book);
            if !path.is_file() {
                self.diagnostics.borrow_mut().push(format!(
                    "《{}》的托管文件缺失，请重新导入原书或恢复 {}",
                    book.display_title,
                    path.display()
                ));
            } else if let Some(name) = &book.cover
                && !self.paths.cache.join(name).is_file()
                && let Ok((_, Some(bytes))) =
                    formats::inspect(&path, book.format, &book.metadata.title)
            {
                atomic_write(&self.paths.cache.join(name), &bytes)?;
            }
        }
        Ok(books)
    }
    fn read_json<T: DeserializeOwned + Default>(
        &self,
        path: &Path,
        valid: impl Fn(&T) -> bool,
    ) -> Result<T> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(T::default()),
            Err(e) => return Err(e.into()),
        };
        if let Ok(value) = serde_json::from_slice::<T>(&bytes)
            && valid(&value)
        {
            return Ok(value);
        }
        let name = path.file_name().context("没有文件名")?.to_string_lossy();
        let mut sequence = 0;
        let backup = loop {
            let backup = path.with_file_name(format!("{name}.corrupt-{sequence}"));
            match File::create_new(&backup) {
                Ok(mut file) => {
                    file.write_all(&bytes)?;
                    file.sync_all()?;
                    break backup;
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                    if fs::read(&backup)? == bytes {
                        break backup;
                    }
                    sequence += 1;
                }
                Err(e) => return Err(e.into()),
            }
        };
        sync_directory(path.parent().context("没有父目录")?)?;
        let message = format!(
            "{} 已损坏，使用默认值。原文件保存在 {}",
            path.display(),
            backup.display()
        );
        let mut diagnostics = self.diagnostics.borrow_mut();
        if !diagnostics.contains(&message) {
            diagnostics.push(message);
        }
        Ok(T::default())
    }
}

fn decode_book(row: &Row<'_>) -> Result<Book> {
    Ok(Book {
        id: BookId(row.get(0)?),
        digest: row.get(1)?,
        format: Format::from_extension(&row.get::<_, String>(2)?).context("书库格式无效")?,
        metadata: serde_json::from_str(&row.get::<_, String>(3)?)?,
        display_title: row.get(4)?,
        filename: row.get(5)?,
        cover: row.get(6)?,
        location: row
            .get::<_, Option<String>>(7)?
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?,
    })
}

fn file_format(path: &Path) -> Option<Format> {
    Format::from_extension(path.extension()?.to_str()?)
}

fn collect_files(
    path: &Path,
    depth: usize,
    visited: &mut usize,
    files: &mut Vec<PathBuf>,
    results: &mut Vec<ImportOutcome>,
) {
    let result = (|| -> Result<Option<&str>> {
        *visited += 1;
        let meta = fs::symlink_metadata(path)?;
        if depth == 0 && meta.is_symlink() {
            let target = fs::canonicalize(path)?;
            collect_files(&target, depth, visited, files, results);
            return Ok(None);
        }
        ensure!(*visited <= 100_000 && depth <= 64, "文件夹遍历超过安全上限");
        if meta.is_symlink() {
            return Ok(Some("跳过嵌套符号链接，避免循环或越界"));
        } else if meta.is_file() {
            if depth != 0 && file_format(path).is_none() {
                return Ok(Some("非 PDF/EPUB 文件"));
            }
            files.push(path.into());
        } else if meta.is_dir() {
            for entry in fs::read_dir(path)? {
                if *visited >= 100_000 {
                    bail!("文件夹遍历超过 100000 项上限");
                }
                collect_files(&entry?.path(), depth + 1, visited, files, results);
            }
        } else {
            return Ok(Some("非常规文件"));
        }
        Ok(None)
    })();
    match result {
        Err(e) => results.push(ImportOutcome::failure(path.into(), "failed", e)),
        Ok(Some(reason)) => results.push(ImportOutcome::failure(path.into(), "skipped", reason)),
        Ok(None) => {}
    }
}

fn managed_name(digest: &str, title: &str, format: Format) -> String {
    let mut clean = String::new();
    for c in title
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' '))
    {
        if clean.len() + c.len_utf8() > 160 {
            break;
        }
        clean.push(c);
    }
    format!(
        "{digest}-{}.{}",
        if clean.is_empty() { "book" } else { &clean },
        format.extension()
    )
}
fn remove_if_exists(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}
fn sync_directory(path: &Path) -> Result<()> {
    File::open(path)?.sync_all()?;
    Ok(())
}
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let temporary = path.with_extension("tmp");
    let mut file = File::create(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temporary, path)?;
    sync_directory(path.parent().context("没有父目录")?)
}
