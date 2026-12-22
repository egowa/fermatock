//! 앱 이름이 바뀐 뒤 옛 폴더의 기록을 이어받는 것(src/import.rs). 모두 임시 폴더에서 지어낸 자료로 한다.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use takt_app::import::{import, DB_FILE};
use takt_store::Store;

static N: AtomicU32 = AtomicU32::new(0);

struct Dirs(PathBuf);

impl Dirs {
    fn new() -> Dirs {
        let d = std::env::temp_dir().join(format!("takt-import-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dirs(d)
    }
    fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    /// 이어받기 뒤에 남은 폴더 이름들. 복사하다 만 폴더가 없는지 본다.
    fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }
}

impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn plenty(_: &Path) -> Option<u64> {
    Some(u64::MAX)
}

/// 폴더 안 모든 파일의 내용.
fn contents(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(contents(&p));
        } else {
            out.insert(p.clone(), std::fs::read(&p).unwrap());
        }
    }
    out
}

fn titles(dir: &Path) -> Vec<String> {
    let (s, report) = Store::open(&dir.join(DB_FILE)).unwrap();
    assert!(!report.created && report.quarantined.is_none(), "{report:?}");
    s.list_tasks(true).unwrap().into_iter().map(|t| t.title).collect()
}

/// 갑자기 꺼진 앱이 남긴 모양: 마지막에 저장한 것이 본 파일이 아니라 `-wal`에만 있다.
fn crashed(d: &Dirs, name: &str, task: &str) -> PathBuf {
    let (live, dir) = (d.at("live"), d.at(name));
    std::fs::create_dir_all(dir.join("backups")).unwrap();
    let (s, _) = Store::open(&live.join(DB_FILE)).unwrap();
    s.conn().execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
    let mut s = s;
    s.add_task(task, None, 1).unwrap();
    for f in ["", "-wal", "-shm"] {
        std::fs::copy(live.join(format!("{DB_FILE}{f}")), dir.join(format!("{DB_FILE}{f}"))).unwrap();
    }
    std::fs::write(dir.join("backups").join("takt-2026-12-20.db"), b"backup").unwrap();
    drop(s);
    std::fs::remove_dir_all(&live).unwrap();
    assert!(std::fs::metadata(dir.join("takt.db-wal")).unwrap().len() > 0);
    dir
}

#[test]
fn copies_everything_including_the_wal_and_leaves_the_old_folder_alone() {
    let d = Dirs::new();
    let old = crashed(&d, "Old", "마지막에 적은 할 일");
    // -wal이 없으면 이 할 일은 보이지 않는다(이 시험이 -wal을 정말 보는지)
    std::fs::create_dir(d.at("no-wal")).unwrap();
    std::fs::copy(old.join(DB_FILE), d.at("no-wal").join(DB_FILE)).unwrap();
    assert!(titles(&d.at("no-wal")).is_empty());
    std::fs::remove_dir_all(d.at("no-wal")).unwrap();

    let before = contents(&old);
    assert_eq!(import(&d.at("New"), std::slice::from_ref(&old), &plenty).unwrap(), Some(old.clone()));
    let got = contents(&d.at("New"));
    assert_eq!(got.len(), 3, "저장 파일, -wal, 백업(-shm은 다시 만들어진다): {:?}", got.keys());
    for (p, bytes) in &got {
        assert_eq!(before.get(&old.join(p.strip_prefix(d.at("New")).unwrap())), Some(bytes), "{}", p.display());
    }
    assert_eq!(titles(&d.at("New")), ["마지막에 적은 할 일"]);
    assert_eq!(contents(&old), before, "원본은 한 글자도 바뀌지 않음");
    assert_eq!(d.names(), ["New", "Old"]);

    // 다시 켜면 다시 복사하지 않는다
    assert_eq!(import(&d.at("New"), &[old], &plenty).unwrap(), None);
}

