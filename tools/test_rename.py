"""Checks with the real executables that the user's data carries over when the app is renamed (docs/rename.md).
Each of the two runs takes about a minute, and they can run at the same time.

    py -3 tools/test_rename.py <old-name executable> <new executable> <results.json>                                        # app
    py -3 tools/test_rename.py <old-name executable> <new executable> <results.json> <ISCC.exe> <old installer script.iss>  # installed copy

- Both apps start without --data, but with APPDATA pointing to a temporary folder. The user's real data folder and running
  app have a different name there (the single-instance name is derived from the database file path), so they never meet.
  Autostart is written only to a test registry key.
- The installed-copy test installs the new version over the old installed copy (separate app ID and name; uninstalled at the end).
- The update check runs 3 minutes after startup, so the test ends before it.
"""
import ctypes, hashlib, json, os, shutil, sqlite3, subprocess, sys, tempfile, time, uuid, winreg
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import winproc as wp  # noqa: E402
from test_install import SILENT, UNINST, reg, until  # noqa: E402
from test_system import instance_pipe  # noqa: E402

OLD_ID = wp.env("APP_OLD_IDS").split(",")[0]
KEY = rf"Software\TaktTest-rename-{os.getpid()}"
HKCU = winreg.HKEY_CURRENT_USER
DB = "takt.db"
wp.u32.SendMessageTimeoutW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_size_t, ctypes.c_size_t, ctypes.c_uint, ctypes.c_uint, ctypes.c_void_p]


class Fake:
    """One fake APPDATA folder and the apps started in it."""

    def __init__(self, root, name):
        self.home = root / name
        self.home.mkdir()
        self.old, self.new = self.home / OLD_ID, self.home / wp.APP_ID
        self.started = []
        self.env = dict(os.environ, APPDATA=str(self.home), TAKT_AUTOSTART_KEY=KEY, TAKT_SILENT="1", TAKT_PROBE_POLL="1", TAKT_LANG="ko")

    def start(self, exe, *args):
        probe = self.home / f"probe{len(self.started)}.json"
        p = subprocess.Popen([str(exe), *args], env=dict(self.env, TAKT_PROBE=str(probe)))
        p.probe = lambda cond=lambda d: d["startup_ms"] > 0, secs=20: until(lambda: (lambda d: d if cond(d) else None)(json.loads(probe.read_text(encoding="utf-8"))), secs)
        self.started.append(p)
        return p

    def cmd(self, exe, c):
        subprocess.run([str(exe), "--cmd", c], env=self.env, timeout=30)

    def quit(self, exe):
        return subprocess.run([str(exe), "--quit-wait"], env=self.env, timeout=40).returncode

    def stop(self):
        for p in self.started:
            if p.poll() is None:
                p.kill()
                p.wait(10)


def digest(d):
    return {str(p.relative_to(d)): hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(Path(d).rglob("*")) if p.is_file()} if Path(d).is_dir() else None


def rows(dbfile):
    """Reads copies of the database file and its -wal (the originals are never opened with SQLite)."""
    with tempfile.TemporaryDirectory() as t:
        for s in ("", "-wal"):
            if Path(str(dbfile) + s).exists():
                shutil.copyfile(str(dbfile) + s, Path(t) / (DB + s))
        c = sqlite3.connect(Path(t) / DB)
        try:
            return {"tasks": c.execute("SELECT id, title, done, estimate FROM tasks ORDER BY id").fetchall(),
                    "records": c.execute("SELECT session_id, task_id, duration_ms, completed_at_utc FROM focus_records ORDER BY id").fetchall(),
                    "timer": c.execute("SELECT mode, status, remaining_ms, cycle_count FROM timer_state").fetchone()}
        finally:
            c.close()


def error_text(p, secs=30):
    """The text of the error box the app showed. Closes the box after reading it."""
    box = until(lambda: next((w for w in wp.windows([p.pid]) if w["class"] == "#32770"), None), secs)
    if not box:
        return None
    text = ctypes.create_unicode_buffer(2000)
    label = wp.u32.GetDlgItem(ctypes.c_void_p(box["hwnd"]), 0xFFFF)
    wp.u32.GetWindowTextW(label, text, 2000)
    wp.close_window(box["hwnd"])
    p.wait(10)
    return box["title"] + ": " + text.value


