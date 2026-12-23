//! 앱 이름(`APP_ID`)이 바뀐 뒤 처음 켤 때, 옛 이름의 데이터 폴더를 통째로 복사해 이어 쓴다(docs/14-rename.md).
//!
//! - 옛 폴더에는 아무것도 쓰지 않는다. SQLite로 열지도 않는다(열었다 닫으면 `-wal`이 본 파일에 합쳐져 원본이 바뀐다).
//! - 옆 폴더에 다 복사한 뒤 이름을 한 번에 바꾼다. 도중에 실패하거나 꺼져도 새 폴더는 생기지 않아, 다음에 처음부터 다시 한다.
//! - 새 폴더에 이미 저장 파일이나 다른 파일이 있으면 아무것도 하지 않는다.
//!
//! 옛 이름의 앱을 끝내고 다시 켜지지 못하게 잡아 두는 일은 부르는 쪽(`main.rs`)이 먼저 한다.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;
use takt_core::tr;

/// 저장 파일 이름. 앱 이름이 바뀌어도 그대로 둔다.
pub const DB_FILE: &str = "takt.db";

/// 복사한 뒤에도 남겨 둘 빈 공간.
const SPARE: u64 = 16 << 20;

/// 다른 프로그램이 쓰기로 열어 둔 파일(ERROR_SHARING_VIOLATION).
const SHARING_VIOLATION: i32 = 32;

/// 옛 폴더에서 이어받지 못했다. 옛 폴더는 그대로이고 새 폴더는 만들지 않았다.
#[derive(Debug)]
pub struct Failed {
    pub from: PathBuf,
    pub why: String,
}

/// `new_dir`에 아직 아무것도 없고 `old_dirs`(최근 이름부터) 중 저장 파일이 있는 폴더가 있으면 복사한다.
/// 이어받았으면 그 옛 폴더. `free`는 그 폴더가 있는 디스크의 빈 공간(모르면 `None`).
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

/// 지난번에 복사하다 만 것을 지운다.
fn discard(staging: &Path) -> Result<(), String> {
    match fs::remove_dir_all(staging) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(format!("{}: {}", staging.display(), e)),
        _ => Ok(()),
    }
}

fn copy_all(old: &Path, to: &Path, free: &dyn Fn(&Path) -> Option<u64>) -> Result<(), String> {
    // 저장 파일과 그 곁의 파일은 복사가 끝날 때까지 아무도 쓰지 못하게 잡아 둔다. 이미 쓰는 프로그램이 있으면 여기서 실패한다.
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

/// 폴더 안의 모든 파일. `-shm`은 SQLite가 `-wal`에서 다시 만드는 메모리 공유용 파일이라 뺀다(남의 것이면 오히려 틀린다).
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

/// 다른 쪽은 읽기만 할 수 있게 연다. 방금 끝난 앱이 파일을 놓을 때까지 잠깐(3초) 기다린다.
fn open_still(p: &Path) -> io::Result<File> {
    let mut o = fs::OpenOptions::new();
    o.read(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut o, 1 /* FILE_SHARE_READ */);
    retry(30, |e| e.raw_os_error() == Some(SHARING_VIOLATION), || o.open(p))
}

/// 다 복사한 폴더를 새 이름으로 바꾼다. 백신이 새 파일을 검사하는 동안에는 잠깐 실패할 수 있다.
fn put_in_place(staging: &Path, new_dir: &Path) -> io::Result<()> {
    match fs::remove_dir(new_dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e), // 빈 폴더만 지워진다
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
