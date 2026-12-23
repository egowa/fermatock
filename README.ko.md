# Fermatock

[English](README.md) · 한국어 · [日本語](README.ja.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md)

이름은 어느 언어에서나 Fermatock으로 쓰고, 한국어로는 페르마톡, 일본어로는 フェルマトック이라고 읽습니다.

시작하기 쉽게 만든 Windows용 집중 타이머입니다. 열고 <kbd>Space</kbd>를 누르면 됩니다. 할 일을 먼저 고르지 않아도 됩니다.

<img src="docs/images/ko-tasks.png" width="300" alt="메인 창: 25분 집중 타이머와 아래의 짧은 할 일 목록"> <img src="docs/images/ko-records.png" width="300" alt="기록 화면: 끝낸 집중 세션과 각각의 할 일"> <img src="docs/images/ko-settings.png" width="300" alt="설정 화면: 세션 길이와 자동 시작">

그림에 나온 할 일은 지어낸 것입니다.

## 할 수 있는 일

- **집중, 짧은 휴식, 긴 휴식.** 기본은 25분, 5분, 15분이고 집중을 네 번 하면 긴 휴식입니다. 모두 바꿀 수 있고, −와 +로 이번 세션만 바꿀 수도 있습니다.
- **할 일은 골라도 되고 안 골라도 됩니다.** 할 일을 누르면 그 할 일로 기록하고, 그냥 시작한 세션은 나중에 기록 화면에서 붙일 수 있습니다.
- **끝까지 한 세션만 기록합니다.** 초기화한 세션은 기록하지 않습니다.
- **절전한 시간은 세지 않습니다.** PC가 절전하거나 꺼지면 그 자리에서 일시정지합니다.
- **방해하지 않습니다.** 창을 닫아도 트레이에서 계속 돕니다. 작은 플로팅 타이머를 다른 창 위에 띄워 둘 수도 있습니다. 오른쪽 클릭하면 시작하거나 일시정지할 수 있습니다.
- **원하면 집중하는 동안 알림을 막아 줍니다.** 집중이 가는 동안 Windows 방해 금지를 켜고, 멈추거나 끝나면 되돌립니다. 실험 기능이고 기본은 꺼짐입니다.
- **키보드만으로 쓸 수 있습니다.** 표준 키로 다 되고, 원하면 Vim 방식 키도 켤 수 있습니다.
- **라이트·다크 테마**가 있고, 모드마다 색을 정할 수 있습니다.
- **원하면 Discord에도 보입니다.** 설정에서 켜면 집중 중인지 쉬는 중인지와 남은 시간을 Discord에서 다른 사람이 볼 수 있습니다. 기본은 꺼짐입니다.
- **새 버전을 알려 줍니다.** 설정 옆에 작은 점으로만 알리고, 집중하는 동안에는 새로 띄우지 않습니다. 확인을 끌 수 있습니다.
- **다섯 언어.** 한국어, 영어, 일본어, 중국어 간체와 번체. Windows의 기본 설정 언어를 따르고, 설정에서 고를 수 있습니다.

## 지원하는 OS

Windows 11(64비트)이 필요합니다. Windows 10에는 설치되지 않고, 리눅스와 맥용은 없습니다.

## 설치

