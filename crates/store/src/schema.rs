//! Schema and migrations. The version is kept in SQLite's `user_version`.
//!
//! Rule: a migration string that has been released is never edited. To change something, add a new entry at the end.
//! Each entry is applied in one transaction; if it fails, the whole entry is rolled back.

/// v1.
///
/// - Every time is an integer of UTC Unix ms (`*_utc`). It is converted to local time for display.
/// - Lengths are integers in ms. User settings are in minutes, but the development runner uses sessions in seconds.
/// - Deleting a task or a record only marks it with `deleted_at_utc` (the undo period); it is purged later.
/// - Totals (count and time per task) are not stored separately but computed from `focus_records` (P-06).
pub const V1: &str = r#"
CREATE TABLE settings(
  key   TEXT PRIMARY KEY NOT NULL,
  value TEXT NOT NULL
) WITHOUT ROWID;

CREATE TABLE tasks(
  id             INTEGER PRIMARY KEY,
  title          TEXT    NOT NULL CHECK(length(trim(title)) > 0),
  done           INTEGER NOT NULL DEFAULT 0 CHECK(done IN (0, 1)),
  position       INTEGER NOT NULL,
  estimate       INTEGER CHECK(estimate IS NULL OR estimate BETWEEN 1 AND 99),
  created_at_utc INTEGER NOT NULL,
  done_at_utc    INTEGER,
  deleted_at_utc INTEGER
);
CREATE INDEX tasks_position ON tasks(position);

CREATE TABLE focus_records(
  id               INTEGER PRIMARY KEY,
  session_id       TEXT    NOT NULL UNIQUE,
  task_id          INTEGER REFERENCES tasks(id) ON DELETE SET NULL,
  duration_ms      INTEGER NOT NULL CHECK(duration_ms > 0),
  completed_at_utc INTEGER NOT NULL,
  deleted_at_utc   INTEGER
);
CREATE INDEX focus_records_task ON focus_records(task_id);
CREATE INDEX focus_records_completed ON focus_records(completed_at_utc);

CREATE TABLE timer_state(
  id                          INTEGER PRIMARY KEY CHECK(id = 1),
  mode                        TEXT    NOT NULL CHECK(mode IN ('focus', 'short_break', 'long_break')),
  status                      TEXT    NOT NULL CHECK(status IN ('ready', 'running', 'paused')),
  session_id                  TEXT,
  target_ms                   INTEGER NOT NULL CHECK(target_ms > 0),
  remaining_ms                INTEGER NOT NULL CHECK(remaining_ms >= 0),
  override_ms                 INTEGER CHECK(override_ms IS NULL OR override_ms > 0),
  cycle_count                 INTEGER NOT NULL CHECK(cycle_count >= 0),
  last_focus_completed_at_utc INTEGER,
  selected_task_id            INTEGER,
  last_completed              TEXT CHECK(last_completed IS NULL OR last_completed IN ('focus', 'short_break', 'long_break')),
  checkpoint_at_utc           INTEGER NOT NULL,
  CHECK(status = 'ready' OR session_id IS NOT NULL)
);
"#;

/// The list of migrations to apply. Applying the n-th entry (from 0) sets `user_version` to n+1.
pub const MIGRATIONS: &[&str] = &[V1];

/// The latest schema version this build knows.
pub const SCHEMA_VERSION: u32 = MIGRATIONS.len() as u32;
