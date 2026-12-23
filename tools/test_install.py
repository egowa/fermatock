"""Tests install → run → install again over it → uninstall. Never mixes with the user's real installation, data or autostart entry.

- A separate app ID, the app title "<app name> 시험" ("시험" means "test"), a separate install folder
  (%LOCALAPPDATA%\\Programs\\<app name>-installtest), a temporary data folder and a test-only autostart key.
- When done it deletes only what this test created (the temporary folder, the test registry key). Administrator rights are not used.

    py -3 tools/test_install.py <ISCC.exe> <fermatock.exe> <results.json>
"""
import ctypes, hashlib, json, os, shutil, sqlite3, subprocess, sys, tempfile, time, uuid, winreg
from pathlib import Path

APP = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(APP / "tools"))
from winproc import APP_ID, APP_NAME, LANGS, snapshot  # noqa: E402

TITLE, DIRNAME, KEY = f"{APP_NAME} 시험", f"{APP_NAME}-installtest", r"Software\TaktTest-installtest"
UNINST = r"Software\Microsoft\Windows\CurrentVersion\Uninstall"
RUN = r"Software\Microsoft\Windows\CurrentVersion\Run"
SILENT = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
sha = lambda p: hashlib.sha256(Path(p).read_bytes()).hexdigest()


def reg(root, key, name=None):
    try:
        with winreg.OpenKey(root, key) as k:
            return True if name is None else winreg.QueryValueEx(k, name)[0]
    except OSError:
        return None


def tree(d):
    d = Path(d)
    return {str(p.relative_to(d)): (p.stat().st_size, p.stat().st_mtime_ns) for p in d.rglob("*") if p.is_file()} if d.is_dir() else None


def until(f, secs=20):
    end = time.time() + secs
    while time.time() < end:
        try:
            v = f()
        except Exception:
            v = None
        if v:
            return v
        time.sleep(0.1)
    return None


