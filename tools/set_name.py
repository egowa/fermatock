"""Renames the app in one step: the name the code reads (.cargo/config.toml), the executable name, the user guide installed
with the app, the README files, and the header of the license list.

    py -3 tools/set_name.py <new name> [--id <data folder name>] [--repo <owner/repository name>] [--root <repository folder>]

- The app and the installer both take their interface text from APP_NAME, so this tool has little to change.
- The data folder (under %APPDATA%) and the name of the autostart entry (APP_ID) change only when --id is given. The current
  name goes to the front of APP_OLD_IDS, and the first start of the new version carries over that folder's data and the
  autostart entry (docs/rename.md).
- The repository that is asked for new versions and whose release page is opened (APP_REPO) changes only when --repo is given
  (docs/update-notice.md).
- Left as they are whatever the app name: crate names (takt-core and so on), the database file name (takt.db), the test
  environment variables (TAKT_*). The documents in docs/ are not rewritten by this tool.
- To fix by hand: how the name is read in the README files, and the README images (the name shows in the title bar; take them
  again with tools/shots_lang.py).
"""
import argparse, re, subprocess, sys
from pathlib import Path

ap = argparse.ArgumentParser()
ap.add_argument("name")
ap.add_argument("--id")
ap.add_argument("--repo")
ap.add_argument("--root", default=Path(__file__).resolve().parents[1])
a = ap.parse_args()
if not re.fullmatch(r"[A-Za-z][A-Za-z0-9]*", a.name) or not re.fullmatch(r"[A-Za-z][A-Za-z0-9]*", a.id or "x"):
    sys.exit("The name may contain only ASCII letters and digits (no spaces). It is also used as a file name and a folder name.")
if a.repo and not re.fullmatch(r"[A-Za-z0-9-]+/[A-Za-z0-9._-]+", a.repo):
    sys.exit("--repo must have the form owner/name.")
root = Path(a.root)
cfg = root / ".cargo/config.toml"
text = cfg.read_text(encoding="utf-8")
old, old_id, past = (re.search(rf'^{k} = "([^"]*)"', text, re.M)[1] for k in ("APP_NAME", "APP_ID", "APP_OLD_IDS"))
new, new_id = a.name, a.id or old_id
past = [i for i in dict.fromkeys([old_id, *filter(None, past.split(","))]) if i.lower() != new_id.lower()]  # most recent name first
text = re.sub(r'^APP_NAME = .*$', f'APP_NAME = "{new}"', text, flags=re.M)
if a.repo:
    text = re.sub(r'^APP_REPO = .*$', f'APP_REPO = "{a.repo}"', text, flags=re.M)
text = re.sub(r'^APP_OLD_IDS = .*$', f'APP_OLD_IDS = "{",".join(past)}"', text, flags=re.M)
cfg.write_text(re.sub(r'^APP_ID = .*$', f'APP_ID = "{new_id}"', text, flags=re.M), encoding="utf-8", newline="\n")

old_exe, new_exe = old.lower(), new.lower()
cargo = root / "crates/app/Cargo.toml"
cargo.write_text(re.sub(rf'^name = "{old_exe}"$', f'name = "{new_exe}"', cargo.read_text(encoding="utf-8"), flags=re.M), encoding="utf-8", newline="\n")


def edit(path, *subs):
    s = path.read_text(encoding="utf-8")
    for pattern, to in subs:
        s = re.sub(pattern, lambda _: to, s)
    path.write_text(s, encoding="utf-8", newline="\n")


exe = (rf"(?<![A-Za-z]){old_exe}\.exe(?![A-Za-z])", f"{new_exe}.exe")  # \b does not match when a Korean particle follows, as in "takt.exe를"
data = (rf"%APPDATA%\\{old_id}\b", "%APPDATA%\\\0")  # keeps the place of the data folder while the name is replaced
for f in [*root.glob("installer/guide.*.html"), *root.glob("README*.md")]:
    edit(root / f, data, exe, (rf"\b{old}(?![A-Za-z])", new), ("\0", new_id))
tracked = subprocess.run(["git", "ls-files"], cwd=root, capture_output=True, text=True, check=True).stdout.split()
for f in tracked:
    p = root / f
    if p.suffix in (".py", ".cmd", ".ps1", ".iss", ".rs", ".yml", ".toml", ".md") and p.name != "set_name.py" and p.is_file():
        raw = p.read_bytes()  # some .cmd files are not UTF-8, so the replacement is done on bytes
        changed = re.sub(exe[0].encode(), exe[1].encode(), raw)
        if changed != raw:
            p.write_bytes(changed)
lic = root / "installer/licenses.txt"
s = lic.read_bytes().decode("utf-8")
head, rest = s[:400], s[400:]
lic.write_bytes((re.sub(rf"\b{old}(?=[ 에])", new, head) + rest).encode("utf-8"))
print(f"{old} → {new} (executable {new_exe}.exe, data folder name {new_id}). Now verify with cargo test and a release build.")
print("Fix how the name is read and the images in the README files by hand.")
print("If the repository was renamed too, set APP_REPO with --repo. "
      "If a new repository is created on GitHub under the old name, old versions can no longer announce new ones.")
print("The app does not send the name shown in Discord. "
      "Change the application name registered in the Discord Developer Portal yourself (the application ID stays the same).")
