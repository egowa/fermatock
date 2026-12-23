//! On the first start after the app name (`APP_ID`) changed, the data folder of the old name is copied whole and carried over
//! (docs/rename.md).
//!
//! - Nothing is written to the old folder. It is not even opened with SQLite (opening and closing merges `-wal` into the main file,
//!   which changes the original).
//! - Everything is copied into a sibling folder first, then that folder is renamed in one step. If the copy fails or the app is
//!   killed midway, the new folder never appears, so the next start begins again from scratch.
//! - If the new folder already holds a database file or any other file, nothing is done.
//!
//! Quitting the app with the old name and holding it so that it cannot start again is done first by the caller (`main.rs`).

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;
use takt_core::tr;

/// The database file name. It stays the same even when the app name changes.
pub const DB_FILE: &str = "takt.db";

/// Free space to leave even after the copy.
const SPARE: u64 = 16 << 20;

/// A file another program has open for writing (ERROR_SHARING_VIOLATION).
const SHARING_VIOLATION: i32 = 32;

/// Carrying over from the old folder failed. The old folder is untouched and the new folder was not created.
#[derive(Debug)]
pub struct Failed {
    pub from: PathBuf,
    pub why: String,
}

/// Copies if `new_dir` holds nothing yet and one of `old_dirs` (most recent name first) has a database file.
/// Returns that old folder if data was carried over. `free` is the free space on the disk holding a folder (`None` if unknown).
pub fn import(new_dir: &Path, old_dirs: &[PathBuf], free: &dyn Fn(&Path) -> Option<u64>) -> Result<Option<PathBuf>, Failed> {
    if fs::read_dir(new_dir).is_ok_and(|mut d| d.next().is_some()) {
        return Ok(None);
    }
    let Some(old) = old_dirs.iter().find(|d| d.join(DB_FILE).is_file()) else { return Ok(None) };
    let mut staging = new_dir.as_os_str().to_os_string();
    staging.push(".importing");
    let staging = PathBuf::from(staging);
    let done = discard(&staging).and_then(|_| copy_all(old, &staging, free)).and_then(|_| put_in_place(&staging, new_dir).map_err(|e| e.to_string()));
    match done {
        Ok(()) => Ok(Some(old.clone())),
        Err(why) => {
            let _ = discard(&staging);
            Err(Failed { from: old.clone(), why })
        }
    }
}

/// Removes what was left of a copy that did not finish last time.
fn discard(staging: &Path) -> Result<(), String> {
    match fs::remove_dir_all(staging) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(format!("{}: {}", staging.display(), e)),
        _ => Ok(()),
    }
}

fn copy_all(old: &Path, to: &Path, free: &dyn Fn(&Path) -> Option<u64>) -> Result<(), String> {
    // The database file and the files next to it are held so that nobody can write to them until the copy ends.
    // If a program is already writing to them, this fails here.
    let mut held: Vec<(PathBuf, File)> = Vec::new();
    for suffix in ["", "-wal", "-journal"] {
        let p = old.join(format!("{DB_FILE}{suffix}"));
        match open_still(&p) {
            Ok(f) => held.push((p, f)),
            Err(e) if !suffix.is_empty() && e.kind() == io::ErrorKind::NotFound => {}
            Err(e) if e.raw_os_error() == Some(SHARING_VIOLATION) => {
                return Err(tr!("다른 프로그램이 이 파일을 쓰고 있습니다: {}", "Another program is using this file: {}", p.display()))
            }
            Err(e) => return Err(format!("{}: {}", p.display(), e)),
        }
    }
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    list(old, Path::new(""), &mut dirs, &mut files)?;

    let need = files.iter().map(|(_, len)| len).sum::<u64>() + SPARE;
    if let Some(left) = to.parent().and_then(free).filter(|left| *left < need) {
        let mb = |b: u64| b.div_ceil(1 << 20);
        return Err(tr!("디스크의 빈 공간이 부족합니다({} MB 필요, {} MB 남음).", "Not enough disk space ({} MB needed, {} MB free).", mb(need), left >> 20));
    }

    let at = |p: &Path, e: io::Error| format!("{}: {}", p.display(), e);
    fs::create_dir_all(to).map_err(|e| at(to, e))?;
    for d in &dirs {
        fs::create_dir(to.join(d)).map_err(|e| at(d, e))?;
    }
    for (rel, _) in &files {
        let from = old.join(rel);
        let mut own;
        let src = match held.iter_mut().find(|(p, _)| *p == from) {
            Some((_, f)) => f,
            None => {
                own = File::open(&from).map_err(|e| at(&from, e))?;
                &mut own
            }
        };
        copy_file(src, &to.join(rel)).map_err(|e| at(&from, e))?;
    }
    Ok(())
}

/// Every file in the folder. `-shm` is left out: it is a shared-memory file SQLite rebuilds from `-wal` (someone else's copy would
/// even be wrong).
fn list(root: &Path, rel: &Path, dirs: &mut Vec<PathBuf>, files: &mut Vec<(PathBuf, u64)>) -> Result<(), String> {
    let dir = root.join(rel);
    let at = |e: io::Error| format!("{}: {}", dir.display(), e);
    for e in fs::read_dir(&dir).map_err(at)? {
        let name = e.map_err(at)?.file_name();
        let rel = rel.join(&name);
        let m = fs::metadata(root.join(&rel)).map_err(|e| format!("{}: {}", root.join(&rel).display(), e))?;
        if m.is_dir() {
            dirs.push(rel.clone());
            list(root, &rel, dirs, files)?;
        } else if !name.to_string_lossy().ends_with(".db-shm") {
            files.push((rel, m.len()));
        }
    }
    Ok(())
}

fn copy_file(src: &mut File, to: &Path) -> io::Result<()> {
    let want = src.metadata()?.len();
    let mut dst = File::create_new(to)?;
    let got = io::copy(src, &mut dst)?;
    dst.sync_all()?;
    if got != want {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, format!("{got} / {want} bytes")));
    }
    Ok(())
}

/// Opens the file so that others can only read it. Waits briefly (3 seconds) for an app that just quit to let go of the file.
fn open_still(p: &Path) -> io::Result<File> {
    let mut o = fs::OpenOptions::new();
    o.read(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut o, 1 /* FILE_SHARE_READ */);
    retry(30, |e| e.raw_os_error() == Some(SHARING_VIOLATION), || o.open(p))
}

/// Renames the fully copied folder to the new name. This can fail for a moment while antivirus software scans the new files.
fn put_in_place(staging: &Path, new_dir: &Path) -> io::Result<()> {
    match fs::remove_dir(new_dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e), // only an empty folder gets removed
        _ => {}
    }
    retry(30, |e| e.kind() == io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(SHARING_VIOLATION), || fs::rename(staging, new_dir))
}

fn retry<T>(times: u32, again: impl Fn(&io::Error) -> bool, mut f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for _ in 1..times {
        match f() {
            Err(e) if again(&e) => std::thread::sleep(Duration::from_millis(100)),
            r => return r,
        }
    }
    f()
}
