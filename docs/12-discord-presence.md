# Discord 활동 상태 표시

함께 공부하는 사람이 Discord에서 지금 집중 중인지, 언제 쉬는지 볼 수 있게 한다. 설정에서 켤 때만 동작하고 **기본은 꺼짐**이다. 함께 시작하는 공유 타이머, 서버, 봇은 만들지 않는다.

- 결정: D-25, P-81~P-85([decisions.md](decisions.md)). 새 크레이트 없음.
- 코드: 보내는 내용 `crates/app/src/presence.rs`, 파이프 연결 `crates/platform/src/discord.rs`. 앱 ID는 `presence.rs`의 `DISCORD_APP_ID` 한 곳.
- 이 기능은 네트워크를 쓰지 않는다. 앱이 네트워크에 접속하는 것은 새 버전 확인뿐이다([13](13-update-notice.md)).

## 1. 보내는 것

| 상태 | 첫 줄 | 둘째 줄 | 시간 |
|---|---|---|---|
| 집중 진행 | 집중 중 / Focusing | 4회 중 2회 완료 / 2 of 4 sessions done | 끝나는 시각 → Discord가 남은 시간을 줄여 가며 표시 |
| 짧은 휴식 진행 | 휴식 중 / On a break | 같음 | 〃 |
| 긴 휴식 진행 | 긴 휴식 중 / On a long break | 같음 | 〃 |
| 일시정지 | 집중 일시정지 / Focus paused (휴식 일시정지 / Break paused, 긴 휴식 일시정지 / Long break paused) | 같음 | 보내지 않음 |
| 준비 상태, 종료, 설정 끔 | 지움 | | |

이 밖에 보내는 것은 앱 ID와 Takt의 프로세스 번호다(Discord 규격에 필요). **할 일 이름과 기록은 보내지 않는다.** 둘째 줄의 수는 앱 화면의 순환 표시("2 / 4")와 같은 마친 집중 수다(01 §2.1의 `cycle_count`). 그래서 집중을 끝까지 마쳤을 때만 늘고, 집중을 버리고 휴식으로 넘어가도 그대로다. 간격을 줄여 마친 수가 간격보다 커진 동안만 간격까지로 적는다. 친구에게 보이는 앱 이름은 Discord에 등록한 이름이고 Takt가 보내지 않는다.

```
{"v":1,"client_id":"<앱 ID>"}
{"cmd":"SET_ACTIVITY","nonce":"1","args":{"pid":1234,"activity":{"details":"집중 중","state":"4회 중 2회 완료","timestamps":{"end":1797909900}}}}
{"cmd":"SET_ACTIVITY","nonce":"2","args":{"pid":1234}}                     ← 지우기
```

Discord는 연결에 답하면서 로그인한 계정의 이름 등을 돌려준다. Takt는 읽지 않고 버린다.

글자는 앱 화면의 언어를 따르고, 설정에서 언어를 바꾸면 바로 바뀐다. 설정 화면 문구는 `strings.slint`의 `s-discord`, `s-discord-note`.

## 2. 방법: 로컬 IPC를 직접 쓴다

2026-12-22에 Discord 공식 문서로 확인했다.

