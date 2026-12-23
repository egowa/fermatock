"""Tests on the real fermatock.exe: Do not disturb during a focus session, the key that works in every program, and the menu of the
floating timer.

A text file stands in for Windows' Do not disturb (TAKT_DND), so the real setting is not touched. No key is pressed: the messages
Windows would send are posted to the app's own windows. The key state for choosing a new combination is set for the app's thread
only. Uses temporary data folders and ends only the app it started.

    py -3 tools/hidden.py tools/test_dnd_key_menu.py <fermatock.exe> <results.json> [screenshot folder]
"""
import ctypes, json, os, sqlite3, subprocess, sys, tempfile, time
from ctypes import wintypes as wt
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import test_keyboard as kt  # noqa: E402
import winproc as sl  # noqa: E402

u32, k32 = ctypes.windll.user32, ctypes.windll.kernel32
u32.FindWindowExW.argtypes = [wt.HWND, wt.HWND, wt.LPCWSTR, wt.LPCWSTR]
u32.FindWindowExW.restype = wt.HWND
u32.SendMessageW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
u32.SendMessageW.restype = ctypes.c_ssize_t
u32.FindWindowW.argtypes = [wt.LPCWSTR, wt.LPCWSTR]
u32.FindWindowW.restype = wt.HWND
u32.GetMenuStringW.argtypes = [wt.HANDLE, wt.UINT, wt.LPWSTR, ctypes.c_int, wt.UINT]
u32.GetMenuItemCount.argtypes = [wt.HANDLE]
WM_HOTKEY, WM_POWERBROADCAST = 0x312, 0x218
WM_MOUSEMOVE, WM_RDOWN, WM_RUP = 0x200, 0x204, 0x205
MN_GETHMENU = 0x1E1
HWND_MESSAGE = wt.HWND(-3)
OFF, ON = (f"Microsoft.QuietHoursProfile.{x}" for x in ("Unrestricted", "PriorityOnly"))
MARKER = "dnd-turned-on-by-app.txt"


class App(kt.Run):
    """A Run whose data folder and settings are given. `dnd`: the file that stands in for Windows."""
    def __init__(self, exe, data=None, settings=None, dnd=None, extra=()):
        self.exe, self.dnd = exe, dnd
        self.data = Path(data or tempfile.mkdtemp(prefix="takt-dndkey-"))
        self.probe = self.data / "probe.json"
        self.env = dict(os.environ, TAKT_PROBE=str(self.probe), TAKT_PROBE_POLL="1", TAKT_SILENT="1", TAKT_LANG="ko")
        self.env.pop("TAKT_DND", None)
        if dnd:
            self.env["TAKT_DND"] = str(dnd)
        if settings:
            self.start(())
            self.quit()
            with sqlite3.connect(self.data / "takt.db") as db:
                for k, v in settings.items():
                    db.execute("insert into settings(key,value) values(?,?) on conflict(key) do update set value=excluded.value", (k, v))
            db.close()
        self.start(extra)

    def start(self, extra):
        self.probe.unlink(missing_ok=True)
        self.p = subprocess.Popen([self.exe, "--data", str(self.data), *extra], env=self.env)
        self.until(lambda s: s.get("startup_ms", -1) > 0, 15)
        ws = [w for w in sl.windows([self.p.pid]) if sl.APP_NAME in w["title"]]
        self.hwnd = ws[0]["hwnd"] if ws else None

    def cmd(self, c):
        subprocess.run([self.exe, "--data", str(self.data), "--cmd", c], env=self.env, check=True)

    def quit(self):
        self.cmd("quit")
        self.p.wait(8)

    def until(self, f, secs=4.0):
        """Waits for the condition. The last state either way."""
        end = time.time() + secs
        s = {}
        while time.time() < end:
            try:
                s = json.loads(self.probe.read_text(encoding="utf-8"))
                if f(s):
                    break
            except (OSError, ValueError):
                pass
            time.sleep(0.03)
        return s

    def quiet(self, want, marker, secs=3.0):
        """Whether the stand-in reaches this profile, with or without the marker file."""
        end = time.time() + secs
        while time.time() < end:
            if self.dnd.read_text() == want and (self.data / MARKER).exists() == marker:
                return True
            time.sleep(0.02)
        return False

    def running(self):
        self.cmd("toggle")
        return self.until(lambda s: s["status"] == "running")["status"] == "running"

    def hotkey_window(self):
        return u32.FindWindowExW(HWND_MESSAGE, None, None, f"takt-hotkey-{self.p.pid}")


