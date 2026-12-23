# 앱 코드 (Rust 작업공간)

Windows용 집중 타이머의 코드다. 설계와 검증 기록: [코어](05-stage3-core.md) · [화면](06-stage4-ui.md) · [키보드·소리·테마](07-stage5-keyboard-sound-theme.md) · [디자인](08-visual-design.md) · [플로팅·명령어·색·자동 실행](09-stage6-float-palette-color-autostart.md) · [설치·최종 검증](10-stage7-install-verify.md) · [언어와 이름](11-languages.md) · [Discord 상태 표시](12-discord-presence.md) · [새 버전 알림](13-update-notice.md) · [이름 바꾸기와 이어받기](14-rename.md) · [키보드만으로 쓰기](15-keyboard-only.md). 결정 번호(D-xx, P-xx)는 [결정 목록](decisions.md)에 있다.

| 크레이트 | 내용 |
|---|---|
| `crates/core` | 순수 규칙(상태 기계, 순환 카운터, 완료 판정)과 화면 언어(`lang.rs`)와 번역 표(`lang/`), 앱 이름. 의존성 없음 |
| `crates/store` | SQLite 저장(스키마 v1, 마이그레이션, 완료 트랜잭션, 백업, 손상 격리) |
| `crates/platform` | Windows: 시스템 언어, 시계, 절전·종료 통지 → Action, 날짜·현지 시각, 데이터 폴더, 단일 실행, 알림음·단추 클릭음 합성·재생, 시스템 테마·다크 제목 표시줄·제목 표시줄 모드 색, 플로팅 창 성질·자리(`floating.rs`), 자동 실행(`autostart.rs`), Discord 활동 상태(`discord.rs`), 새 버전 확인에 쓰는 HTTPS 요청(`https.rs`) |
| `crates/service` | 타이머 서비스(core + store). 화면이 쓰는 유일한 입구 |
| `crates/app` | 실행 파일 `fermatock.exe`: Slint 화면(`ui/`, 색·움직임 길이는 `ui/theme.slint`)과 트레이. 화면과 무관한 동작 로직은 `src/controller.rs`, 키맵 표 `src/keymap.rs`, 화면 설정 `src/prefs.rs`, 플로팅 자리 `src/float.rs`, 명령어 `src/command.rs`, 색 `src/colors.rs`, 모드 색을 창과 제목 표시줄에 함께 칠하기 `src/fade.rs`·`src/paint.rs`, Discord에 보일 내용과 앱 ID `src/presence.rs`, 새 버전 알림 `src/update.rs`, 이름이 바뀌기 전의 기록 이어받기 `src/import.rs` |
| `installer/` | 설치 프로그램 스크립트 `setup.iss`(Inno Setup 6), 함께 설치되는 사용 설명 `guide.<언어>.html`, 중국어 설치 문구 `lang/`, 외부 라이브러리 라이선스 `licenses.txt`(만든 것: `tools/licenses.py`) |
| `crates/cli` | 개발용 명령줄 실행기 `takt-cli`(알림음 후보·단추 클릭음 WAV: `takt-cli sounds --out <폴더>`) |

## 자주 쓰는 명령 (PowerShell, 저장소 폴더에서)

