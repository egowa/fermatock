//! 스키마와 마이그레이션. 버전은 SQLite `user_version`에 둔다(03 문서 1.3절).
//!
//! 규칙: 이미 배포한 마이그레이션 문자열은 고치지 않는다. 바꿀 것이 있으면 뒤에 새 항목을 더한다.
//! 각 항목은 한 트랜잭션으로 적용되고, 실패하면 그 항목 전체가 되돌려진다.

/// v1.
///
/// - 시각은 모두 UTC 유닉스 ms 정수(`*_utc`). 표시할 때 현지 시각으로 바꾼다.
/// - 길이는 ms 정수. 사용자 설정은 분 단위지만 개발용 실행기가 초 단위 세션을 쓴다.
/// - 할 일과 기록의 삭제는 `deleted_at_utc`로 표시만 해 두었다가(실행 취소 기간) 정리한다.
/// - 집계(할 일별 횟수·시간)는 따로 저장하지 않고 `focus_records`에서 계산한다(P-06).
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

/// 적용할 마이그레이션 목록. n번째(0부터) 항목을 적용하면 `user_version`이 n+1이 된다.
pub const MIGRATIONS: &[&str] = &[V1];

/// 이 빌드가 아는 최신 스키마 버전.
pub const SCHEMA_VERSION: u32 = MIGRATIONS.len() as u32;
