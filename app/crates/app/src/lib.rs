//! 앱의 화면과 무관한 부분. 실행 파일(`src/main.rs`)이 Slint 화면을 여기에 연결한다.
//!
//! - [`controller`]: 화면 동작 로직(타이머 화면, 할 일, 기록, 설정, 확인·실행 취소·안내, 키보드 커서).
//! - [`keymap`]: 표준 키·Vim 키 표와 키 처리(5단계). 키 도움말 화면도 이 표에서 만든다.
//! - [`prefs`]: 화면 설정(테마, Vim, 닫기 동작, 알림음, 단추 클릭음).
//! - [`float`]: 플로팅 타이머 창의 자리 계산(6-1). [`command`]: 명령어 팔레트 해석(6-2). [`colors`]: 모드 색·사용자 정의 색(6-3).
//! - [`fade`]: 모드를 바꿀 때 섞이는 색.
//! - [`import`]: 앱 이름이 바뀌기 전의 기록 이어받기.
//! - [`presence`]: Discord 활동 상태로 보낼 내용.
//! - [`update`]: 새 버전 알림.
//! - [`text`]: 값이 들어가는 화면 문구(D-07). 고정 문구는 `ui/strings.slint`.

pub mod colors;
pub mod command;
pub mod controller;
pub mod fade;
pub mod float;
pub mod import;
pub mod keymap;
pub mod prefs;
pub mod presence;
pub mod text;
pub mod update;

pub use controller::{ClickRequest, CloseOutcome, Cmd, Controller, KeyOutcome, Page, SoundRequest, View};