def hold(hwnd, names, key):
    """Posts a key as if these modifiers were held. Shares the key state of the app's thread instead of pressing anything."""
    tid, me = u32.GetWindowThreadProcessId(hwnd, None), k32.GetCurrentThreadId()
    assert u32.AttachThreadInput(me, tid, True)
    old, new = (ctypes.c_ubyte * 256)(), (ctypes.c_ubyte * 256)()
    u32.GetKeyboardState(old)
    for n in names:
        new[{"Ctrl": 0x11, "Alt": 0x12, "Shift": 0x10}[n]] = 0x80
    u32.SetKeyboardState(new)
    kt.post_key(hwnd, key)
    time.sleep(0.3)
    u32.SetKeyboardState(old)
    u32.AttachThreadInput(me, tid, False)


def right_click(h):
    at = (20 << 16) | 40
    for m, w in ((WM_MOUSEMOVE, 0), (WM_RDOWN, 2), (WM_RUP, 0)):
        u32.PostMessageW(h, m, w, at)
        time.sleep(0.05)


def open_menu(app, secs=3.0):
    """The popup menu window of the app and its items."""
    end = time.time() + secs
    while time.time() < end:
        for w in sl.windows([app.p.pid]):
            if w["class"] == "#32768":
                m = u32.SendMessageW(w["hwnd"], MN_GETHMENU, 0, 0)
                items = []
                for i in range(u32.GetMenuItemCount(m)):
                    t = ctypes.create_unicode_buffer(128)
                    u32.GetMenuStringW(m, i, t, 128, 0x400)
                    items.append(t.value)
                return w["hwnd"], items
        time.sleep(0.03)
    return None, []


def pick(menu, downs, key=0x0D):
    for vk in [0x28] * downs + [key]:
        u32.PostMessageW(menu, 0x100, vk, 1)
        time.sleep(0.08)


