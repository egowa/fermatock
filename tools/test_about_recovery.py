"""Tests on the real app: the About screen and keyboard focus, the arguments the installer and uninstaller call it with,
the Add button color, and restoring after the process is killed.
Same method as test_keyboard.py and test_floating.py (messages only to the app's windows, a temporary data folder,
a test registry key, ends only the app it started).

    py -3 tools/test_about_recovery.py <fermatock.exe> <results.json>
"""
import json, os, sqlite3, subprocess, sys, time, winreg
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from test_floating import App, delete_tree  # noqa: E402
from test_motion import grab  # noqa: E402
import test_mouse as ut  # noqa: E402
from winproc import APP_ID, APP_NAME  # noqa: E402

KEY = r"Software\TaktTest-about"


def main():
    exe, dest = sys.argv[1:3]
    r = []

    def check(name, ok, detail=""):
        r.append({"name": name, "ok": bool(ok), "detail": str(detail)})
        print("PASS" if ok else "FAIL", name, detail)

    def takt(a, *args):
        t = time.time()
        code = subprocess.run([exe, "--data", str(a.data), *args], env=a.env, timeout=30).returncode
        return code, round(time.time() - t, 2)

    a = App(exe, extra=["--demo", "--theme", "light"], key=KEY)
    try:
        # ---- About ----
        s = a.cmd("about")
        check("About screen opens, keyboard focus inside (the tray menu's command)", s["page"] == 3 and s["focus"].startswith("할 일 화면으로"), s["focus"])
        s = a.key("Esc", wait=0.5)
        check("Esc → Tasks screen, keyboard focus on the Start button", s["page"] == 0 and s["focus"].startswith("시작"), s["focus"])
        a.key("?", wait=0.4)
        s = a.cmd("about")
        check("goes to the About screen even from the keyboard shortcuts screen", s["page"] == 3 and not s["help"])
        a.key("Esc", ",", wait=0.4)
        for _ in range(80):
            if a.key("Tab", wait=0.03)["focus"] == f"{APP_NAME} 정보":
                break
        s = a.key("Enter", wait=0.5)
        check("also opens from the About button at the end of Settings (keyboard)", s["page"] == 3 and s["focus"].startswith("할 일 화면으로"), s["focus"])
        a.key("Esc", wait=0.4)
        a.cmd("hide")
        s = a.cmd("about")
        check("with the window hidden, it shows the window and the About screen", s["visible"] and s["page"] == 3)
        a.key("Esc", wait=0.5)

        # ---- Add button (light, Focus): the ledge (28% black) over the green, then 10% white on top ----
        img = grab(a.hwnd).convert("RGB")
        e = [x for x in elements(a) if x["name"] == "추가" and x["type"].endswith("Button")][0]
        rc = ut.wt.RECT()
        ut.ctypes.windll.dwmapi.DwmGetWindowAttribute(a.hwnd, 9, ut.ctypes.byref(rc), 16)
        px = img.getpixel((e["x"] - rc.left + 14, e["y"] - rc.top + e["h"] // 3))
        want = tuple(round(c + (255 - c) * 26 / 255) for c in (v * (255 - 0x47) / 255 for v in (0x2F, 0x6B, 0x5B)))
        check("Add button background has the new color", all(abs(p - w) <= 3 for p, w in zip(px, want)), f"{px} / expected {want}")

        # ---- Arguments used by the installer and uninstaller ----
        with winreg.CreateKey(winreg.HKEY_CURRENT_USER, KEY + r"\Run") as k:
            winreg.SetValueEx(k, APP_ID, 0, winreg.REG_SZ, r'"D:\other\fermatock.exe" --tray')
            code, _ = takt(a, "--forget-autostart")
            other = winreg.QueryValueEx(k, APP_ID)[0]
            check("--forget-autostart: an entry for another location is left alone", code == 0 and "other" in other)
            winreg.SetValueEx(k, APP_ID, 0, winreg.REG_SZ, f'"{Path(exe).resolve()}" --tray')
            code, _ = takt(a, "--forget-autostart")
            try:
                winreg.QueryValueEx(k, APP_ID)
                left = True
            except OSError:
                left = False
            check("--forget-autostart: removes the entry for this executable", code == 0 and not left)
        a.key("Space")
        time.sleep(1.2)
        code, secs = takt(a, "--quit-wait")
        st = db(a, "SELECT status, remaining_ms FROM timer_state")[0]
        check("--quit-wait: waits for a running app to save as paused and end", code == 0 and a.p.poll() == 0 and st[0] == "paused", f"{secs} s {st}")
        code, secs = takt(a, "--quit-wait")
        check("--quit-wait: returns at once when the app is not running", code == 0 and secs < 1, f"{secs} s")
        empty = a.data / "none"
        subprocess.run([exe, "--data", str(empty), "--quit-wait"], timeout=20)
        check("installer arguments do not create the data folder", not empty.exists())
    finally:
        a.p.poll() is None and a.close()
        delete_tree(KEY)

    # ---- Forced termination: kill the process while a session is running, then start again ----
    b = App(exe, extra=["--demo"])
    n = len(db(b, "SELECT id FROM focus_records"))
    b.key("Space", wait=0)
    t0 = time.time()
    time.sleep(33)  # long enough for the checkpoint written every 30 seconds to pass at least once
    before = 1_500_000 - (time.time() - t0) * 1000
    b.p.kill()
    b.p.wait()
    time.sleep(3)
    b2 = App(exe, data=b.data)
    s = b2.state()
    lost = s["remaining_ms"] - before
    check("killed → restored as paused; time while off is not subtracted and at most 30 s of progress is lost",
          s["status"] == "paused" and -300 <= lost <= 30_500, f"progress rolled back {lost / 1000:.1f} s")
    check("killed → tasks and records intact, database file healthy",
          s["tasks"] and len(db(b2, "SELECT id FROM focus_records")) == n and db(b2, "PRAGMA integrity_check")[0][0] == "ok", s["notice"])
    b2.quit()
    ok = all(x["ok"] for x in r)
    print("Total:", "PASS" if ok else "FAIL", f"{sum(x['ok'] for x in r)}/{len(r)}")
    Path(dest).write_text(json.dumps({"passed": ok, "checks": r}, ensure_ascii=False, indent=1), encoding="utf-8")


def elements(a):
    out = subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(ut.HERE / "uia-dump.ps1"), "-Hwnd", str(a.hwnd)], capture_output=True, timeout=30)
    return json.loads(out.stdout.decode("utf-8", "replace"))


def db(a, sql):
    con = sqlite3.connect(f"file:{(a.data / 'takt.db').as_posix()}?mode=ro", uri=True)
    try:
        return con.execute(sql).fetchall()
    finally:
        con.close()


if __name__ == "__main__":
    main()
