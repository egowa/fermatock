"""앱 이름을 한 번에 바꾼다: 코드가 읽는 이름(.cargo/config.toml), 실행 파일 이름, 설치 때 넣는 설명, 소개 글, 라이선스 목록 머리말.

    py -3 tools/set_name.py <새 이름> [--id <데이터 폴더 이름>] [--repo <주인/저장소 이름>] [--root <저장소 폴더>]

- 앱과 설치 프로그램의 화면은 모두 APP_NAME을 읽으므로 이 도구가 고칠 것은 적다.
- 데이터 폴더(%APPDATA% 아래)와 자동 실행 등록 이름(APP_ID)은 --id를 줄 때만 바꾼다. 지금 이름은 APP_OLD_IDS 맨 앞에 들어가고,
  새 버전을 처음 켤 때 그 폴더의 기록과 자동 실행 등록을 이어받는다(docs/14-rename.md).
- 새 버전을 묻고 릴리스 페이지를 여는 저장소 주소(APP_REPO)는 --repo를 줄 때만 바꾼다(docs/13-update-notice.md 5절).
- 앱 이름과 상관없이 그대로 두는 것: 크레이트 이름(takt-core 등), 저장 파일 이름(takt.db), 시험용 환경 변수(TAKT_*), docs/의 지난 기록.
- 손으로 고칠 것: 소개 글의 읽는 법, 소개 글 그림(제목 표시줄에 이름이 보인다. tools/shots_lang.py로 다시 찍는다).
"""
import argparse, re, subprocess, sys
from pathlib import Path

ap = argparse.ArgumentParser()
ap.add_argument("name")
ap.add_argument("--id")
ap.add_argument("--repo")
ap.add_argument("--root", default=Path(__file__).resolve().parents[2])
a = ap.parse_args()
if not re.fullmatch(r"[A-Za-z][A-Za-z0-9]*", a.name) or not re.fullmatch(r"[A-Za-z][A-Za-z0-9]*", a.id or "x"):
    sys.exit("이름은 영문자와 숫자만(띄어쓰기 없이). 파일 이름과 폴더 이름으로도 쓴다.")
if a.repo and not re.fullmatch(r"[A-Za-z0-9-]+/[A-Za-z0-9._-]+", a.repo):
    sys.exit("--repo는 주인/이름 꼴로.")
root = Path(a.root)
cfg = root / "app/.cargo/config.toml"
text = cfg.read_text(encoding="utf-8")
old, old_id, past = (re.search(rf'^{k} = "([^"]*)"', text, re.M)[1] for k in ("APP_NAME", "APP_ID", "APP_OLD_IDS"))
new, new_id = a.name, a.id or old_id
past = [i for i in dict.fromkeys([old_id, *filter(None, past.split(","))]) if i.lower() != new_id.lower()]  # 최근 이름부터
text = re.sub(r'^APP_NAME = .*$', f'APP_NAME = "{new}"', text, flags=re.M)
if a.repo:
    text = re.sub(r'^APP_REPO = .*$', f'APP_REPO = "{a.repo}"', text, flags=re.M)
text = re.sub(r'^APP_OLD_IDS = .*$', f'APP_OLD_IDS = "{",".join(past)}"', text, flags=re.M)
cfg.write_text(re.sub(r'^APP_ID = .*$', f'APP_ID = "{new_id}"', text, flags=re.M), encoding="utf-8", newline="\n")

old_exe, new_exe = old.lower(), new.lower()
cargo = root / "app/crates/app/Cargo.toml"
cargo.write_text(re.sub(rf'^name = "{old_exe}"$', f'name = "{new_exe}"', cargo.read_text(encoding="utf-8"), flags=re.M), encoding="utf-8", newline="\n")


def edit(path, *subs):
    s = path.read_text(encoding="utf-8")
    for pattern, to in subs:
        s = re.sub(pattern, lambda _: to, s)
    path.write_text(s, encoding="utf-8", newline="\n")


exe = (rf"(?<![A-Za-z]){old_exe}\.exe(?![A-Za-z])", f"{new_exe}.exe")  # \b는 "takt.exe를"처럼 조사가 붙으면 안 맞는다
data = (rf"%APPDATA%\\{old_id}\b", "%APPDATA%\\\0")  # 이름을 바꾸는 동안 데이터 폴더 자리를 지켜 둔다
for f in [*root.glob("app/installer/guide.*.html"), *root.glob("README*.md")]:
    edit(root / f, data, exe, (rf"\b{old}(?![A-Za-z])", new), ("\0", new_id))
tracked = subprocess.run(["git", "ls-files", "app", ".github"], cwd=root, capture_output=True, text=True, check=True).stdout.split()
for f in tracked:
    p = root / f
    if p.suffix in (".py", ".cmd", ".ps1", ".iss", ".rs", ".yml", ".toml", ".md") and p.name != "set_name.py" and p.is_file():
        raw = p.read_bytes()  # .cmd에는 UTF-8이 아닌 파일도 있어 바이트로 바꾼다
        changed = re.sub(exe[0].encode(), exe[1].encode(), raw)
        if changed != raw:
            p.write_bytes(changed)
lic = root / "app/installer/licenses.txt"
s = lic.read_bytes().decode("utf-8")
head, rest = s[:400], s[400:]
lic.write_bytes((re.sub(rf"\b{old}(?=[ 에])", new, head) + rest).encode("utf-8"))
print(f"{old} → {new} (실행 파일 {new_exe}.exe, 데이터 폴더 이름 {new_id}). 이어서 cargo test와 배포용 빌드로 확인하세요.")
print("소개 글의 읽는 법과 그림은 손으로 고치세요.")
print("저장소 이름도 바꿨다면 --repo로 APP_REPO를 맞추세요. GitHub에서 옛 이름으로 새 저장소를 만들면 옛 버전이 새 버전을 알리지 못합니다.")
print("Discord에 보이는 이름은 앱이 보내지 않습니다. Discord 개발자 페이지에 등록한 앱 이름을 직접 바꾸세요(앱 ID는 그대로).")