```
cargo test                                   # 전체 테스트 265개
cargo build --release                        # target\release\fermatock.exe (약 14 MiB, 처음 빌드 5분 안팎)
py -3 tools\release.py                       # 배포용: 같은 빌드에 PC 경로를 지우고 남은 것이 없는지 검사
.\target\release\fermatock.exe                    # 실제 앱(데이터 %APPDATA%\<APP_ID>)
.\target\release\fermatock.exe --data $env:TEMP\takt-try --demo   # 시험용 폴더 + 예시 할 일·기록
.\target\release\fermatock.exe --cmd quit         # 떠 있는 앱 끝내기(트레이 메뉴 "종료"와 같음). show/hide/toggle/float/about도 됨
py -3 tools\test_system.py <fermatock.exe> tools\results\systest.json      # 창 메시지만 쓰는 시스템 시험(입력 장치 안 씀)
py -3 tools\perf.py <fermatock.exe> tools\results\perf.json 120        # 성능(기동·메모리·유휴 CPU)
py -3 tools\test_mouse.py <fermatock.exe> tools\results\ui.json <그림 폴더>  # 마우스만 시험(실제 마우스를 쓴다. 입력이 30초 이상 없을 때만 시작)
py -3 tools\test_keyboard.py <fermatock.exe> tools\results\keytest.json   # 키보드만 시험: 화면마다 마우스 없이 일을 끝까지(앱 창에 키 메시지만, 입력 장치 안 씀)
py -3 tools\shots_keys.py <fermatock.exe> <그림 폴더>                  # 키보드 커서와 포커스가 보이는지(라이트·다크·세 모드 색)
py -3 tools\test_accessibility.py <fermatock.exe> tools\results\a11y.json         # 화면 낭독기가 읽는 이름·역할(UI Automation) 점검
py -3 tools\shots_themes.py <fermatock.exe> <그림 폴더>                      # 5단계 화면 그림(라이트·다크·도움말·설정)
py -3 tools\shots_modes.py <fermatock.exe> <그림 폴더>                 # 디자인 그림(라이트·다크 × 세 모드, 기록·설정·도움말)
py -3 tools\shots_lang.py <fermatock.exe> <그림 폴더>                  # 언어별 화면 그림(가장 좁은 창, 섞인 글자. --scale로 배율)
py -3 tools\test_language.py <fermatock.exe> <결과.json> <그림 폴더>        # 켜 둔 채로 언어 바꾸기, 다시 켜기(키 메시지만)
py -3 tools\test_ime.py <fermatock.exe> <결과.json> <그림 폴더>         # 한국어·일본어·중국어 입력기(실제 키보드, PC를 90초 안 쓸 때만 시작)
py -3 tools\shots_installer.py <ISCC.exe> <fermatock.exe> <그림 폴더> [방식] [언어]   # 설치·제거 화면을 언어·배율마다 찍고 잘림·겹침을 검사한다(보이지 않는 데스크톱, 시험용 이름·폴더). setup.iss나 Inno Setup을 바꾸면 돌린다
py -3 tools\test_motion.py <fermatock.exe> <그림 폴더> [결과.json]          # 움직임 확인(창을 잇달아 찍음, 키 메시지만)
py -3 tools\test_color_sync.py <fermatock.exe> <결과.json>                  # 모드를 바꿀 때 본문과 제목 표시줄 색을 화면에 나온 장면마다 견준다
py -3 tools\test_floating.py <fermatock.exe> tools\results\floattest.json  # 6단계 시험(플로팅·팔레트·색·자동 실행, 시험용 레지스트리 키)
py -3 tools\perf_floating.py <새 fermatock.exe> <옛 fermatock.exe> <결과.json> 60   # 플로팅 켬·끔 성능을 옛 실행 파일과 함께 비교
py -3 tools\shots_float.py <fermatock.exe> <그림 폴더>                 # 6단계 그림(플로팅·팔레트·색)
py -3 tools\test_about_recovery.py <fermatock.exe> <결과.json>                 # 7단계: 정보 화면, 설치용 인자, 강제 종료 복원
py -3 tools\test_mouse_messages.py <fermatock.exe> <결과.json> <그림 폴더>           # 마우스만으로 한 바퀴(앱 창에 마우스 메시지만, 실제 마우스 안 씀)
py -3 tools\test_network.py <fermatock.exe> <결과.json> <초>              # 네트워크 접속이 0인지 관찰(다른 시험과 함께 돌린다). 끝에 주소를 주면 그곳에만 접속하는지
cargo build --release -p takt-app --features update-test --target-dir target\update-test   # 새 버전 알림 시험용(배포 금지)
py -3 tools\test_update.py target\update-test\release\fermatock.exe <결과.json> [그림 폴더]   # 새 버전 알림(가짜 GitHub에만 묻는다)
py -3 tools\perf_cold_start.py <fermatock.exe> <결과.json>                      # 캐시를 비운 첫 실행, 트레이에서 깨어나는 횟수
py -3 tools\test_discord.py <fermatock.exe> <결과.json> 60              # Discord 상태 표시(가짜 Discord에만 보냄, 60은 성능을 잴 초)
py -3 tools\soak.py start <fermatock.exe> <폴더> 8                    # 8시간 연속 실행(report·stop으로 보고 끝내기). 밤에는 tools\soak-night.cmd
py -3 tools\licenses.py installer\licenses.txt                   # 크레이트를 바꾸면 라이선스 목록을 다시 만든다
py -3 tools\set_name.py <새 이름> [--repo <주인/저장소>]         # 앱 이름(과 저장소 주소)을 한 번에 바꾼다
ISCC.exe installer\setup.iss                                      # 설치 파일 → dist\<앱 이름>-Setup-<버전>.exe
py -3 tools\test_install.py <ISCC.exe> <fermatock.exe> <결과.json>      # 설치·다시 설치·제거 시험(별도 앱 ID·폴더·데이터)
py -3 tools\test_rename.py <옛 이름의 실행 파일> <fermatock.exe> <결과.json> [<ISCC.exe> <옛 설치 스크립트>]   # 이름이 바뀔 때 기록·자동 실행·설치판 이어받기(가짜 APPDATA)
```

