# Takt

Windows용 집중 타이머. 할 일을 고르지 않아도 바로 시작할 수 있고, 기록은 이 PC에만 저장하며 인터넷에 연결하지 않는다.
Rust와 [Slint](https://slint.dev/)로 만들었다. 지금은 Windows 11만 지원한다.

| 폴더 | 내용 |
|---|---|
| [`app/`](app/README.md) | 앱 코드(Rust 작업공간), 설치 스크립트, 시험 도구 |
| `docs/` | 기획([PRD](docs/PRD.md)), 동작 규칙과 설계·검증 문서, [결정 목록](docs/decisions.md) |

## 빌드 (Windows)

Rust(MSVC)와 Visual Studio Build Tools의 C++ 구성 요소가 필요하다.

```
cd app
cargo test
cargo build --release
```