def main():
    old_exe, new_exe, dest = (Path(a).resolve() for a in sys.argv[1:4])
    root = Path(tempfile.mkdtemp(prefix="takt-rename-"))
    r, fakes = {"steps": []}, []

    def step(name, ok, **info):
        r["steps"].append({"name": name, "ok": bool(ok), **info})
        print("PASS" if ok else "FAIL", name, json.dumps(info, ensure_ascii=False, default=str) if info else "", flush=True)

    def fake(name, crash=False):
        """Data created by actually running the old app. With crash, the app is killed while running so that a -wal file is left."""
        f = Fake(root, name)
        fakes.append(f)
        p = f.start(old_exe, "--demo")
        p.probe()
        if crash:
            f.cmd(old_exe, "toggle")
            p.probe(lambda d: d["status"] == "running")
            time.sleep(0.5)
            p.kill()
            p.wait(10)
        else:
            f.quit(old_exe)
        return f

    def run_value(name):
        return reg(HKCU, KEY + r"\Run", name)

    try:
        if len(sys.argv) > 5:
            return installs(step, fake, old_exe, new_exe, Path(sys.argv[4]), Path(sys.argv[5]).resolve(), root)

        # ---- Start the new app while the old app is running. Autostart was on as well ----
        f = fake("running")
        with winreg.CreateKey(HKCU, KEY + r"\Run") as k:
            winreg.SetValueEx(k, OLD_ID, 0, winreg.REG_SZ, f'"{old_exe}" --tray')
        was = f.start(old_exe)
        was.probe()
        f.cmd(old_exe, "toggle")
        was.probe(lambda d: d["status"] == "running")
        now = f.start(new_exe)
        d = now.probe()
        step("A running old app is closed and its data carried over", d and was.poll() == 0 and len(d["tasks"]) == 4 and d["status"] == "paused" and "이어받았습니다" in d["notice"],
             status=d and d["status"], notice=d and d["notice"])
        a, b = rows(f.old / DB), rows(f.new / DB)
        step("Tasks, records and timer are the same", a == b and len(a["records"]) == 7 and a["timer"][1] == "paused", timer=a["timer"])
        step("Autostart moves to the new app", run_value(OLD_ID) is None and run_value(wp.APP_ID) == f'"{new_exe}" --tray', value=run_value(wp.APP_ID))

        # ---- Start the old app while the new app is running ----
        before = digest(f.old)
        now_hidden = f.cmd(new_exe, "hide") or now.probe(lambda d: not d["visible"])
        again = f.start(old_exe)
        ended = until(lambda: again.poll() is not None, 10)
        shown = now.probe(lambda d: d["visible"])
        step("While the new app runs, the old app does not start and the new window appears", now_hidden and ended and shown and now.poll() is None and digest(f.old) == before)

        # ---- Keep using the new app, then restart it ----
        f.cmd(new_exe, "toggle")
        now.probe(lambda d: d["status"] == "running")
        time.sleep(1.2)
        f.quit(new_exe)
        p = f.start(new_exe)
        d = p.probe()
        step("A restart continues from the new folder (no second copy)", d and d["remaining_ms"] < a["timer"][2] and "이어받았습니다" not in d["notice"] and digest(f.old) == before,
             left=d and d["remaining_ms"], old_left=a["timer"][2])
        f.quit(new_exe)

        # ---- The old app died suddenly and left a -wal file ----
        f = fake("crashed", crash=True)
        before, a = digest(f.old), rows(f.old / DB)
        half = f.home / f"{wp.APP_ID}.importing"
        half.mkdir()
        (half / DB).write_bytes(b"half")  # as if the previous copy had been interrupted
        d = f.start(new_exe).probe()
        step("The -wal is carried over too and the originals do not change by one byte", d and DB + "-wal" in before and len(d["tasks"]) == 4 and rows(f.new / DB)["records"] == a["records"] and digest(f.old) == before and not half.exists(),
             old_files=sorted(before), status=d and d["status"], db=a["timer"])
        f.quit(new_exe)

        # ---- Cases where the new app must not start ----
        f = fake("blocked")
        before = digest(f.old)
        name = instance_pipe(f.old / DB).split("\\")[-1].rsplit(".s", 1)[0]
        h = ctypes.windll.kernel32.CreateMutexW(None, False, f"Local\\{name}")  # an old app that does not answer
        text = error_text(f.start(new_exe))
        ctypes.windll.kernel32.CloseHandle(h)
        step("If the old app cannot be closed, the new app says so and does not start", text and "끝내지 못했습니다" in text and not f.new.exists(), text=text)

        c = sqlite3.connect(f.old / DB)
        c.execute("SELECT count(*) FROM tasks").fetchone()
        text = error_text(f.start(new_exe))
        c.close()
        step("If another program is using the database file, the app says so and does not start", text and "쓰고 있습니다" in text and not f.new.exists(), text=text)

        before = digest(f.old)
        big = f.old / "backups" / "big.bin"
        big.write_bytes(b"")
        # A sparse file that is large in size only, so it takes no real space (os.truncate will not do: it writes the zeros out)
        for c in (["sparse", "setflag", str(big)], ["file", "seteof", str(big), str(shutil.disk_usage(root).free + (1 << 30))]):
            subprocess.run(["fsutil", *c], check=True, capture_output=True)
        text = error_text(f.start(new_exe))
        big.unlink()
        step("If the disk is too full, nothing is copied and the app says so", text and "부족합니다" in text and sorted(x.name for x in f.home.iterdir() if x.is_dir()) == [OLD_ID], text=text)

        d = f.start(new_exe).probe()
        step("Once the problem is gone, the next start carries the data over", d and len(d["tasks"]) == 4 and digest(f.old) == before)
        f.quit(new_exe)

        # ---- The new folder already exists; autostart is off ----
        f = fake("both")
        f.new.mkdir()
        c = sqlite3.connect(f.new / DB)  # an empty database file of the new app (the app creates the tables)
        c.execute("PRAGMA user_version=0")
        c.execute("VACUUM")
        c.close()
        before = digest(f.old)
        d = f.start(new_exe).probe()
        step("If the new folder already exists, it is used and the old one is left alone", d and not d["tasks"] and digest(f.old) == before, notice=d and d["notice"])
        f.quit(new_exe)

        f = fake("apart")
        was = f.start(old_exe)
        was.probe()
        p = f.start(new_exe, "--data", str(f.home / "other"))
        d = p.probe()
        step("A run with --data ignores the old app and the old folder", d and not d["tasks"] and was.poll() is None and not f.new.exists())
        subprocess.run([str(new_exe), "--data", str(f.home / "other"), "--quit-wait"], env=f.env, timeout=40)
        f.quit(old_exe)
    except Exception as e:
        step(f"Stopped partway: {e!r}", False)
        raise
    finally:
        for f in fakes:
            f.stop()
        for k in (KEY + r"\Run", KEY + r"\Approved", KEY):
            try:
                winreg.DeleteKey(HKCU, k)
            except OSError:
                pass
        r["passed"] = bool(r["steps"]) and all(s["ok"] for s in r["steps"])
        print("Total:", "PASS" if r["passed"] else "FAIL", f'{sum(s["ok"] for s in r["steps"])}/{len(r["steps"])}')
        dest.write_text(json.dumps(r, ensure_ascii=False, indent=1, default=str), encoding="utf-8")
        if r["passed"]:
            shutil.rmtree(root, ignore_errors=True)
        else:
            print("Log folder (kept because the test failed):", root)