#[test]
fn a_new_folder_with_anything_in_it_is_never_touched() {
    let d = Dirs::new();
    let old = crashed(&d, "Old", "옛것");
    let new = d.at("New");
    let (mut s, _) = Store::open(&new.join(DB_FILE)).unwrap();
    s.add_task("새것", None, 1).unwrap();
    drop(s);
    let before = contents(&new);
    assert_eq!(import(&new, std::slice::from_ref(&old), &plenty).unwrap(), None);
    assert_eq!(contents(&new), before);

    // 저장 파일을 일부러 지우고 새로 시작하려는 경우: 백업이 남아 있으면 옛 기록을 다시 불러오지 않는다
    std::fs::remove_file(new.join(DB_FILE)).unwrap();
    std::fs::create_dir_all(new.join("backups")).unwrap();
    assert_eq!(import(&new, std::slice::from_ref(&old), &plenty).unwrap(), None);

    // 빈 폴더만 있으면 이어받는다
    std::fs::create_dir(d.at("Empty")).unwrap();
    assert_eq!(import(&d.at("Empty"), std::slice::from_ref(&old), &plenty).unwrap(), Some(old));
    assert_eq!(titles(&d.at("Empty")), ["옛것"]);
}

#[test]
fn nothing_to_carry_over_makes_nothing() {
    let d = Dirs::new();
    std::fs::create_dir(d.at("Old")).unwrap(); // 저장 파일이 없는 폴더
    assert_eq!(import(&d.at("New"), &[d.at("Older"), d.at("Old")], &plenty).unwrap(), None);
    assert_eq!(import(&d.at("New"), &[], &plenty).unwrap(), None);
    assert_eq!(d.names(), ["Old"]);
}

#[test]
fn the_most_recent_old_name_wins() {
    let d = Dirs::new();
    let (first, second) = (crashed(&d, "First", "더 옛것"), crashed(&d, "Second", "최근 것"));
    assert_eq!(import(&d.at("New"), &[d.at("Gone"), second.clone(), first], &plenty).unwrap(), Some(second));
    assert_eq!(titles(&d.at("New")), ["최근 것"]);
}

#[test]
fn not_enough_space_changes_nothing() {
    let d = Dirs::new();
    let old = crashed(&d, "Old", "할 일");
    let before = contents(&old);
    let e = import(&d.at("New"), std::slice::from_ref(&old), &|dir| {
        assert_eq!(dir, d.0, "새 폴더가 생길 디스크를 본다");
        Some(1 << 20)
    })
    .unwrap_err();
    assert!(e.why.contains("1 MB"), "{}", e.why);
    assert_eq!((d.names(), contents(&old)), (vec!["Old".to_string()], before));
}

#[cfg(windows)]
#[test]
fn a_file_in_use_or_a_failure_halfway_leaves_no_new_folder() {
    use std::os::windows::fs::OpenOptionsExt;
    let d = Dirs::new();
    let old = crashed(&d, "Old", "할 일");
    let before = contents(&old);

    // 다른 프로그램이 저장 파일을 쓰려고 열어 둠
    let user = std::fs::OpenOptions::new().read(true).write(true).open(old.join(DB_FILE)).unwrap();
    let e = import(&d.at("New"), std::slice::from_ref(&old), &plenty).unwrap_err();
    assert!(e.why.contains(DB_FILE), "{}", e.why);
    assert_eq!(d.names(), ["Old"]);
    drop(user);

    // 저장 파일까지 복사한 뒤 백업을 읽지 못함
    let locked = std::fs::OpenOptions::new().read(true).share_mode(0).open(old.join("backups").join("takt-2026-12-20.db")).unwrap();
    let e = import(&d.at("New"), std::slice::from_ref(&old), &plenty).unwrap_err();
    assert!(e.why.contains("takt-2026-12-20.db"), "{}", e.why);
    assert_eq!(d.names(), ["Old"], "복사하던 것도 치운다");
    drop(locked);
    assert_eq!(contents(&old), before);

    // 지난번에 복사하다 꺼져 남은 것이 있어도 처음부터 다시 한다
    std::fs::create_dir_all(d.at("New.importing").join("backups")).unwrap();
    std::fs::write(d.at("New.importing").join(DB_FILE), b"half").unwrap();
    assert_eq!(import(&d.at("New"), std::slice::from_ref(&old), &plenty).unwrap(), Some(old));
    assert_eq!((d.names(), titles(&d.at("New"))), (vec!["New".to_string(), "Old".into()], vec!["할 일".to_string()]));
}