def main():
    iscc, exe, dest = sys.argv[1:4]
    tmp = Path(tempfile.mkdtemp(prefix="takt-inst-"))
    data, guid = tmp / "data", str(uuid.uuid4()).upper()
    target = Path(os.environ["LOCALAPPDATA"]) / "Programs" / DIRNAME
    lnk = Path(os.environ["APPDATA"]) / r"Microsoft\Windows\Start Menu\Programs" / f"{TITLE}.lnk"
    if target.exists() or lnk.exists():
        sys.exit(f"Stopped: leftovers of an earlier test exist: {target} / {lnk}")
    real = {"data": Path(os.environ["APPDATA"]) / APP_ID, "run": reg(winreg.HKEY_CURRENT_USER, RUN, APP_ID)}
    real_before, real_pids = tree(real["data"]), user_apps()
    env = dict(os.environ, TAKT_AUTOSTART_KEY=KEY, TAKT_SILENT="1", TAKT_PROBE=str(tmp / "probe.json"))
    r = {"steps": [], "elevated": bool(ctypes.windll.shell32.IsUserAnAdmin())}

    def step(name, ok, **info):
        r["steps"].append({"name": name, "ok": bool(ok), **info})
        print("PASS" if ok else "FAIL", name, json.dumps(info, ensure_ascii=False) if info else "")

    def setup(tag):
        t = time.time()
        p = subprocess.run([str(inst), *SILENT, f"/LOG={tmp / (tag + '.log')}"], env=env, timeout=120)
        return p.returncode, round(time.time() - t, 1)

    def takt(*a):
        return subprocess.run([str(target / "fermatock.exe"), "--data", str(data), *a], env=env, timeout=30).returncode

    probe = lambda: json.loads((tmp / "probe.json").read_text(encoding="utf-8"))
    state = lambda: sqlite3.connect(f"file:{(data / 'takt.db').as_posix()}?mode=ro", uri=True).execute("SELECT status, remaining_ms FROM timer_state").fetchone()
    uninst_key = f"{UNINST}\\{{{guid}}}_is1"
    try:
        c = subprocess.run([iscc, "/Q", f"/DAppGuid={guid}", f"/DAppTitle={TITLE}", f"/DDirName={DIRNAME}", f"/DExe={Path(exe).resolve()}",
                            f"/DOutDir={tmp}", "/DOutName=test-setup", f"/DExtraArgs=--data {data}", str(APP / "installer" / "setup.iss")], capture_output=True)
        inst = next(tmp.glob("test-setup-*.exe"), None)
        step("Build the test installer", c.returncode == 0 and inst, mib=inst and round(inst.stat().st_size / 1048576, 1),
             err=(c.stdout + c.stderr).decode("utf-8", "replace")[-800:] if c.returncode else None)
        if c.returncode:
            return
        code, s = setup("install")
        files = sorted(p.name for p in target.iterdir())
        step("Install (no administrator rights)", code == 0 and sha(target / "fermatock.exe") == sha(exe) and {*(f"guide.{l}.html" for l in LANGS), "licenses.txt"} <= set(files), code=code, secs=s, files=files)
        step("Added to the Start menu", lnk.is_file())
        step("Listed under Installed apps in Settings (this account only)", reg(winreg.HKEY_CURRENT_USER, uninst_key, "DisplayName") == TITLE and not reg(winreg.HKEY_LOCAL_MACHINE, uninst_key),
             version=reg(winreg.HKEY_CURRENT_USER, uninst_key, "DisplayVersion"))
        step("Installing creates no data folder and no autostart entry", not data.exists() and reg(winreg.HKEY_CURRENT_USER, KEY + r"\Run", APP_ID) is None)

        old = os.environ.copy()
        os.environ.update(env)
        os.startfile(lnk)
        os.environ.clear()
        os.environ.update(old)
        p = until(lambda: (lambda x: x if x["startup_ms"] > 0 else None)(probe()))
        step("Start from the Start menu shortcut → Focus 25:00, ready (first-run screen)", p and p["status"] == "ready" and p["time"] == "25:00" and (data / "takt.db").is_file())
        takt("--cmd", "toggle")
        step("Start → running", until(lambda: state()[0] == "running"))
        # As if Start with Windows had been turned on in Settings (the autostart_floating test checks the same value)
        with winreg.CreateKey(winreg.HKEY_CURRENT_USER, KEY + r"\Run") as k:
            winreg.SetValueEx(k, APP_ID, 0, winreg.REG_SZ, f'"{target / "fermatock.exe"}" --tray')

        time.sleep(1.5)
        pid = p and p["pid"]
        code, s = setup("upgrade")
        st = state()
        step("Install again while running → session saved as paused, files replaced", code == 0 and st[0] == "paused" and 0 < st[1] < 1_500_000 and not alive(pid), code=code, secs=s, db=st)
        step("Installing again keeps the autostart setting", reg(winreg.HKEY_CURRENT_USER, KEY + r"\Run", APP_ID))
        (tmp / "probe.json").unlink()
        subprocess.Popen([str(target / "fermatock.exe"), "--data", str(data)], env=env)
        p = until(lambda: (lambda x: x if x["startup_ms"] > 0 else None)(probe()))
        step("Start the new copy → paused session with the same remaining time", p and p["status"] == "paused" and abs(p["remaining_ms"] - st[1]) < 5)
        takt("--cmd", "toggle")
        until(lambda: state()[0] == "running")
        before = tree(data)

        un = target / "unins000.exe"
        t = time.time()
        code = subprocess.run([str(un), *SILENT], env=env, timeout=120).returncode
        gone = until(lambda: not target.exists())
        st = state()
        step("Uninstall while running → app saves and exits, program folder is gone", code == 0 and gone and not alive(p["pid"]) and st[0] == "paused", secs=round(time.time() - t, 1), db=st,
             left=None if gone else sorted(x.name for x in target.iterdir()))
        step("Gone from the Start menu and the installed apps list", not lnk.exists() and not reg(winreg.HKEY_CURRENT_USER, uninst_key))
        step("The autostart entry is removed too", reg(winreg.HKEY_CURRENT_USER, KEY + r"\Run", APP_ID) is None)
        integ = sqlite3.connect(f"file:{(data / 'takt.db').as_posix()}?mode=ro", uri=True).execute("PRAGMA integrity_check").fetchone()[0]
        step("Task and history files remain", integ == "ok" and before and set(tree(data)) >= {k for k in before if not k.endswith(("-wal", "-shm"))}, files=sorted(tree(data)))

        # An app that will not exit: install while something (this script) holds only the single-instance marker and answers no commands
        sys.path.insert(0, str(APP / "tools"))
        from test_system import instance_pipe
        name = instance_pipe(data / "takt.db").split("\\")[-1].rsplit(".s", 1)[0]
        h = ctypes.windll.kernel32.CreateMutexW(None, False, f"Local\\{name}")
        code, s = setup("stuck")
        step("If the app cannot be closed, setup stops and changes nothing", code != 0 and not target.exists(), code=code, secs=s)
        ctypes.windll.kernel32.CloseHandle(h)
    finally:
        if (target / "unins000.exe").exists():
            takt("--quit-wait")
            subprocess.run([str(target / "unins000.exe"), *SILENT], env=env, timeout=120)
            until(lambda: not target.exists())
        for k in (KEY + r"\Run", KEY + r"\Approved", KEY):
            try:
                winreg.DeleteKey(winreg.HKEY_CURRENT_USER, k)
            except OSError:
                pass
        # If the timer of the user's own app is running, that app saves every 30 seconds. Changes to the database file are
        # tolerated only when that app stayed running from before the test to after it.
        after, before = tree(real["data"]) or {}, real_before or {}
        changed = sorted(k for k in after.keys() | before.keys() if after.get(k) != before.get(k))
        own = bool(real_pids) and user_apps() == real_pids and set(changed) <= {"takt.db", "takt.db-wal", "takt.db-shm"}
        step("The user's real data folder and autostart value are untouched", (not changed or own) and reg(winreg.HKEY_CURRENT_USER, RUN, APP_ID) == real["run"],
             **({"files saved by the user's running app": changed} if changed and own else {"changed": changed} if changed else {}))
        r["passed"] = all(s["ok"] for s in r["steps"])
        print("Total:", "PASS" if r["passed"] else "FAIL", f'{sum(s["ok"] for s in r["steps"])}/{len(r["steps"])}')
        Path(dest).write_text(json.dumps(r, ensure_ascii=False, indent=1), encoding="utf-8")
        if r["passed"]:
            shutil.rmtree(tmp, ignore_errors=True)
        else:
            print("Log folder (kept because the test failed):", tmp)


def user_apps():
    """PIDs of the app instances running now. Called only when the test starts and ends, so the ones the test started are not included."""
    return sorted(p for p, (_, exe) in snapshot().items() if exe.lower() == "fermatock.exe")


def alive(pid):
    h = ctypes.windll.kernel32.OpenProcess(0x100000, False, pid)
    if not h:
        return False
    w = ctypes.windll.kernel32.WaitForSingleObject(h, 0)
    ctypes.windll.kernel32.CloseHandle(h)
    return w != 0


if __name__ == "__main__":
    main()