- 빌드는 크레이트를 한 번 받아 두면 `--offline`으로도 된다. 외부 크레이트(직접): `rusqlite =0.44.0`, `slint =1.19.1`, `slint-build =1.19.1`, `winresource =0.1.34`. 소리·클릭음·제목 표시줄 색·레지스트리·새 버전 확인(WinHTTP)은 크레이트 없이 Win32 함수를 직접 선언해 쓴다.
- Slint 버전은 고정한다. 한글 조합 유실(#10861) 우회가 불안정 API에 기대므로, 올릴 때마다 한글 입력 시험을 다시 돌린다(D-11). `system-tray` 기능을 빼면 트레이가 오류 없이 사라진다.
- 실행 인자(그림·시연용, 저장 안 함): `--theme light|dark|system`, `--lang ko|en|ja|zh-CN|zh-TW`, `--help-screen`, `--cursor`, `--page 0|1|2|3`, `--palette <글자>`, `--demo`. `--tray`는 창 없이 트레이로 시작. 설치 프로그램용: `--quit-wait`(떠 있는 앱을 정상 종료시키고 기다림), `--forget-autostart`(이 실행 파일의 자동 실행 등록만 지움), `--take-autostart`(옛 이름의 자동 실행 등록을 이 실행 파일로 옮김). 시험용 환경 변수: `TAKT_PROBE=<파일>`(상태 JSON), `TAKT_PROBE_POLL=1`(0.1초마다도 씀, 성능 측정 때는 끈다), `TAKT_SILENT=1`(알림음을 세기만), `TAKT_LANG`(`--lang`과 같음, 시험 도구는 ko로 띄운다), `TAKT_AUTOSTART_KEY=<HKCU 아래 경로>`(자동 실행 시험을 진짜 Run 키 대신 여기에. `--data`만 주면 자동 실행 설정을 숨긴다).
- 시험 도구가 함께 쓰는 프로세스·창·측정 함수는 `tools/winproc.py`에 있다.
- `takt-cli`와 시험 도구는 실제 앱 데이터(`%APPDATA%\<APP_ID>`)를 건드리지 않도록 임시 폴더를 쓴다. 단일 실행은 저장 파일 경로마다 따로라 시험용 실행은 실제 앱과 서로 막지 않는다.
- `.cargo/config.toml`: VC++ 런타임을 실행 파일에 넣고(`crt-static`), 앱 이름(`APP_NAME`), 데이터 폴더 이름(`APP_ID`)과 전에 쓰던 이름(`APP_OLD_IDS`), GitHub 저장소(`APP_REPO`)를 정한다.
- 설치 파일에 넣을 실행 파일은 `tools\release.py`로 만든다. 그냥 빌드하면 사용자 폴더 이름이 든 소스 경로가 실행 파일에 남는다. 중간 파일 폴더(cargo 설정의 `build-dir`)도 스스로 찾아 바꿔 적고, 드라이브 글자로 시작하는 경로가 하나라도 남으면 실패한다.
- 자동 빌드(`.github/workflows`): `windows.yml`은 앱이 바뀔 때마다 clippy·테스트·배포용 빌드를 돌린다. `portability.yml`은 리눅스·맥에서 어디까지 빌드되는지 보는 용도로, 무료 실행 시간을 아끼려고 손으로 실행한다.