[최신 릴리스](https://github.com/egowa/fermatock/releases/latest)에서 `Fermatock-Setup-<버전>.exe`를 내려받아 실행합니다. 지금 계정에만 설치하고 관리자 권한이 필요 없습니다. [직접 빌드](#빌드)해서 쓸 수도 있습니다.

코드 서명이 없어서 이런 경고가 나올 수 있습니다.

- **내려받을 때:** 브라우저가 파일을 막거나 일반적으로 다운로드되지 않는 파일이라고 알릴 수 있습니다. 브라우저의 다운로드 목록에서 파일을 유지하도록 고르세요.
- **실행할 때:** "Windows의 PC 보호" 창이 뜰 수 있습니다. **추가 정보**를 누른 뒤 **실행**을 누르세요.

실행하기 전에 받은 파일이 맞는지 보려면, PowerShell에서 아래 명령을 실행해 나온 값을 릴리스 페이지의 SHA-256과 견주세요. 대문자와 소문자는 구별하지 않아도 됩니다. 값이 다르면 실행하지 마세요.

```
Get-FileHash "$HOME\Downloads\Fermatock-Setup-*.exe"
```

## 단축키

| 동작 | 표준 | Vim |
|---|---|---|
| 시작 · 일시정지 · 재개 | <kbd>Space</kbd> | <kbd>Space</kbd> |
| 초기화 | <kbd>Ctrl</kbd>+<kbd>R</kbd> | <kbd>r</kbd> |
| 모드: 집중 / 짧은 휴식 / 긴 휴식 | <kbd>1</kbd> / <kbd>2</kbd> / <kbd>3</kbd> | <kbd>1</kbd> / <kbd>2</kbd> / <kbd>3</kbd> |
| 영역 옮기기: 할 일 · 미할당 · 전체 기록 | <kbd>←</kbd> / <kbd>→</kbd> | <kbd>h</kbd> / <kbd>l</kbd> |
| 항목 옮기기 | <kbd>↑</kbd> / <kbd>↓</kbd> | <kbd>k</kbd> / <kbd>j</kbd> |
| 고른 항목 실행 · 열기 | <kbd>Enter</kbd> | <kbd>Enter</kbd> |
| 할 일 추가 | <kbd>Ctrl</kbd>+<kbd>N</kbd> | <kbd>o</kbd> |
| 플로팅 타이머 켜기 · 끄기 | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> | <kbd>f</kbd> |
| 명령어 입력(`:timer 5` 등) | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> | <kbd>:</kbd> |
| 모든 키 보기 | <kbd>F1</kbd> | <kbd>?</kbd> |

마우스 없이 모든 화면을 쓸 수 있습니다. 좌우 키로 영역을, 위아래 키로 항목을 옮깁니다. 기록 화면에서 <kbd>Enter</kbd>를 누르면 그 기록을 붙일 할 일을 고르고, 설정에서는 위아래로 항목을 옮기고 좌우로 값을 바꿉니다. 확인 질문은 좌우 키나 <kbd>Tab</kbd>으로 단추를 고르고 <kbd>Enter</kbd>를 누르거나, <kbd>Y</kbd>(버리기)와 <kbd>N</kbd>·<kbd>Esc</kbd>(계속하기)로 답합니다.

Vim 키는 처음에는 꺼져 있고 설정에서 켤 수 있습니다. 표준 키는 언제나 됩니다.

어느 프로그램을 쓰고 있든 타이머를 시작하고 일시정지하는 키도 켤 수 있습니다. 기본은 꺼짐이고, 처음 조합은 <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>Space</kbd>이며 설정에서 바꿀 수 있습니다.

## 저장하는 것

할 일, 기록, 설정은 이 PC의 `%APPDATA%\Fermatock`에만 저장합니다. 계정과 사용 통계 수집이 없고, 모든 기능이 인터넷 없이 됩니다.

인터넷에는 새 버전을 확인할 때만 연결합니다. 하루에 한 번쯤 GitHub에 최신 릴리스 번호를 묻습니다. 앱 이름만 보내고 사용자, PC, 할 일에 관한 것은 보내지 않지만, 다른 웹사이트처럼 GitHub에 IP 주소가 보입니다. 새 버전이 있으면 설정 옆에 작은 점이 생기고, 내려받기와 설치는 직접 합니다. 설정에서 확인을 끄면 인터넷에 전혀 연결하지 않습니다.

Discord 상태 표시를 켜면 집중·휴식 상태, 마친 집중 수, 끝나는 시각을 이 PC의 Discord 앱에 건네고, Discord가 내 활동을 볼 수 있는 사람에게 보여 줍니다. 할 일 이름과 기록은 보내지 않습니다.

- `takt.db`는 모든 내용이 든 SQLite 파일이고(예전 앱 이름을 그대로 쓴 파일 이름입니다), `backups`에는 최근 3일의 사본이 있습니다.
- 다른 PC로 옮기려면 앱을 끝낸 뒤 이 폴더를 복사하세요.
- 앱을 제거해도 이 폴더는 남습니다. 필요 없으면 직접 지우세요.

## 빌드

Rust(MSVC)와 Visual Studio Build Tools의 C++ 구성 요소가 필요합니다.

```
cargo test
cargo build --release
```

결과는 `target\release\fermatock.exe`입니다. 설치 파일은 [Inno Setup 6](https://jrsoftware.org/isinfo.php)을 설치하고 `ISCC.exe installer\setup.iss`를 실행하면 만들어집니다.

Rust와 [Slint](https://slint.dev/)로 만들었습니다. 빌드, 시험, 번역 방법은 [CONTRIBUTING.md](CONTRIBUTING.md)에, 코드 구조는 [docs/architecture.md](docs/architecture.md)에 있습니다(영어).

## 라이선스

[MIT](LICENSE)입니다. 앱이 쓰는 라이브러리에는 각자의 라이선스가 있고, [`installer/licenses.txt`](installer/licenses.txt)에 모아 두었습니다.

화면은 Slint의 [무료 사용 조건](https://slint.dev/legal/royalty-free/)으로 쓰며, 이 조건은 Slint로 만들었다는 표시를 요구합니다. 앱을 고쳐서 내는 사람도 정보 화면의 Slint 표시를 그대로 두어야 합니다.