def main():
    exe, out = sys.argv[1], sys.argv[2]
    shots = Path(sys.argv[3]) if len(sys.argv) > 3 else None
    results, apps = [], []

    def check(name, ok, detail=""):
        results.append({"step": name, "ok": bool(ok), "detail": str(detail)})
        print(("PASS " if ok else "FAIL ") + name + (f"  ({detail})" if detail != "" else ""), flush=True)

    def app(*a, **k):
        apps.append(App(exe, *a, **k))
        return apps[-1]

    def shot(h, name):
        if shots:
            time.sleep(0.4)
            sl.capture(h, shots / f"{name}.png")

    def pc(profile):
        f = Path(tempfile.mkdtemp(prefix="takt-fakepc-")) / "dnd.txt"
        f.write_text(profile)
        return f

    try:
        # ---------- Do not disturb ----------
        dnd = {"focus.dnd": "1"}
        a = app(settings=dnd, dnd=pc(OFF))
        check("DND: nothing changes while ready", a.quiet(OFF, False) and a.state()["dnd"] == {"known": True, "on": True, "failed": False}, a.state()["dnd"])
        check("DND: focus starts, on, with the marker file", a.running() and a.quiet(ON, True))
        a.cmd("toggle")
        check("DND: paused, off again", a.quiet(OFF, False))
        a.running()
        a.quiet(ON, True)
        w = u32.FindWindowW("TaktPlatformWatcher", f"takt-platform-{a.p.pid}")
        t0 = time.time()
        u32.SendMessageW(w, WM_POWERBROADCAST, 4, 0)   # PBT_APMSUSPEND
        now = a.dnd.read_text()
        check("DND: sleep, already off when the app has answered Windows", now == OFF and time.time() - t0 < 2, f"{now} {time.time() - t0:.2f}s")
        u32.SendMessageW(w, WM_POWERBROADCAST, 0x12, 0)
        a.running()
        a.quiet(ON, True)
        a.quit()
        check("DND: off once the app has quit", a.dnd.read_text() == OFF and not (a.data / MARKER).exists())
        a.start(())
        a.running()
        a.quiet(ON, True)
        a.p.kill()
        a.p.wait()
        check("DND: the process is killed, it stays on and the marker is left", a.quiet(ON, True))
        a.start(())
        check("DND: the next start turns it off", a.quiet(OFF, False), a.state()["status"])
        a.quit()

        a = app(settings=dnd, dnd=pc(ON))
        a.running()
        time.sleep(0.4)
        a.cmd("toggle")
        time.sleep(0.4)
        check("DND: already on before the session, stays on", a.quiet(ON, False))
        a.quit()
        check("DND: and still after quitting", a.dnd.read_text() == ON)

        gone = pc(OFF)
        gone.unlink()
        a = app(settings=dnd, dnd=gone, extra=("--page", "2"))
        s = a.until(lambda s: s["dnd"]["failed"])
        check("DND: Windows refuses, Settings says so and the timer runs", s["dnd"]["failed"] and a.running(), s["dnd"])
        a.quit()

        a = app()
        check("a run with --data and no stand-in has no such setting", not a.state()["dnd"]["known"])

        # ---------- Floating timer ----------
        a.cmd("float")
        h = a.until(lambda s: s["float"]["on"] and s["float"]["hwnd"])["float"]["hwnd"]
        time.sleep(0.5)
        kt.sl.park(h)
        a.cmd("hide")
        a.until(lambda s: not s["visible"])
        right_click(h)
        m, items = open_menu(a)
        check("menu: start, open window, hide", items == ["시작", "창 열기", "", "플로팅 타이머 끄기"], items)
        if m:
            shot(m, "float-menu")
        pick(m, 0, 0x1B)
        time.sleep(0.3)
        check("menu: Esc closes it and nothing starts", open_menu(a, 0.2)[0] is None and a.state()["status"] == "ready")
        right_click(h)
        m, _ = open_menu(a)
        pick(m, 1)
        check("menu: start", a.until(lambda s: s["status"] == "running")["status"] == "running")
        right_click(h)
        m, items = open_menu(a)
        t1 = a.state()["time"]
        t2 = a.until(lambda s: s["time"] < t1)["time"]
        check("menu: the time goes on while the menu is open", t2 < t1 and open_menu(a, 0.2)[0], f"{t1} → {t2}")
        pick(m, 1)
        s = a.until(lambda s: s["status"] == "paused")
        check("menu: pause", items[0] == "일시정지" and s["status"] == "paused", items)
        right_click(h)
        m, items = open_menu(a)
        pick(m, 2)
        check("menu: resume is offered, and the window opens", items[0] == "재개" and a.until(lambda s: s["visible"])["visible"], items)
        for msg, wp in ((WM_MOUSEMOVE, 0), (0x201, 1), (0x202, 0)):
            u32.PostMessageW(h, msg, wp, (20 << 16) | 40)
        time.sleep(0.5)
        check("a left click still does nothing", a.state()["status"] == "paused" and open_menu(a, 0.2)[0] is None)
        right_click(h)
        m, _ = open_menu(a)
        pick(m, 3)
        check("menu: hide", not a.until(lambda s: not s["float"]["on"])["float"]["on"])
        a.quit()

        # ---------- The key that works in every program ----------
        a = app()
        check("key: off by default, no window for it", not a.state()["hotkey"]["on"] and not a.hotkey_window())
        a.quit()
        a = app(settings={"hotkey.on": "1", "hotkey.keys": "Ctrl+Alt+Shift+F9"}, extra=("--page", "2"))
        free = u32.RegisterHotKey(None, 9, 7, 0x78)
        if free:
            u32.UnregisterHotKey(None, 9)
        s = a.state()["hotkey"]
        check("key: registered", s == {"on": True, "keys": "Ctrl+Alt+Shift+F9", "failed": False, "choosing": False} and not free, s)
        a.cmd("hide")
        a.until(lambda s: not s["visible"])
        u32.PostMessageW(a.hotkey_window(), WM_HOTKEY, 1, 0)
        s = a.until(lambda s: s["status"] == "running")
        check("key: starts while the window is hidden, and the window stays hidden", s["status"] == "running" and not s["visible"], s["status"])
        u32.PostMessageW(a.hotkey_window(), WM_HOTKEY, 1, 0)
        check("key: pauses", a.until(lambda s: s["status"] == "paused")["status"] == "paused")
        a.cmd("show")
        a.until(lambda s: s["visible"])
        a.quit()

        a = app(settings={"hotkey.on": "1", "hotkey.keys": "Ctrl+Alt+Shift+F9"}, extra=("--page", "2"))
        s = a.state()
        for _ in range(40):
            if s["keys"]["setting"]["row"] == "HotkeyKeys":
                break
            s = a.key("↓", wait=0.08)
        a.key("Enter")
        check("key: choosing", a.until(lambda s: s["hotkey"]["choosing"])["hotkey"]["choosing"])
        shot(a.hwnd, "hotkey-choosing")
        hold(a.hwnd, ["Ctrl"], "p")
        check("key: one modifier is not enough", a.state()["hotkey"]["choosing"])
        hold(a.hwnd, ["Ctrl", "Shift"], "p")
        s = a.until(lambda s: not s["hotkey"]["choosing"])["hotkey"]
        check("key: a new combination is taken and registered", s == {"on": True, "keys": "Ctrl+Shift+P", "failed": False, "choosing": False}, s)
        a.quit()

        u32.RegisterHotKey(None, 9, 7, 0x79)
        a = app(settings={"hotkey.on": "1", "hotkey.keys": "Ctrl+Alt+Shift+F10"}, extra=("--page", "2"))
        check("key: another program has it, Settings says so and the timer runs", a.until(lambda s: s["hotkey"]["failed"])["hotkey"]["failed"] and a.running())
        u32.UnregisterHotKey(None, 9)
        a.quit()
    finally:
        for a in apps:
            if a.p.poll() is None:
                a.p.kill()
        Path(out).write_text(json.dumps(results, ensure_ascii=False, indent=1), encoding="utf-8")
    bad = [r["step"] for r in results if not r["ok"]]
    print(f"{len(results) - len(bad)}/{len(results)} passed")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