| 방법 | 상태 | 판단 |
|---|---|---|
| [RPC over IPC](https://docs.discord.com/developers/topics/rpc)의 `SET_ACTIVITY` | 문서가 유지된다. 폐지 예고 없음. WebSocket 방식에만 "deprecated"가 붙어 있다. 새 프로젝트에는 Social SDK를 권한다 | **채택**. 이름 붙은 파이프 하나와 JSON뿐이라 크레이트가 필요 없다 |
| [Discord Social SDK](https://docs.discord.com/developers/discord-social-sdk/development-guides/setting-rich-presence) | 권장. 로그인 없이 쓰는 방식은 켜져 있는 Discord 앱과 RPC로 통신한다고 설명한다 | 친구·음성·채팅까지 든 C++ 라이브러리를 상태 한 줄 때문에 넣지 않는다. IPC가 막히면 다시 본다 |
| [Game SDK](https://docs.discord.com/developers/developer-tools/game-sdk), [discord-rpc](https://github.com/discord/discord-rpc) | 보관됨 / 폐지됨 | 쓰지 않는다 |

- **문서가 서로 어긋나는 점**: RPC 문서는 모든 명령에 로그인이 필요하다고 적었지만, Social SDK 문서는 Rich Presence를 로그인 없이 쓸 수 있다고 적었다. 여기서는 로그인 없이 보낸다. 실제 Discord에서도 로그인 없이 받아들였다(6절).
- 갱신 제한: 20초에 5번(Game SDK 문서의 `UpdateActivity`). 넘지 않게 앱에서 세고, 밀리면 마지막 상태만 보낸다. 그래서 짧은 사이에 여러 번 누르면 마지막 상태가 20초쯤 늦게 보일 수 있다.
- 시간: 유닉스 초. `end`만 주면 남은 시간이 줄어든다(Social SDK 문서의 `12:34 left`). 보는 사람 PC의 시계로 계산되므로 그 시계가 틀리면 그만큼 어긋난다.
- 이용 조건: Discord Developer Terms of Service와 Developer Policy가 적용된다. 앱을 등록하는 사람이 동의한다. 이 두 글은 자동으로 읽을 수 없어 내용은 직접 확인해야 한다.

## 3. 연결

- `\\.\pipe\discord-ipc-0`~`9`를 차례로 열고 인사(HANDSHAKE)에 답이 오면 상태를 보낸다. 파이프를 연 상대가 사용자 권한을 빌려 쓰지 못하게 연다(`SECURITY_IDENTIFICATION`).
- 켜져 있고 보일 것이 처음 생길 때 스레드 하나를 만든다. 비동기 읽기를 걸어 두고 잠들어 있다가 상태가 바뀌거나 Discord가 말을 걸거나 연결이 끊길 때만 깬다. 끄면 지우고, 연결과 스레드를 없앤다.
- 화면 스레드는 값만 바꿔 놓고 돌아온다. Discord가 멈춰 있어도 기다리지 않는다. 쓰기와 인사에는 3초 한도가 있다.
- Discord가 없으면 15초마다 다시 찾는다. **보일 것이 있을 때만** 찾는다. 앱 ID를 거절당하면 5분 뒤에 다시 한다.

## 4. 틀린 시간이 남지 않게

- 끝나는 시각은 다시 그릴 때마다 "지금 + 남은 시간"으로 새로 계산하고, 보낸 것과 2초 넘게 다르면 다시 보낸다. PC 시각이 바뀌거나 통지 없이 짧게 잠들어도 맞춰진다.
- 절전 통지를 받으면 일시정지를 보내고, 닿을 때까지 0.3초까지만 절전을 붙잡는다.
- 초기화·건너뛰기·완료는 준비 상태가 되어 지워지고, 자동 시작이면 새 세션의 시각으로 바뀐다.
- 종료와 Windows 종료 때는 지운 뒤 끝낸다(0.3초까지). 강제 종료되면 파이프가 닫히고, Discord가 표시를 지우는 것으로 알려져 있다(6절에서 확인).

## 5. 시험

진짜 Discord에는 보내지 않는다. `--data`로 돌리는 실행은 `TAKT_DISCORD_PIPE=<파이프 이름 앞부분>`이 있어야만 기능이 나타난다. `TAKT_DISCORD_APP_ID`로 앱 ID를 바꾸거나 비울 수 있다.

- `crates/platform/tests/discord.rs`: 가짜 Discord로 연결, 늦게 켜짐, 도중에 꺼짐, 답 없음, 읽지 않음, ID 거절, 몰아 보내기 제한, 끊어 온 답, PING, 끄기와 종료.
- `crates/app/tests/presence.rs`: 타이머 상태별 내용, 절전, PC 시각 변경, 할 일 이름이 섞이지 않음, 기본 꺼짐.
- `crates/app/tests/language.rs`: 언어마다의 글자와 길이, 언어를 바꾸면 바로 바뀌는지.
- `tools/discordtest.py`: 실제 `takt.exe`와 가짜 Discord. 성능도 잰다.

2026-12-22 결과(영어 화면과 합친 뒤): 전체 테스트 229개, `discordtest.py` 19개 통과. `discordtest.py`와 키보드·창·설치용 시험을 함께 돌리며 `netcheck.py`로 100초 지켜보는 동안 네트워크 DLL 0, 소켓 0. 기능을 넣으며 실행 파일은 약 54 KB 커졌다(합치기 전에 잰 값).

합치기 전 빌드로, 타이머가 진행 중일 때 60초 동안 함께 잰 값(코어 1개 대비):

| 상태 | 메모리(private) | CPU |
|---|---|---|
| 트레이, 끔 | 4.8 MB | 0.028% |
| 트레이, 가짜 Discord에 연결됨 | 4.7 MB | 0.025% |
| 트레이, Discord 없음(15초마다 찾음) | 5.2 MB | 0.030% |
| 창 열림, 끔 | 11.4 MB | 0.80% |
| 창 열림, Discord 없음 | 11.7 MB | 0.78% |

차이는 잴 때마다 달라지는 폭 안이다.

## 6. 실제 Discord에서 확인한 것

2026-12-22, 로그인된 Windows Discord 앱에 약 4분 동안 집중 → 일시정지 → 다시 집중 → 휴식 → 설정에서 끄기 순서로 한 번 보냈다.

- 로그인이나 추가 허용 없이 모든 요청에 오류 없이 답했다.
- 프로필에 상태가 보이고, 일시정지 때 다른 시간이 대신 보이지 않으며, 끄면 사라지는 것을 눈으로 확인했다.
- 이때 둘째 줄은 "4회 중 3회차"처럼 지금 하는 회차였다. 그 뒤 앱 화면과 같은 마친 수로 바꾸었고, 바꾼 글자는 가짜 Discord로만 확인했다.
- 하지 않은 것: 진행 중 강제 종료, 실제 절전, 긴 휴식.