def installs(step, fake, old_exe, new_exe, iscc, old_iss, root):
    """Installs the new version over an old installed copy (desktop shortcut, autostart on, app running) and uninstalls it at the end."""
    f, guid = fake("installed"), str(uuid.uuid4()).upper()
    programs = Path(os.environ["LOCALAPPDATA"]) / "Programs"
    start_menu = Path(os.environ["APPDATA"]) / r"Microsoft\Windows\Start Menu\Programs"
    with winreg.OpenKey(HKCU, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders") as k:
        desktop = Path(winreg.QueryValueEx(k, "Desktop")[0])
    uninst_key = f"{UNINST}\\{{{guid}}}_is1"
    made = {}
    for tag, iss, exe, base in (("old", old_iss, old_exe, OLD_ID), ("new", HERE.parent / "installer" / "setup.iss", new_exe, wp.APP_NAME)):
        title, folder = f"{base} 이름 시험", f"{base}-renametest"
        m = made[tag] = {"dir": programs / folder, "exe": programs / folder / exe.name, "lnk": start_menu / f"{title}.lnk", "desk": desktop / f"{title}.lnk", "title": title}
        if any(m[x].exists() for x in ("dir", "lnk", "desk")):
            sys.exit(f"Stopped: leftovers of an earlier test exist: {m}")
        c = subprocess.run([str(iscc), "/Q", f"/DAppGuid={guid}", f"/DAppTitle={title}", f"/DDirName={folder}", f"/DExe={exe}", f"/DOutDir={root}", f"/DOutName=setup-{tag}", str(iss)], capture_output=True)
        m["setup"] = next(root.glob(f"setup-{tag}-*.exe"), None)
        if c.returncode:
            return step(f"Build the installer ({tag})", False, err=(c.stdout + c.stderr).decode("utf-8", "replace")[-800:])
    old, new = made["old"], made["new"]
    setup = lambda m, *a: subprocess.run([str(m["setup"]), *SILENT, f"/LOG={root / (m['setup'].stem + '.log')}", *a], env=f.env, timeout=120).returncode
    try:
        code = setup(old, "/TASKS=desktopicon")
        step("Install the old version (with a desktop shortcut)", code == 0 and old["exe"].is_file() and old["lnk"].is_file() and old["desk"].is_file())
        with winreg.CreateKey(HKCU, KEY + r"\Run") as k:
            winreg.SetValueEx(k, OLD_ID, 0, winreg.REG_SZ, f'"{old["exe"]}" --tray')
        was = f.start(old["exe"])
        was.probe()
        (old["dir"] / "내 메모.txt").write_text("사용자가 넣은 파일", encoding="utf-8")

        code = setup(new)
        step("Install the new version over it → the running old app is closed", code == 0 and was.poll() == 0 and new["exe"].is_file(), code=code)
        step("No old program files or shortcuts remain (a file the user added is kept)", [x.name for x in old["dir"].iterdir()] == ["내 메모.txt"] and not old["lnk"].exists() and not old["desk"].exists(),
             left=[x.name for x in old["dir"].iterdir()])
        step("New name in the Start menu and on the desktop", new["lnk"].is_file() and new["desk"].is_file())
        step("The installed apps list has one entry, with the new name", reg(HKCU, uninst_key, "DisplayName") == new["title"] and Path(reg(HKCU, uninst_key, "Inno Setup: App Path")) == new["dir"],
             shown=reg(HKCU, uninst_key, "DisplayName"))
        step("Autostart moves to the new installed copy before the app is ever started", reg(HKCU, KEY + r"\Run", OLD_ID) is None and reg(HKCU, KEY + r"\Run", wp.APP_ID) == f'"{new["exe"]}" --tray')
        step("Installing neither creates nor touches data", not f.new.exists())
        before = digest(f.old)
        d = f.start(new["exe"]).probe()
        step("The first start of the new installed copy has the existing data unchanged", d and len(d["tasks"]) == 4 and rows(f.new / DB)["records"] == rows(f.old / DB)["records"] and digest(f.old) == before, notice=d and d["notice"])

        code = subprocess.run([str(new["dir"] / "unins000.exe"), *SILENT], env=f.env, timeout=120).returncode
        gone = until(lambda: not new["dir"].exists())
        step("Uninstalling removes the program, shortcuts and autostart entry; both data folders remain",
             code == 0 and gone and not new["lnk"].exists() and not new["desk"].exists() and not reg(HKCU, uninst_key) and reg(HKCU, KEY + r"\Run", wp.APP_ID) is None
             and digest(f.old) == before and len(rows(f.new / DB)["records"]) == 7)
    finally:
        f.stop()
        for m in (new, old):
            if (m["dir"] / "unins000.exe").exists():
                subprocess.run([str(m["dir"] / "unins000.exe"), *SILENT], env=f.env, timeout=120)
        memo = old["dir"] / "내 메모.txt"
        if memo.exists():
            memo.unlink()
            old["dir"].rmdir()


if __name__ == "__main__":
    main()
