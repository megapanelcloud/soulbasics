//! The only module that loads and saves. One append-only file holds accounts, homes, warps,
//! spawn, kits and switches; [`kept`] holds what changes replaced.
//!
//! A change is written with one `write` before it counts, so a killed server process loses
//! nothing that a player was told about. `fsync`, for a crash of the whole machine, runs in
//! the background.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use soulshale_plugin::scheduler;

use crate::logic::journal::{self, Change, Table};

pub mod kept;

pub const DATA_FILE: &str = "data.log";
/// The file is rewritten while running once it has this size and `GROWTH` times what it had
/// after the last rewrite.
const REWRITE_FROM: u64 = 1 << 20;
const GROWTH: u64 = 4;

struct Inner {
    table: Table,
    file: File,
    /// The length of the file up to its last whole line.
    length: u64,
    /// A failed write may have left a part of a line behind.
    torn: bool,
    /// The length after the last rewrite.
    shortest: u64,
    /// The lines written while the file is being rewritten.
    tail: Option<String>,
    /// Nothing is written any more.
    closed: bool,
}

impl Inner {
    /// Writes one change set as one line.
    fn append(&mut self, changes: &[Change]) -> io::Result<()> {
        if self.closed {
            return Err(io::Error::other(Stopped));
        }
        let mut line = journal::encode(changes);
        if self.torn {
            line.insert(0, '\n');
        }
        if let Err(e) = self.file.write_all(line.as_bytes()) {
            // Take back what was written of the line, or at least end it before the next.
            self.torn = self.file.set_len(self.length).is_err();
            return Err(e);
        }
        self.torn = false;
        self.length += line.len() as u64;
        if let Some(tail) = &mut self.tail {
            tail.push_str(line.trim_start_matches('\n'));
        }
        Ok(())
    }
}

pub struct Store {
    inner: Mutex<Inner>,
    path: PathBuf,
    sync_pending: AtomicBool,
    /// One rewrite at a time.
    rewriting: Mutex<()>,
    rewrite_pending: AtomicBool,
    pub kept: kept::Kept,
}

/// Why a change is refused after [`Store::close`].
#[derive(Debug)]
struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the plugin has stopped")
    }
}

impl std::error::Error for Stopped {}

/// Whether a change was refused because the plugin has stopped. The caller learns that it was
/// not made, so there is nothing to report.
pub fn stopped(error: &io::Error) -> bool {
    error.get_ref().is_some_and(|inner| inner.is::<Stopped>())
}

/// A change that was not made.
#[derive(Debug)]
pub enum Failed<E> {
    /// The rules refused it.
    Refused(E),
    /// It could not be written.
    Write(io::Error),
}

/// Replaces `path` with `content` so that a crash leaves the old or the new file.
fn replace(path: &Path, content: &str) -> io::Result<()> {
    let temporary = path.with_extension("tmp");
    let mut file = File::create(&temporary)?;
    file.write_all(content.as_bytes())?;
    file.sync_all()?;
    fs::rename(&temporary, path)?;
    if let Some(dir) = path.parent() {
        sync_dir(dir);
    }
    Ok(())
}

/// Not every system syncs a folder; the rename itself is done.
fn sync_dir(dir: &Path) {
    let _ = File::open(dir).and_then(|dir| dir.sync_all());
}

pub fn read_text(path: &Path) -> io::Result<String> {
    fs::read_to_string(path)
}

/// Tells this server process from an earlier one: its id and, on Linux, when it started and
/// after which boot of the machine, as ids and start times repeat after a reboot.
pub fn process() -> String {
    let read = |path| fs::read_to_string(path).unwrap_or_default();
    let stat = read("/proc/self/stat");
    // The 22nd field; the 2nd is a name in brackets that may hold spaces.
    let started = stat
        .rsplit_once(')')
        .and_then(|(_, rest)| rest.split_whitespace().nth(19));
    let boot = read("/proc/sys/kernel/random/boot_id");
    format!(
        "{}/{}/{}",
        std::process::id(),
        started.unwrap_or_default(),
        boot.trim()
    )
}

/// Writes `content` unless the file exists.
pub fn write_default(path: &Path, content: &str) -> io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    replace(path, content)
}

fn open_append(path: &Path) -> io::Result<(File, u64)> {
    let file = OpenOptions::new().append(true).open(path)?;
    let length = file.metadata()?.len();
    Ok((file, length))
}

