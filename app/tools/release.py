"""배포용 fermatock.exe를 만들고, 실행 파일에 빌드한 PC의 경로가 남지 않았는지 확인한다.

그냥 `cargo build --release`로 만들면 오류 위치 표시용 소스 경로(사용자 폴더 이름 포함)가 실행 파일에 들어간다.
경로는 PC마다 달라 설정 파일에 적을 수 없으므로 여기서 계산해 rustc에 넘긴다.
Cargo의 trim-paths가 안정판에 들어오면 이 스크립트 대신 Cargo.toml 설정으로 바꾼다.

사용: py -3 tools/release.py [cargo build에 더 넘길 인자]
"""
import json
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
    # 중간 파일 폴더는 cargo 설정(build-dir)으로 다른 드라이브에 둘 수 있다. 빌드가 만든 소스(out/main.rs)의 경로가 여기서 나온다.
    meta = json.loads(subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps"],
        cwd=APP, check=True, stdout=subprocess.PIPE).stdout)
    target_dir = Path(meta["target_directory"])
    build_dir = Path(meta.get("build_directory") or target_dir)
    # 여럿이 맞으면 rustc는 마지막 것을 쓴다. 중간 파일 폴더가 APP 안에 있을 수 있어 뒤에 둔다.
    remaps = [(cargo_home, "cargo"), (APP, "takt"), (build_dir, "build")]
    flags = ", ".join(f"'--remap-path-prefix={src}={dst}'" for src, dst in remaps)
    subprocess.run(
        ["cargo", "build", "--release", "--locked", "-p", "takt-app",
         "--config", f"target.{TARGET}.rustflags=[{flags}]", *sys.argv[1:]],
        cwd=APP, check=True)

    exe = target_dir / "release" / "fermatock.exe"
    found = local_paths(exe.read_bytes(), [cargo_home, APP, build_dir, Path.home()])
    if found:
        print("\n".join(found[:20]))
        sys.exit(f"실행 파일에 이 PC의 경로가 {len(found)}개 남아 있다: {exe}")
    if b"TAKT_UPDATE_" in exe.read_bytes():
        sys.exit("새 버전 확인을 다른 서버로 돌리는 시험용 기능(update-test)이 들어 있다")
    print(f"확인: 이 PC의 경로 없음, {exe} ({exe.stat().st_size:,} 바이트)")


def local_paths(data, roots):
    """드라이브 글자로 시작하는 모든 경로와 roots를, UTF-8과 UTF-16 두 표기로 찾는다. 빗금 방향과 대소문자는 가리지 않는다.

    첫 폴더 이름이 한글이면 앞의 방법으로는 찾지 못하므로 roots도 따로 본다.
    """
    found = []
    # 빗금 뒤로 글자가 셋 이상 이어지는 것. "https://"의 "s:/"와, 어느 PC에나 있는 Windows 폴더("C:\\Windo"까지만 남기도 한다)는 뺀다.
    drive = r"[a-z]:(?:\\|/(?!/))(?!windo)[ -~]{3,150}"
    for text in (data.decode("latin-1"), data.decode("utf-16-le", "replace"), data[1:].decode("utf-16-le", "replace")):
        found += [m.group() for m in re.finditer(drive, text, re.IGNORECASE)]
    for enc in ("utf-8", "utf-16-le"):
        slash = b"(?:" + b"|".join(re.escape(s.encode(enc)) for s in ("\\", "/")) + b")"
        for root in {str(r) for r in roots}:
            pat = slash.join(re.escape(part.encode(enc)) for part in re.split(r"[\\/]", root))
            for m in re.finditer(pat, data, re.IGNORECASE):
                found.append(data[m.start():m.start() + 160].decode(enc, "replace").split("\0")[0])
    return found


if __name__ == "__main__":
    main()
