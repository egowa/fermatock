"""배포용 fermatock.exe를 만들고, 실행 파일에 빌드한 PC의 경로가 남지 않았는지 확인한다.

그냥 `cargo build --release`로 만들면 오류 위치 표시용 소스 경로(사용자 폴더 이름 포함)가 실행 파일에 들어간다.
경로는 PC마다 달라 설정 파일에 적을 수 없으므로 여기서 계산해 rustc에 넘긴다.
Cargo의 trim-paths가 안정판에 들어오면 이 스크립트 대신 Cargo.toml 설정으로 바꾼다.

사용: py -3 tools/release.py [cargo build에 더 넘길 인자]
"""
import os
import re
import subprocess
import sys
from pathlib import Path

APP = Path(__file__).resolve().parent.parent
TARGET = "x86_64-pc-windows-msvc"


def main():
    cargo_home = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo").resolve()
    # 환경 변수 RUSTFLAGS는 .cargo/config.toml의 crt-static을 덮어쓴다. --config로 주면 두 목록이 합쳐진다.
    if os.environ.get("RUSTFLAGS") or os.environ.get("CARGO_ENCODED_RUSTFLAGS"):
        sys.exit("RUSTFLAGS가 있으면 crt-static과 경로 바꾸기가 빠진다. 지우고 다시 실행한다.")
    remaps = [(cargo_home, "cargo"), (APP, "takt")]
    flags = ", ".join(f"'--remap-path-prefix={src}={dst}'" for src, dst in remaps)
    subprocess.run(
        ["cargo", "build", "--release", "--locked", "-p", "takt-app",
         "--config", f"target.{TARGET}.rustflags=[{flags}]", *sys.argv[1:]],
        cwd=APP, check=True)

    target_dir = Path(os.environ.get("CARGO_TARGET_DIR") or APP / "target")
    exe = APP / target_dir / "release" / "fermatock.exe"
    found = local_paths(exe.read_bytes(), [cargo_home, APP, Path.home()])
    if found:
        print("\n".join(found[:20]))
        sys.exit(f"실행 파일에 이 PC의 경로가 {len(found)}개 남아 있다: {exe}")
    if b"TAKT_UPDATE_" in exe.read_bytes():
        sys.exit("새 버전 확인을 다른 서버로 돌리는 시험용 기능(update-test)이 들어 있다")
    print(f"확인: 이 PC의 경로 없음, {exe} ({exe.stat().st_size:,} 바이트)")


def local_paths(data, roots):
    """UTF-8과 UTF-16 두 표기로, 빗금 방향과 대소문자를 가리지 않고 찾는다."""
    found = []
    for enc in ("utf-8", "utf-16-le"):
        slash = b"(?:" + b"|".join(re.escape(s.encode(enc)) for s in ("\\", "/")) + b")"
        for root in {str(r) for r in roots}:
            pat = slash.join(re.escape(part.encode(enc)) for part in re.split(r"[\\/]", root))
            for m in re.finditer(pat, data, re.IGNORECASE):
                found.append(data[m.start():m.start() + 160].decode(enc, "replace").split("\0")[0])
    return found


if __name__ == "__main__":
    main()