impl Store {
    /// Reads the file and writes it anew in its shortest form. Damaged lines are reported,
    /// and the file that held them is kept beside it. A file that cannot be read is an error:
    /// starting with empty accounts would lose everyone's money.
    pub fn open(dir: &Path) -> io::Result<(Arc<Store>, Vec<usize>)> {
        fs::create_dir_all(dir)?;
        let path = dir.join(DATA_FILE);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        // A write cut in the middle of a character damages its line only.
        let replay = journal::replay(&String::from_utf8_lossy(&bytes));
        if !replay.damaged.is_empty() {
            let time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            fs::write(dir.join(format!("data.damaged-{time}.log")), &bytes)?;
        }
        replace(&path, &journal::snapshot(&replay.table))?;
        let (file, length) = open_append(&path)?;
        let store = Store {
            inner: Mutex::new(Inner {
                table: replay.table,
                file,
                length,
                torn: false,
                shortest: length,
                tail: None,
                closed: false,
            }),
            path,
            sync_pending: AtomicBool::new(false),
            rewriting: Mutex::new(()),
            rewrite_pending: AtomicBool::new(false),
            kept: kept::Kept::new(dir),
        };
        Ok((Arc::new(store), replay.damaged))
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads the values. `f` must not call into the server.
    pub fn read<T>(&self, f: impl FnOnce(&Table) -> T) -> T {
        f(&self.lock().table)
    }

    /// Checks and changes in one step: nobody else changes anything in between. `f` must not
    /// call into the server.
    pub fn update<T, E>(
        self: &Arc<Self>,
        f: impl FnOnce(&Table) -> Result<(Vec<Change>, T), E>,
    ) -> Result<T, Failed<E>> {
        let mut inner = self.lock();
        let (changes, value) = f(&inner.table).map_err(Failed::Refused)?;
        if changes.is_empty() {
            return Ok(value);
        }
        inner.append(&changes).map_err(Failed::Write)?;
        journal::apply(&mut inner.table, &changes);
        let grown = bloated(inner.length, inner.shortest);
        drop(inner);
        self.request_sync();
        if grown {
            self.request_rewrite();
        }
        Ok(value)
    }

    fn request_rewrite(self: &Arc<Self>) {
        if self.rewrite_pending.swap(true, Ordering::SeqCst) {
            return;
        }
        let store = Arc::clone(self);
        let task = scheduler::run_async(move || {
            if let Err(e) = store.compact() {
                soulshale_plugin::error!("{} cannot be rewritten: {e}", store.path.display());
                // Not again with the next change.
                let mut inner = store.lock();
                inner.shortest = inner.length;
            }
            store.rewrite_pending.store(false, Ordering::SeqCst);
        });
        if task.is_err() {
            self.rewrite_pending.store(false, Ordering::SeqCst);
        }
    }

    /// One `fsync` in the background for all changes made until it runs.
    fn request_sync(self: &Arc<Self>) {
        if self.sync_pending.swap(true, Ordering::SeqCst) {
            return;
        }
        let store = Arc::clone(self);
        if scheduler::run_async(move || store.sync()).is_err() {
            self.sync_pending.store(false, Ordering::SeqCst);
        }
    }

    pub fn sync(&self) {
        self.sync_pending.store(false, Ordering::SeqCst);
        let file = self.lock().file.try_clone();
        if let Err(e) = file.and_then(|file| file.sync_data()) {
            soulshale_plugin::error!("{} cannot be synced to disk: {e}", self.path.display());
        }
    }

    /// Writes the file in its shortest form. Changes go on meanwhile. Nothing happens once the
    /// store is closed.
    pub fn compact(&self) -> io::Result<()> {
        self.rewrite(|| {})
    }

    /// The last rewrite, as the plugin stops. From then on nothing is written: the server does
    /// not wait for calls that still run here, and the build loaded next reads the file and
    /// puts a new one in its place. What was written to the old one would be lost.
    pub fn close(&self) -> io::Result<()> {
        let _one = self.one_rewrite();
        self.lock().closed = true;
        self.write_anew(|| {})
    }

    fn one_rewrite(&self) -> MutexGuard<'_, ()> {
        self.rewriting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// `meanwhile` runs while nothing is locked; the tests change something there.
    fn rewrite(&self, meanwhile: impl FnOnce()) -> io::Result<()> {
        let _one = self.one_rewrite();
        // A rewrite that was still waiting must not replace the next build's file.
        if self.lock().closed {
            return Ok(());
        }
        self.write_anew(meanwhile)
    }

    /// Only for who holds `rewriting`.
    fn write_anew(&self, meanwhile: impl FnOnce()) -> io::Result<()> {
        let snapshot = {
            let mut inner = self.lock();
            inner.tail = Some(String::new());
            journal::snapshot(&inner.table)
        };
        let written = self.swap(&snapshot, meanwhile);
        self.lock().tail = None;
        written?;
        if let Some(dir) = self.path.parent() {
            sync_dir(dir);
        }
        // Lines added during the rewrite came after its `fsync`, and one that was running
        // meanwhile went to the old file.
        self.sync();
        Ok(())
    }

    /// Writes the snapshot beside the file, adds what changed since, and takes its place.
    fn swap(&self, snapshot: &str, meanwhile: impl FnOnce()) -> io::Result<()> {
        let temporary = self.path.with_extension("tmp");
        let mut file = File::create(&temporary)?;
        file.write_all(snapshot.as_bytes())?;
        file.sync_all()?;
        meanwhile();
        let mut inner = self.lock();
        let tail = inner.tail.take().unwrap_or_default();
        file.write_all(tail.as_bytes())?;
        // Opened before the rename: afterwards nothing may fail.
        let (append, length) = open_append(&temporary)?;
        fs::rename(&temporary, &self.path)?;
        inner.file = append;
        inner.length = length;
        inner.shortest = length;
        inner.torn = false;
        Ok(())
    }
}

fn bloated(length: u64, shortest: u64) -> bool {
    length >= REWRITE_FROM && length >= shortest.saturating_mul(GROWTH)
}

/// The operator's own texts: every `<locale>.json` in the folder, with its locale.
pub fn read_texts(folder: &Path) -> Vec<(String, std::io::Result<String>)> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut files: Vec<_> = entries
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let json = path.extension().is_some_and(|e| e == "json");
            let locale = path.file_stem()?.to_str()?.to_ascii_lowercase();
            json.then(|| (locale, read_text(&path)))
        })
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("soulbasics-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn set(store: &Arc<Store>, key: &str, value: &str) {
        let change = (key.to_owned(), Some(value.to_owned()));
        store.update(|_| Ok::<_, ()>((vec![change], ()))).unwrap();
    }

    fn value(store: &Store, key: &str) -> Option<String> {
        store.read(|table| table.get(key).cloned())
    }

    #[test]
    fn a_change_is_in_the_file_at_once() {
        let dir = folder("append");
        let (store, damaged) = Store::open(&dir).unwrap();
        assert!(damaged.is_empty());
        set(&store, "a", "1");
        set(&store, "a", "2");
        // Nothing is closed or flushed: this is what a killed server leaves.
        let (second, _) = Store::open(&dir).unwrap();
        assert_eq!(value(&second, "a"), Some("2".to_owned()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_torn_end_is_kept_aside_and_dropped() {
        let dir = folder("torn");
        let (store, _) = Store::open(&dir).unwrap();
        set(&store, "a", "1");
        let path = dir.join(DATA_FILE);
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(b"a\t=99\t12").unwrap();
        let (second, damaged) = Store::open(&dir).unwrap();
        assert_eq!(damaged, vec![2]);
        assert_eq!(value(&second, "a"), Some("1".to_owned()));
        set(&second, "b", "2");
        let (third, damaged) = Store::open(&dir).unwrap();
        assert!(damaged.is_empty());
        assert_eq!(value(&third, "b"), Some("2".to_owned()));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_refused_change_writes_nothing() {
        let dir = folder("refused");
        let (store, _) = Store::open(&dir).unwrap();
        let result = store.update(|_| Err::<(Vec<Change>, ()), _>("no"));
        assert!(matches!(result, Err(Failed::Refused("no"))));
        store.compact().unwrap();
        assert_eq!(fs::read(dir.join(DATA_FILE)).unwrap(), b"");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn changes_during_a_rewrite_are_kept() {
        let dir = folder("rewrite");
        let (store, _) = Store::open(&dir).unwrap();
        for value in ["1", "2", "3"] {
            set(&store, "a", value);
        }
        store.rewrite(|| set(&store, "b", "4")).unwrap();
        set(&store, "c", "5");
        let text = fs::read_to_string(dir.join(DATA_FILE)).unwrap();
        assert_eq!(text.lines().count(), 3);
        let (second, damaged) = Store::open(&dir).unwrap();
        assert!(damaged.is_empty());
        for (key, is) in [("a", "3"), ("b", "4"), ("c", "5")] {
            assert_eq!(value(&second, key).as_deref(), Some(is));
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_closed_store_leaves_the_file_to_the_next_one() {
        let dir = folder("closed");
        let (old, _) = Store::open(&dir).unwrap();
        set(&old, "a", "1");
        old.close().unwrap();
        let (next, _) = Store::open(&dir).unwrap();
        // A call that still runs in the old build, and a rewrite it had asked for.
        let change = ("a".to_owned(), Some("2".to_owned()));
        let late = old.update(|_| Ok::<_, ()>((vec![change], ())));
        assert!(matches!(late, Err(Failed::Write(e)) if stopped(&e)));
        set(&next, "b", "3");
        old.compact().unwrap();
        let (third, _) = Store::open(&dir).unwrap();
        assert_eq!(value(&third, "a"), Some("1".to_owned()));
        assert_eq!(value(&third, "b"), Some("3".to_owned()));
        assert!(!stopped(&io::Error::other("full")));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_a_grown_file_is_rewritten() {
        assert!(!bloated(REWRITE_FROM - 1, 0));
        assert!(bloated(REWRITE_FROM, 0));
        assert!(!bloated(REWRITE_FROM, REWRITE_FROM / 2));
        assert!(bloated(REWRITE_FROM * GROWTH, REWRITE_FROM));
    }
}
