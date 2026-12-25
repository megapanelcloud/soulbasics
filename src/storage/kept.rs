//! Values that a change replaced and that not everybody may read, such as a balance or the place
//! of a home. The server log is open to agents with few rights, so they go into a file of their
//! own.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use super::replace;

pub const FILE: &str = "changes.log";
/// A file this large becomes `changes.old.log`, which replaces the one before.
const LIMIT: u64 = 1 << 20;

pub struct Kept {
    path: PathBuf,
    /// One writer at a time.
    one: Mutex<()>,
}

impl Kept {
    pub fn new(dir: &Path) -> Kept {
        Kept {
            path: dir.join(FILE),
            one: Mutex::new(()),
        }
    }

    fn older(&self) -> PathBuf {
        self.path.with_extension("old.log")
    }

    /// Adds one line.
    pub fn add(&self, line: &str) -> io::Result<()> {
        let _one = self.one.lock().unwrap_or_else(PoisonError::into_inner);
        if fs::metadata(&self.path).is_ok_and(|file| file.len() >= LIMIT) {
            fs::rename(&self.path, self.older())?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        file.write_all(format!("{line}\n").as_bytes())
    }

    /// Takes every line that holds `mark` out of both files.
    pub fn forget(&self, mark: &str) -> io::Result<()> {
        let _one = self.one.lock().unwrap_or_else(PoisonError::into_inner);
        for path in [&self.path, &self.older()] {
            let bytes = match fs::read(path) {
                Ok(bytes) => bytes,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            let text = String::from_utf8_lossy(&bytes);
            if !text.contains(mark) {
                continue;
            }
            let left: String = text
                .split_inclusive('\n')
                .filter(|line| !line.contains(mark))
                .collect();
            replace(path, &left)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("soulbasics-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_full_file_makes_way_and_only_one_older_stays() {
        let dir = folder("kept-full");
        let kept = Kept::new(&dir);
        let long = "x".repeat(usize::try_from(LIMIT).unwrap());
        for line in [&long, "second", &long, "fourth"] {
            kept.add(line).unwrap();
        }
        let now = fs::read_to_string(dir.join(FILE)).unwrap();
        assert_eq!(now, "fourth\n");
        let older = fs::read_to_string(dir.join("changes.old.log")).unwrap();
        assert!(older.starts_with("second\n"));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_forgotten_player_is_gone_from_both_files() {
        let dir = folder("kept-forget");
        fs::write(dir.join("changes.old.log"), "a ann 1\nb bob 2\n").unwrap();
        let kept = Kept::new(&dir);
        kept.add("c ann 3").unwrap();
        kept.add("d bob 4").unwrap();
        kept.forget("ann").unwrap();
        let older = fs::read_to_string(dir.join("changes.old.log")).unwrap();
        assert_eq!(older, "b bob 2\n");
        assert_eq!(fs::read_to_string(dir.join(FILE)).unwrap(), "d bob 4\n");
        kept.add("e ann 5").unwrap();
        assert!(
            fs::read_to_string(dir.join(FILE))
                .unwrap()
                .ends_with("e ann 5\n")
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
