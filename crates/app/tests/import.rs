//! Carrying over the data in the old folder after the app was renamed (src/import.rs). Everything runs in temporary folders
//! with made-up data.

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
    /// The folder names left after the carry-over. Used to check that no half-copied folder remains.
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

/// The contents of every file in the folder.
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

/// What an app that died suddenly leaves behind: the last thing saved is only in `-wal`, not in the main file.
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
    // Without -wal this task does not show up (proves that this test really looks at -wal)
    std::fs::create_dir(d.at("no-wal")).unwrap();
    std::fs::copy(old.join(DB_FILE), d.at("no-wal").join(DB_FILE)).unwrap();
    assert!(titles(&d.at("no-wal")).is_empty());
    std::fs::remove_dir_all(d.at("no-wal")).unwrap();

    let before = contents(&old);
    assert_eq!(import(&d.at("New"), std::slice::from_ref(&old), &plenty).unwrap(), Some(old.clone()));
    let got = contents(&d.at("New"));
    assert_eq!(got.len(), 3, "database file, -wal, backup (-shm is created again): {:?}", got.keys());
    for (p, bytes) in &got {
        assert_eq!(before.get(&old.join(p.strip_prefix(d.at("New")).unwrap())), Some(bytes), "{}", p.display());
    }
    assert_eq!(titles(&d.at("New")), ["마지막에 적은 할 일"]);
    assert_eq!(contents(&old), before, "not one byte of the original changed");
    assert_eq!(d.names(), ["New", "Old"]);

    // Starting again does not copy again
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

    // The database file was deleted on purpose to start over: while backups remain, the old data is not brought in again
    std::fs::remove_file(new.join(DB_FILE)).unwrap();
    std::fs::create_dir_all(new.join("backups")).unwrap();
    assert_eq!(import(&new, std::slice::from_ref(&old), &plenty).unwrap(), None);

    // With only an empty folder, the data is carried over
    std::fs::create_dir(d.at("Empty")).unwrap();
    assert_eq!(import(&d.at("Empty"), std::slice::from_ref(&old), &plenty).unwrap(), Some(old));
    assert_eq!(titles(&d.at("Empty")), ["옛것"]);
}

#[test]
fn nothing_to_carry_over_makes_nothing() {
    let d = Dirs::new();
    std::fs::create_dir(d.at("Old")).unwrap(); // a folder with no database file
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
        assert_eq!(dir, d.0, "checks the disk where the new folder will be created");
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

    // Another program has the database file open for writing
    let user = std::fs::OpenOptions::new().read(true).write(true).open(old.join(DB_FILE)).unwrap();
    let e = import(&d.at("New"), std::slice::from_ref(&old), &plenty).unwrap_err();
    assert!(e.why.contains(DB_FILE), "{}", e.why);
    assert_eq!(d.names(), ["Old"]);
    drop(user);

    // The backup cannot be read after the database file was copied
    let locked = std::fs::OpenOptions::new().read(true).share_mode(0).open(old.join("backups").join("takt-2026-12-20.db")).unwrap();
    let e = import(&d.at("New"), std::slice::from_ref(&old), &plenty).unwrap_err();
    assert!(e.why.contains("takt-2026-12-20.db"), "{}", e.why);
    assert_eq!(d.names(), ["Old"], "the partial copy is cleaned up too");
    drop(locked);
    assert_eq!(contents(&old), before);

    // Leftovers from a copy that was cut off last time do not matter: it starts over from the beginning
    std::fs::create_dir_all(d.at("New.importing").join("backups")).unwrap();
    std::fs::write(d.at("New.importing").join(DB_FILE), b"half").unwrap();
    assert_eq!(import(&d.at("New"), std::slice::from_ref(&old), &plenty).unwrap(), Some(old));
    assert_eq!((d.names(), titles(&d.at("New"))), (vec!["New".to_string(), "Old".into()], vec!["할 일".to_string()]));
}
