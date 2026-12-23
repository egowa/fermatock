//! The storage layer: one SQLite file (P-17, P-18).
//!
//! - WAL + `synchronous=FULL`. State transitions are saved immediately; while Running the state is saved by checkpoints.
//! - Completion (adding the record + the counter + the next state) is the single transaction [`Store::commit_completion`].
//!   `focus_records.session_id` is a unique key, so the same session is never recorded twice.
//! - On open, `quick_check` looks for damage; a damaged file is renamed and kept, and the app starts with a new file.
//!   It is never silently overwritten (the interface is told through [`OpenReport::quarantined`]).
//! - A file written by a newer version (a higher schema version) is refused and left untouched.
//! - A backup copy is made once a day and the latest 3 are kept ([`Store::backup_if_due`]).
//!
//! It makes no rule decisions (that is takt-core).

pub mod schema;

use rusqlite::{params, Connection, ErrorCode, OptionalExtension};
use std::path::{Path, PathBuf};
use takt_core::lang::pick;
use takt_core::{tr, FocusRecord, Mode, Settings, Status, TimerState};

pub use schema::{MIGRATIONS, SCHEMA_VERSION};

/// How many backups to keep (docs/behavior.md).
pub const BACKUPS_TO_KEEP: usize = 3;

#[derive(Debug)]
pub enum StoreError {
    Sqlite(rusqlite::Error),
    Io(std::io::Error),
    /// A file written by a version newer than this build. It is left untouched.
    TooNew {
        found: u32,
        supported: u32,
    },
    /// Invalid input (an empty title, a task that does not exist, and so on).
    Invalid(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Sqlite(e) => f.write_str(&tr!("저장 파일 오류: {}", "Data file error: {}", e)),
            StoreError::Io(e) => f.write_str(&tr!("파일 오류: {}", "File error: {}", e)),
            StoreError::TooNew { found, supported } => f.write_str(&tr!(
                "저장 파일이 더 새 버전의 {}에서 만들어졌습니다(파일 v{}, 이 프로그램 v{}). 파일은 그대로 두었습니다.",
                "The data file was made by a newer version of {} (file v{}, this app v{}). It was left unchanged.",
                takt_core::APP_NAME,
                found,
                supported
            )),
            StoreError::Invalid(s) => write!(f, "{}", s),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        StoreError::Sqlite(e)
    }
}
impl From<std::io::Error> for StoreError {
    fn from(e: std::io::Error) -> Self {
        StoreError::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// The result of opening. It holds what the interface should tell the user.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenReport {
    /// A new file was created.
    pub created: bool,
    /// The version before migration (only when a migration ran).
    pub migrated_from: Option<u32>,
    pub version: u32,
    /// The new name of the original file that was damaged and quarantined.
    pub quarantined: Option<PathBuf>,
    pub quarantine_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub id: i64,
    pub title: String,
    pub done: bool,
    pub position: i64,
    pub estimate: Option<u32>,
    pub created_at_utc: i64,
    pub done_at_utc: Option<i64>,
    /// The number and total length of the finished focus sessions recorded under this task (computed from the records).
    pub focus_count: i64,
    pub focus_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordRow {
    pub id: i64,
    pub session_id: String,
    /// The task it is linked to now. `None` if the task is deleted (marked), so the record shows as unassigned.
    pub task_id: Option<i64>,
    pub duration_ms: i64,
    pub completed_at_utc: i64,
}

enum OpenFail {
    Corrupt(String),
    TooNew(u32),
    Other(StoreError),
}

impl From<rusqlite::Error> for OpenFail {
    fn from(e: rusqlite::Error) -> Self {
        match e.sqlite_error_code() {
            Some(ErrorCode::NotADatabase) | Some(ErrorCode::DatabaseCorrupt) => OpenFail::Corrupt(e.to_string()),
            _ => OpenFail::Other(StoreError::Sqlite(e)),
        }
    }
}

fn wall_now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn path_with_suffix(p: &Path, suffix: &str) -> PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

const K_FOCUS: &str = "timer.focus_ms";
const K_SHORT: &str = "timer.short_break_ms";
const K_LONG: &str = "timer.long_break_ms";
const K_INTERVAL: &str = "timer.long_break_interval";
const K_AUTO_BREAKS: &str = "timer.auto_start_breaks";
const K_AUTO_FOCUS: &str = "timer.auto_start_focus";
/// Vim keys on. 1/0. New files get 0. If the value is missing, the file was made when on was the default (D-05).
pub const K_VIM: &str = "ui.vim";

pub struct Store {
    conn: Connection,
    path: PathBuf,
}

impl Store {
    /// Opens with the default list of migrations.
    pub fn open(path: &Path) -> Result<(Store, OpenReport)> {
        Store::open_with(path, MIGRATIONS)
    }

    /// Opens with a given list of migrations (for tests that imitate an old version or a failing migration).
    pub fn open_with(path: &Path, migrations: &[&str]) -> Result<(Store, OpenReport)> {
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() {
                std::fs::create_dir_all(dir)?;
            }
        }
        let existed = std::fs::metadata(path).map(|m| m.len() > 0).unwrap_or(false);
        let mut report = OpenReport { created: !existed, ..Default::default() };
        // If the file does not even start with the SQLite header, quarantine it right away without handing it to SQLite
        // (this keeps SQLite from deleting the WAL file next to it while opening, which would destroy the evidence).
        let attempt = if existed && !has_sqlite_header(path)? {
            Err(OpenFail::Corrupt(pick("SQLite 파일 머리말이 아님", "not an SQLite file").into()))
        } else {
            Store::try_open(path, migrations)
        };
        match attempt {
            Ok((store, from)) => {
                report.migrated_from = from.filter(|v| *v > 0 && existed);
                report.version = migrations.len() as u32;
                if report.created {
                    store.set_setting(K_VIM, "0")?;
                }
                Ok((store, report))
            }
            Err(OpenFail::TooNew(found)) => Err(StoreError::TooNew { found, supported: migrations.len() as u32 }),
            Err(OpenFail::Other(e)) => Err(e),
            Err(OpenFail::Corrupt(reason)) => {
                let moved = quarantine(path)?;
                let (store, _) = Store::try_open(path, migrations).map_err(|f| match f {
                    OpenFail::Corrupt(r) => StoreError::Invalid(tr!("새 저장 파일도 열 수 없습니다: {}", "A new data file could not be opened either: {}", r)),
                    OpenFail::TooNew(v) => StoreError::TooNew { found: v, supported: migrations.len() as u32 },
                    OpenFail::Other(e) => e,
                })?;
                report.created = true;
                report.version = migrations.len() as u32;
                report.quarantined = Some(moved);
                report.quarantine_reason = Some(reason);
                store.set_setting(K_VIM, "0")?;
                Ok((store, report))
            }
        }
    }

    /// On success: (Store, the version before migration).
    fn try_open(path: &Path, migrations: &[&str]) -> std::result::Result<(Store, Option<u32>), OpenFail> {
        let mut conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        // Make SQLite read the header so that "not a database" is caught here.
        let version: u32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let supported = migrations.len() as u32;
        if version > supported {
            return Err(OpenFail::TooNew(version));
        }
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        let check: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        if check != "ok" {
            return Err(OpenFail::Corrupt(format!("quick_check: {}", check)));
        }
        for (i, sql) in migrations.iter().enumerate().skip(version as usize) {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", (i + 1) as u32)?;
            tx.commit()?;
        }
        let from = if version < supported { Some(version) } else { None };
        Ok((Store { conn, path: path.to_path_buf() }, from))
    }

    /// How long to wait while another connection holds the write lock (5 seconds by default).
    pub fn set_busy_timeout(&self, ms: u64) -> Result<()> {
        Ok(self.conn.busy_timeout(std::time::Duration::from_millis(ms))?)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn schema_version(&self) -> Result<u32> {
        Ok(self.conn.pragma_query_value(None, "user_version", |r| r.get(0))?)
    }

    /// The result of `PRAGMA integrity_check` ("ok" when sound).
    pub fn integrity_check(&self) -> Result<String> {
        Ok(self.conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?)
    }

    /// Read-only access for tests and diagnostics.
    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    // ---------------- Settings ----------------

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    /// The timer settings. Missing or unreadable values are filled with the defaults. If the values make no sense, all of
    /// them fall back to the defaults.
    pub fn load_settings(&self) -> Result<Settings> {
        let d = Settings::default();
        let int = |k: &str, def: i64| -> Result<i64> { Ok(self.get_setting(k)?.and_then(|v| v.parse().ok()).unwrap_or(def)) };
        let flag = |k: &str, def: bool| -> Result<bool> {
            Ok(match self.get_setting(k)?.as_deref() {
                Some("1") | Some("true") => true,
                Some("0") | Some("false") => false,
                _ => def,
            })
        };
        let s = Settings {
            focus_ms: int(K_FOCUS, d.focus_ms)?,
            short_break_ms: int(K_SHORT, d.short_break_ms)?,
            long_break_ms: int(K_LONG, d.long_break_ms)?,
            long_break_interval: u32::try_from(int(K_INTERVAL, d.long_break_interval as i64)?).unwrap_or(0),
            auto_start_breaks: flag(K_AUTO_BREAKS, d.auto_start_breaks)?,
            auto_start_focus: flag(K_AUTO_FOCUS, d.auto_start_focus)?,
        };
        Ok(if s.is_sane() { s } else { d })
    }

    /// Saves the timer settings in one transaction. Validation is done by core (development values in seconds can be saved too).
    pub fn save_settings(&mut self, s: &Settings) -> Result<()> {
        let tx = self.conn.transaction()?;
        for (k, v) in [
            (K_FOCUS, s.focus_ms.to_string()),
            (K_SHORT, s.short_break_ms.to_string()),
            (K_LONG, s.long_break_ms.to_string()),
            (K_INTERVAL, s.long_break_interval.to_string()),
            (K_AUTO_BREAKS, (s.auto_start_breaks as u8).to_string()),
            (K_AUTO_FOCUS, (s.auto_start_focus as u8).to_string()),
        ] {
            tx.execute(
                "INSERT INTO settings(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![k, v],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    // ---------------- Timer state ----------------

    /// The saved timer state. The restore rules (Running → Paused and so on) are handled by `TimerState::restore`.
    pub fn load_timer(&self) -> Result<Option<TimerState>> {
        let row = self
            .conn
            .query_row(
                "SELECT mode, status, session_id, target_ms, remaining_ms, override_ms, cycle_count,
                        last_focus_completed_at_utc, selected_task_id, last_completed
                   FROM timer_state WHERE id = 1",
                [],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, Option<i64>>(5)?,
                        r.get::<_, i64>(6)?,
                        r.get::<_, Option<i64>>(7)?,
                        r.get::<_, Option<i64>>(8)?,
                        r.get::<_, Option<String>>(9)?,
                    ))
                },
            )
            .optional()?;
        let Some((mode, status, session_id, target_ms, remaining_ms, override_ms, cycle, last_focus, selected, last_completed)) = row
        else {
            return Ok(None);
        };
        let (Some(mode), Some(status)) = (Mode::parse(&mode), Status::parse(&status)) else {
            return Err(StoreError::Invalid(tr!("timer_state 값을 읽을 수 없음: {} / {}", "Unreadable timer_state: {} / {}", mode, status)));
        };
        Ok(Some(TimerState {
            mode,
            status,
            session_id,
            target_ms,
            remaining_ms,
            override_ms,
            next_focus_ms: self.get_setting(K_NEXT_FOCUS)?.and_then(|v| v.parse().ok()),
            cycle_count: u32::try_from(cycle).unwrap_or(0),
            last_focus_completed_wall_ms: last_focus,
            selected_task: selected,
            last_completed: last_completed.as_deref().and_then(Mode::parse),
            run: None,
        }))
    }

    /// State transitions and checkpoints. Pass a `state` made with `TimerState::checkpoint_view`.
    pub fn save_timer(&mut self, state: &TimerState) -> Result<()> {
        let tx = self.conn.transaction()?;
        upsert_timer(&tx, state)?;
        tx.commit()?;
        Ok(())
    }

    /// The completion transaction: commits the new records and the next state (including the counter) together (docs/behavior.md).
    /// A record whose session ID already exists is skipped. Returns the number of records newly inserted.
    /// If the task to record under was deleted or marked completed in the meantime, the record is inserted as unassigned
    /// (a second safeguard for D-02 rule 4).
    pub fn commit_completion(&mut self, records: &[FocusRecord], state: &TimerState) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut inserted = 0;
        for rec in records {
            inserted += tx.execute(
                "INSERT OR IGNORE INTO focus_records(session_id, task_id, duration_ms, completed_at_utc)
                 VALUES(?1, (SELECT id FROM tasks WHERE id = ?2 AND deleted_at_utc IS NULL AND done = 0), ?3, ?4)",
                params![rec.session_id, rec.task_id, rec.duration_ms, rec.completed_at_wall_ms],
            )?;
        }
        upsert_timer(&tx, state)?;
        tx.commit()?;
        Ok(inserted)
    }

    // ---------------- Tasks ----------------

    pub fn add_task(&mut self, title: &str, estimate: Option<u32>, now_utc: i64) -> Result<i64> {
        let title = clean_title(title)?;
        check_estimate(estimate)?;
        let tx = self.conn.transaction()?;
        let pos: i64 = tx.query_row("SELECT COALESCE(MAX(position), 0) + 1 FROM tasks", [], |r| r.get(0))?;
        tx.execute(
            "INSERT INTO tasks(title, position, estimate, created_at_utc) VALUES(?1, ?2, ?3, ?4)",
            params![title, pos, estimate, now_utc],
        )?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(id)
    }

    pub fn rename_task(&self, id: i64, title: &str) -> Result<()> {
        let title = clean_title(title)?;
        self.one_row(self.conn.execute("UPDATE tasks SET title = ?2 WHERE id = ?1 AND deleted_at_utc IS NULL", params![id, title])?, id)
    }

    pub fn set_task_estimate(&self, id: i64, estimate: Option<u32>) -> Result<()> {
        check_estimate(estimate)?;
        self.one_row(
            self.conn.execute("UPDATE tasks SET estimate = ?2 WHERE id = ?1 AND deleted_at_utc IS NULL", params![id, estimate])?,
            id,
        )
    }

    /// Toggles completed / not completed. When a task becomes completed, `Action::TaskUnavailable` must be sent as well
    /// (takt-service does that).
    pub fn set_task_done(&self, id: i64, done: bool, now_utc: i64) -> Result<()> {
        self.one_row(
            self.conn.execute(
                "UPDATE tasks SET done = ?2, done_at_utc = CASE WHEN ?2 = 1 THEN ?3 END WHERE id = ?1 AND deleted_at_utc IS NULL",
                params![id, done as i64, now_utc],
            )?,
            id,
        )
    }

    /// Marks a task deleted (can be undone). Its records are kept but show as unassigned (docs/behavior.md).
    pub fn delete_task(&self, id: i64, now_utc: i64) -> Result<()> {
        self.one_row(
            self.conn.execute("UPDATE tasks SET deleted_at_utc = ?2 WHERE id = ?1 AND deleted_at_utc IS NULL", params![id, now_utc])?,
            id,
        )
    }

    /// Undoes a deletion: the links from its records come back too.
    pub fn restore_task(&self, id: i64) -> Result<()> {
        self.one_row(self.conn.execute("UPDATE tasks SET deleted_at_utc = NULL WHERE id = ?1 AND deleted_at_utc IS NOT NULL", [id])?, id)
    }

    /// Really deletes tasks whose deletion mark is older than `before_utc`. The links from records are cut (they stay as unassigned).
    pub fn purge_deleted_tasks(&mut self, before_utc: i64) -> Result<usize> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE focus_records SET task_id = NULL
              WHERE task_id IN (SELECT id FROM tasks WHERE deleted_at_utc IS NOT NULL AND deleted_at_utc < ?1)",
            [before_utc],
        )?;
        let n = tx.execute("DELETE FROM tasks WHERE deleted_at_utc IS NOT NULL AND deleted_at_utc < ?1", [before_utc])?;
        tx.commit()?;
        Ok(n)
    }

    /// Reorders: moves the task to position `to_index` (from 0) among the tasks that are not deleted.
    pub fn move_task(&mut self, id: i64, to_index: usize) -> Result<()> {
        let tx = self.conn.transaction()?;
        let mut ids: Vec<i64> = {
            let mut st = tx.prepare("SELECT id FROM tasks WHERE deleted_at_utc IS NULL ORDER BY position, id")?;
            let v = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
            v
        };
        let Some(from) = ids.iter().position(|x| *x == id) else {
            return Err(StoreError::Invalid(tr!("할 일 {}이(가) 없습니다", "Task {} does not exist", id)));
        };
        ids.remove(from);
        ids.insert(to_index.min(ids.len()), id);
        for (i, tid) in ids.iter().enumerate() {
            tx.execute("UPDATE tasks SET position = ?2 WHERE id = ?1", params![tid, i as i64 + 1])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The tasks that are not deleted, in order. Completed ones only with `include_done` (hidden by default).
    pub fn list_tasks(&self, include_done: bool) -> Result<Vec<Task>> {
        let mut st = self.conn.prepare(
            "SELECT t.id, t.title, t.done, t.position, t.estimate, t.created_at_utc, t.done_at_utc,
                    COUNT(r.id), COALESCE(SUM(r.duration_ms), 0)
               FROM tasks t
               LEFT JOIN focus_records r ON r.task_id = t.id AND r.deleted_at_utc IS NULL
              WHERE t.deleted_at_utc IS NULL AND (?1 OR t.done = 0)
              GROUP BY t.id
              ORDER BY t.position, t.id",
        )?;
        let rows = st
            .query_map([include_done], |r| {
                Ok(Task {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    done: r.get::<_, i64>(2)? != 0,
                    position: r.get(3)?,
                    estimate: r.get(4)?,
                    created_at_utc: r.get(5)?,
                    done_at_utc: r.get(6)?,
                    focus_count: r.get(7)?,
                    focus_ms: r.get(8)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Whether the task can be selected to record this session under (it exists, is not deleted, and is not completed).
    pub fn task_is_selectable(&self, id: i64) -> Result<bool> {
        Ok(self
            .conn
            .query_row("SELECT 1 FROM tasks WHERE id = ?1 AND deleted_at_utc IS NULL AND done = 0", [id], |_| Ok(()))
            .optional()?
            .is_some())
    }

    // ---------------- Session records ----------------

    /// The records, most recent first. With `unassigned_only`, only the unassigned ones (the default filter in docs/behavior.md).
    pub fn list_records(&self, unassigned_only: bool, limit: usize) -> Result<Vec<RecordRow>> {
        let mut st = self.conn.prepare(
            "SELECT r.id, r.session_id,
                    CASE WHEN t.id IS NOT NULL AND t.deleted_at_utc IS NULL THEN r.task_id END AS eff_task,
                    r.duration_ms, r.completed_at_utc
               FROM focus_records r
               LEFT JOIN tasks t ON t.id = r.task_id
              WHERE r.deleted_at_utc IS NULL
                AND (NOT ?1 OR t.id IS NULL OR t.deleted_at_utc IS NOT NULL)
              ORDER BY r.completed_at_utc DESC, r.id DESC
              LIMIT ?2",
        )?;
        let rows = st
            .query_map(params![unassigned_only, limit as i64], |r| {
                Ok(RecordRow {
                    id: r.get(0)?,
                    session_id: r.get(1)?,
                    task_id: r.get(2)?,
                    duration_ms: r.get(3)?,
                    completed_at_utc: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Assigns, reassigns or unassigns (`None`) afterwards. It has nothing to do with the cycle counter (C6).
    pub fn assign_record(&self, record_id: i64, task: Option<i64>) -> Result<()> {
        if let Some(t) = task {
            let ok =
                self.conn.query_row("SELECT 1 FROM tasks WHERE id = ?1 AND deleted_at_utc IS NULL", [t], |_| Ok(())).optional()?.is_some();
            if !ok {
                return Err(StoreError::Invalid(tr!("할 일 {}이(가) 없습니다", "Task {} does not exist", t)));
            }
        }
        self.one_row(
            self.conn
                .execute("UPDATE focus_records SET task_id = ?2 WHERE id = ?1 AND deleted_at_utc IS NULL", params![record_id, task])?,
            record_id,
        )
    }

    /// Marks a record deleted (D-09, can be undone).
    pub fn delete_record(&self, record_id: i64, now_utc: i64) -> Result<()> {
        self.one_row(
            self.conn.execute(
                "UPDATE focus_records SET deleted_at_utc = ?2 WHERE id = ?1 AND deleted_at_utc IS NULL",
                params![record_id, now_utc],
            )?,
            record_id,
        )
    }

    pub fn restore_record(&self, record_id: i64) -> Result<()> {
        self.one_row(
            self.conn
                .execute("UPDATE focus_records SET deleted_at_utc = NULL WHERE id = ?1 AND deleted_at_utc IS NOT NULL", [record_id])?,
            record_id,
        )
    }

    /// Really deletes records whose deletion mark is old. The session ID goes with them, but that session has already ended,
    /// so it cannot be recorded again.
    pub fn purge_deleted_records(&self, before_utc: i64) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM focus_records WHERE deleted_at_utc IS NOT NULL AND deleted_at_utc < ?1", [before_utc])?)
    }

    /// The number of records not marked deleted.
    pub fn record_count(&self) -> Result<i64> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM focus_records WHERE deleted_at_utc IS NULL", [], |r| r.get(0))?)
    }

    // ---------------- Backup ----------------

    /// If there is no backup for today (`today`, the local date as `YYYY-MM-DD`), creates `dir/takt-YYYY-MM-DD.db` and deletes
    /// old ones so that only the latest `keep` remain. Returns the path if one was made. The copy is written under a temporary
    /// name and then renamed, so that no half-written backup is left behind.
    pub fn backup_if_due(&self, dir: &Path, today: &str, keep: usize) -> Result<Option<PathBuf>> {
        let valid =
            today.len() == 10 && today.chars().enumerate().all(|(i, c)| if i == 4 || i == 7 { c == '-' } else { c.is_ascii_digit() });
        if !valid {
            return Err(StoreError::Invalid(tr!("날짜 형식이 아닙니다: {}", "Not a date: {}", today)));
        }
        let target = dir.join(format!("takt-{}.db", today));
        if target.exists() {
            return Ok(None);
        }
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join(format!("takt-{}.db.tmp", today));
        let _ = std::fs::remove_file(&tmp);
        self.conn.execute("VACUUM INTO ?1", [tmp.to_string_lossy()])?;
        std::fs::rename(&tmp, &target)?;
        let mut backups: Vec<PathBuf> = std::fs::read_dir(dir)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                n.starts_with("takt-") && n.ends_with(".db") && n.len() == "takt-YYYY-MM-DD.db".len()
            })
            .collect();
        backups.sort();
        while backups.len() > keep.max(1) {
            let old = backups.remove(0);
            std::fs::remove_file(&old)?;
        }
        Ok(Some(target))
    }

    fn one_row(&self, changed: usize, id: i64) -> Result<()> {
        if changed == 1 {
            Ok(())
        } else {
            Err(StoreError::Invalid(tr!("대상 {}을(를) 찾을 수 없습니다", "Item {} was not found", id)))
        }
    }
}

/// The length (ms) of the next focus session only, set with `:timer`. There is no row when it is not set.
const K_NEXT_FOCUS: &str = "timer.next_focus_ms";

fn upsert_timer(conn: &Connection, s: &TimerState) -> Result<()> {
    conn.execute(
        "INSERT INTO timer_state(id, mode, status, session_id, target_ms, remaining_ms, override_ms, cycle_count,
                                 last_focus_completed_at_utc, selected_task_id, last_completed, checkpoint_at_utc)
         VALUES(1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT(id) DO UPDATE SET
           mode = excluded.mode, status = excluded.status, session_id = excluded.session_id,
           target_ms = excluded.target_ms, remaining_ms = excluded.remaining_ms, override_ms = excluded.override_ms,
           cycle_count = excluded.cycle_count, last_focus_completed_at_utc = excluded.last_focus_completed_at_utc,
           selected_task_id = excluded.selected_task_id, last_completed = excluded.last_completed,
           checkpoint_at_utc = excluded.checkpoint_at_utc",
        params![
            s.mode.as_str(),
            s.status.as_str(),
            s.session_id,
            s.target_ms,
            s.remaining_ms,
            s.override_ms,
            s.cycle_count as i64,
            s.last_focus_completed_wall_ms,
            s.selected_task,
            s.last_completed.map(|m| m.as_str()),
            wall_now_ms(),
        ],
    )?;
    // Kept in the settings table without raising the schema version (so that an older executable can still open the file).
    // It is in the same transaction as the state.
    match s.next_focus_ms {
        Some(ms) => conn.execute(
            "INSERT INTO settings(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![K_NEXT_FOCUS, ms.to_string()],
        )?,
        None => conn.execute("DELETE FROM settings WHERE key = ?1", params![K_NEXT_FOCUS])?,
    };
    Ok(())
}

fn clean_title(title: &str) -> Result<String> {
    let t = title.trim();
    if t.is_empty() {
        return Err(StoreError::Invalid(pick("제목이 비어 있습니다", "The title is empty").into()));
    }
    if t.chars().count() > 500 {
        return Err(StoreError::Invalid(pick("제목이 너무 깁니다(500자 이하)", "The title is too long (500 characters at most)").into()));
    }
    Ok(t.to_string())
}

fn check_estimate(e: Option<u32>) -> Result<()> {
    match e {
        Some(n) if !(1..=99).contains(&n) => Err(StoreError::Invalid(pick("예상 세션 수는 1~99입니다", "The estimate must be 1 to 99 sessions").into())),
        _ => Ok(()),
    }
}

/// From a GitHub release response (JSON): the tag, whether it is a prerelease, and whether it is a draft. `None` if any of
/// them is missing or of another type, or if the JSON is broken.
/// No JSON library is added; the parser of SQLite, which is already included, is used.
pub fn read_release(json: &str) -> Option<(String, bool, bool)> {
    const T: [&str; 3] = ["$.tag_name", "$.prerelease", "$.draft"];
    let c = Connection::open_in_memory().ok()?;
    let sql = "SELECT json_type(?1, ?2), json_extract(?1, ?2), json_type(?1, ?3), json_type(?1, ?4)";
    let (kind, tag, pre, draft): (String, String, String, String) =
        c.query_row(sql, [json, T[0], T[1], T[2]], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).ok()?;
    let flag = |s: String| match s.as_str() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    };
    if kind != "text" {
        return None;
    }
    Some((tag, flag(pre)?, flag(draft)?))
}

fn has_sqlite_header(path: &Path) -> Result<bool> {
    use std::io::Read;
    let mut buf = [0u8; 16];
    let mut f = std::fs::File::open(path)?;
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n == 16 && &buf == b"SQLite format 3\0")
}

/// Moves a damaged file to `<name>.corrupt-<UTC ms>.db` (together with its WAL and SHM files). Returns the new name.
fn quarantine(path: &Path) -> Result<PathBuf> {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("takt");
    let mut moved = path.with_file_name(format!("{}.corrupt-{}.db", stem, wall_now_ms()));
    let mut n = 1;
    while moved.exists() {
        moved = path.with_file_name(format!("{}.corrupt-{}-{}.db", stem, wall_now_ms(), n));
        n += 1;
    }
    std::fs::rename(path, &moved)?;
    for suffix in ["-wal", "-shm"] {
        let side = path_with_suffix(path, suffix);
        if side.exists() {
            let _ = std::fs::rename(&side, path_with_suffix(&moved, suffix));
        }
    }
    Ok(moved)
}
