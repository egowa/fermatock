"""Generates the license list of the third-party libraries that go into the executable (installer/licenses.txt).

Uses no network. Takes the crates linked into fermatock.exe (not the build-only ones) from `cargo tree`, reads the license
texts from the downloaded sources (~/.cargo/registry/src) and groups identical texts. Crates without a license file are named
on the console.

    py -3 tools/licenses.py installer/licenses.txt
"""
import collections, json, re, subprocess, sys, tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parents[1]
TARGET = "x86_64-pc-windows-msvc"
NAME = tomllib.loads((HERE / ".cargo" / "config.toml").read_text(encoding="utf-8"))["env"]["APP_NAME"]


def cargo(*a):
    return subprocess.run(["cargo", *a, "--offline"], cwd=HERE, capture_output=True, check=True).stdout.decode("utf-8")


def main():
    out = Path(sys.argv[1])
    meta = json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", TARGET))
    pk = {(p["name"], p["version"]): p for p in meta["packages"]}
    names = set()
    for line in cargo("tree", "-p", "takt-app", "-e", "normal,no-proc-macro", "--target", TARGET, "--prefix", "none", "--format", "{p}").splitlines():
        m = re.match(r"(\S+) v(\S+)", line)
        if m and pk[(m[1], m[2])]["source"]:  # no source = one of the app's own crates
            names.add((m[1], m[2]))
    texts, missing = collections.OrderedDict(), []
    for key in sorted(names):
        p = pk[key]
        d = Path(p["manifest_path"]).parent
        files = sorted(f for f in d.rglob("*") if f.is_file() and len(f.relative_to(d).parts) <= 2
                       and re.match(r"(licen[sc]e|copying|notice|unlicense|copyright)", f.name, re.I) and f.suffix.lower() not in (".rs", ".toml", ".html"))
        if d.joinpath("LICENSES").is_dir():
            files = sorted(set(files) | {f for f in d.joinpath("LICENSES").iterdir() if f.is_file()})
        if key[0].startswith(("slint", "i-slint")):  # include only the terms that were chosen (Royalty-free 2.0)
            files = [f for f in files if "Royalty-free" in f.name]
        if not files:
            missing.append(key)
        for f in files:
            t = f.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").strip()
            texts.setdefault(re.sub(r"\s+", " ", t), [t, []])[1].append(f"{key[0]} {key[1]}")
    L = [f"Third-party libraries in {NAME} and their licenses", f"{NAME}에 들어 있는 외부 라이브러리와 라이선스", "=" * 60, "",
         "The user interface is made with Slint (https://slint.dev/), used under the Slint Royalty-free Desktop, Mobile,",
         "and Web Applications License 2.0. Data is stored with SQLite (public domain). The sounds and icons are original.",
         "Where a library offers a choice of licenses (\"OR\"), the permissive one (such as MIT, Apache-2.0 or Zlib) is used.", "",
         "화면은 Slint(https://slint.dev/)로 만들었고, Slint Royalty-free Desktop, Mobile, and Web Applications",
         "License 2.0 조건으로 씁니다. 저장에는 SQLite(퍼블릭 도메인)를 씁니다. 알림음과 아이콘은 직접 만든 것입니다.",
         "여러 라이선스 중 고를 수 있는 라이브러리(\"OR\")는 그중 MIT·Apache-2.0·Zlib처럼 너그러운 쪽을 따릅니다.", "",
         f"1. Libraries / 라이브러리 목록 ({len(names)}, crates.io)", "-" * 60]
    for n, v in sorted(names):
        p = pk[(n, v)]
        L.append(f"{n} {v}  |  {p['license'] or 'see license file / 라이선스 파일 참고'}  |  {p['repository'] or 'https://crates.io/crates/' + n}")
    L += ["", "The executable also contains the Rust standard library (MIT OR Apache-2.0, https://www.rust-lang.org/)",
          "and the Microsoft Visual C++ runtime (under the Visual Studio redistribution terms).",
          "이 밖에 Rust 표준 라이브러리(MIT OR Apache-2.0, https://www.rust-lang.org/)와",
          "Microsoft Visual C++ 런타임(Visual Studio 재배포 조건)이 실행 파일 안에 들어 있습니다.", ""]
    if missing:
        L += ["Libraries whose source has no license text (see the license name and repository above):",
              "받은 소스에 라이선스 본문이 따로 없는 라이브러리(위 목록의 라이선스 이름과 저장소를 따름):"]
        L += ["  " + ", ".join(f"{n} {v}" for n, v in missing), ""]
    L += ["2. License texts / 라이선스 본문", "-" * 60]
    for t, who in texts.values():
        L += ["", "#" * 60, "Applies to / 적용: " + ", ".join(sorted(set(who))), "#" * 60, "", t]
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text("\n".join(L) + "\n", encoding="utf-8-sig", newline="\r\n")
    odd = sorted({pk[k]["license"] for k in names if not re.search(r"MIT|Apache-2.0|Zlib|BSD|BSL|Unicode-3.0|Slint", pk[k]["license"] or "")}, key=str)
    print(f"{len(names)} libraries, {len(texts)} license texts, {len(missing)} without text: {[m[0] for m in missing]}\nLicenses to review: {odd}\n{out} {out.stat().st_size // 1024} KB")


if __name__ == "__main__":
    main()
