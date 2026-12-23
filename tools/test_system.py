"""System test: starts the real fermatock.exe (release) and checks the window, the tray, single instance,
sleep and shutdown notifications, and quit and restore.

No mouse or keyboard input is sent. Messages go only to the app's own windows (main window, tray window,
hidden notification window) and to the app's command pipe. No other program's window is touched.
A temporary data folder is used.

    py -3 tools/test_system.py <fermatock.exe> [results.json]
"""
import ctypes, json, os, sqlite3, subprocess, sys, tempfile, time
from ctypes import wintypes as wt
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import winproc as sl  # noqa: E402

u32, k32 = sl.u32, sl.k32
WM_CLOSE, WM_LBUTTONUP, WM_RBUTTONUP, WM_CANCELMODE = 0x10, 0x0202, 0x0205, 0x001F
WM_POWERBROADCAST, PBT_APMSUSPEND, PBT_APMRESUMEAUTOMATIC = 0x0218, 0x4, 0x12
WM_QUERYENDSESSION, WM_ENDSESSION = 0x11, 0x16
MN_GETHMENU, MF_BYPOSITION = 0x01E1, 0x400
u32.SendMessageTimeoutW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM, wt.UINT, wt.UINT, ctypes.POINTER(ctypes.c_size_t)]
u32.FindWindowW.argtypes = [ctypes.c_wchar_p, ctypes.c_wchar_p]
u32.FindWindowW.restype = wt.HWND
u32.GetMenuItemCount.argtypes = [wt.HMENU]
u32.GetMenuStringW.argtypes = [wt.HMENU, wt.UINT, ctypes.c_wchar_p, ctypes.c_int, wt.UINT]
u32.GetMenuState.argtypes = [wt.HMENU, wt.UINT, wt.UINT]


def instance_pipe(db_path):
    """The same calculation as takt-platform::instance_name (FNV-1a 64), plus the session number."""
    norm = str(db_path).replace("/", "\\").lower()
    h = 0xcbf29ce484222325
    for b in norm.encode("utf-8"):
        h ^= b
        h = (h * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
    sess = wt.DWORD()
    k32.ProcessIdToSessionId(k32.GetCurrentProcessId(), ctypes.byref(sess))
    return rf"\\.\pipe\Takt.{h:016x}.s{sess.value}"


class Running:
    def __init__(self, exe, data, extra=()):
        self.exe, self.data = exe, Path(data)
        self.probe_path = self.data / "probe.json"
        self.extra = list(extra)
        self.p = None

    def start(self):
        if self.probe_path.exists():
            self.probe_path.unlink()
        env = dict(os.environ, TAKT_PROBE=str(self.probe_path))
        self.p = subprocess.Popen([self.exe, "--data", str(self.data), *self.extra], env=env)
        return self

    @property
    def pid(self):
        return self.p.pid

    def probe(self, cond=lambda d: True, timeout=5.0):
        end = time.time() + timeout
        last = None
        while time.time() < end:
            try:
                last = json.loads(self.probe_path.read_text(encoding="utf-8"))
                if cond(last):
                    return last
            except Exception:
                pass
            time.sleep(0.05)
        return None if last is None or not cond(last) else last

    def last(self):
        try:
            return json.loads(self.probe_path.read_text(encoding="utf-8"))
        except Exception:
            return {}

    def main_window(self, visible_only=True):
        ws = [w for w in sl.windows([self.pid], visible_only) if w["title"].endswith(sl.APP_NAME) or w["title"].startswith(sl.APP_NAME)]
        ws = [w for w in ws if w["class"] != "SlintSystemTrayWindow"]
        return ws[0] if ws else None

    def tray_window(self):
        h = None
        while True:
            h = u32.FindWindowExW(wt.HWND(-3), h, None, None)  # message-only windows
            if not h:
                break
            pid = wt.DWORD()
            u32.GetWindowThreadProcessId(h, ctypes.byref(pid))
            if pid.value == self.pid:
                cls = ctypes.create_unicode_buffer(256)
                u32.GetClassNameW(h, cls, 256)
                if cls.value == "SlintSystemTrayWindow":
                    return h
        for w in sl.windows([self.pid], visible_only=False):
            if w["class"] == "SlintSystemTrayWindow":
                return w["hwnd"]
        return None

    def watcher(self):
        return u32.FindWindowW("TaktPlatformWatcher", f"takt-platform-{self.pid}")

    def send(self, cmd):
        path = instance_pipe(self.data / "takt.db")
        for _ in range(40):
            try:
                with open(path, "wb") as f:
                    f.write(cmd.encode())
                return True
            except OSError:
                time.sleep(0.05)
        return False

    def alive(self):
        return self.p.poll() is None

    def stop(self):
        if self.p and self.alive():
            self.p.kill()
            self.p.wait()

    def db_state(self):
        con = sqlite3.connect(f"file:{self.data / 'takt.db'}?mode=ro", uri=True)
        try:
            return con.execute("SELECT mode, status, remaining_ms FROM timer_state").fetchone()
        finally:
            con.close()


def send_msg(hwnd, msg, wparam=0, lparam=0, timeout=10000):
    res = ctypes.c_size_t()
    ok = u32.SendMessageTimeoutW(hwnd, msg, wparam, lparam, 0x0002, timeout, ctypes.byref(res))
    return bool(ok), res.value


def popup_menu(pid):
    for w in sl.windows([pid]):
        if w["class"] == "#32768":
            return w
    return None


def menu_items(menu_hwnd):
    res = ctypes.c_size_t()
    u32.SendMessageTimeoutW(menu_hwnd, MN_GETHMENU, 0, 0, 2, 2000, ctypes.byref(res))
    hmenu = res.value
    out = []
    for i in range(max(u32.GetMenuItemCount(hmenu), 0)):
        buf = ctypes.create_unicode_buffer(128)
        u32.GetMenuStringW(hmenu, i, buf, 128, MF_BYPOSITION)
        state = u32.GetMenuState(hmenu, i, MF_BYPOSITION)
        out.append((buf.value or "(separator)") + (" [grayed]" if state & 0x3 else ""))
    return out


def run(exe, out_json=None):
    data = Path(tempfile.mkdtemp(prefix="takt-sys-"))
    r = {"exe": exe, "data": str(data), "steps": []}

    def step(name, ok, **info):
        r["steps"].append({"name": name, "ok": bool(ok), **info})
        print(("PASS" if ok else "FAIL"), name, json.dumps(info, ensure_ascii=False) if info else "")

    a = Running(exe, data).start()
    try:
        p = a.probe(lambda d: d.get("startup_ms", -1) >= 0 and d.get("visible"), timeout=15)
        step("Start the app → main window, Focus ready at 25:00 (the first screen)",
             p and p["status"] == "ready" and p["time"] == "25:00" and p["mode"] == "focus",
             startup_ms=p and p["startup_ms"])
        mw = a.main_window()
        if mw:
            sl.park(mw["hwnd"])
        tw = a.tray_window()
        step("The tray icon window exists (the build includes the system-tray feature)", tw)

        # Right-click on the tray icon → menu
        u32.PostMessageW(tw, 0x8001, 1, WM_RBUTTONUP)
        menu, end = None, time.time() + 5
        while time.time() < end and menu is None:
            menu = popup_menu(a.pid)
            time.sleep(0.05)
        items = menu_items(menu["hwnd"]) if menu else []
        if menu:
            sl.capture(menu["hwnd"], data / "traymenu.png")
            u32.PostMessageW(tw, WM_CANCELMODE, 0, 0)
            time.sleep(0.4)
        step("Right-click on the tray icon → menu (status line, Start, Open window, Quit)",
             items[:1] and items[0].startswith("집중 · 준비") and "시작" in items and "창 열기" in items and "종료" in items, items=items)

        # Start (the same path as Start in the tray menu: window_cmd("toggle"))
        a.send("toggle")
        p = a.probe(lambda d: d["status"] == "running", 3)
        step("Start → running", p)

        # Close 1: only a notice, the window stays (P-12)
        send_msg(a.main_window()["hwnd"], WM_CLOSE)
        p = a.probe(lambda d: "트레이" in d.get("notice", ""), 3)
        step("First close → notice inside the window, the window stays", p and p["visible"], notice=p and p["notice"])
        # Close 2: to the tray
        send_msg(a.main_window()["hwnd"], WM_CLOSE)
        p = a.probe(lambda d: not d["visible"], 3)
        r0 = a.last().get("remaining_ms")
        time.sleep(3)
        alive = a.alive()
        step("Second close → hidden to the tray, the process is still alive", p and alive and a.main_window() is None)
        # While hidden the app wakes only every 30 seconds, so compare with the value shown after reopening, not with the probe value
        u32.PostMessageW(tw, 0x8001, 1, WM_LBUTTONUP)
        p = a.probe(lambda d: d["visible"], 4)
        step("Left-click on the tray icon → the window opens again, the same session is still running",
             p and p["status"] == "running" and p["remaining_ms"] < r0 - 2500, before=r0, after=p and p["remaining_ms"])

        # Single instance: start a second time after hiding
        a.send("hide")
        a.probe(lambda d: not d["visible"], 3)
        t0 = time.time()
        second = subprocess.Popen([exe, "--data", str(data)])
        second.wait(timeout=10)
        dt = time.time() - t0
        p = a.probe(lambda d: d["visible"], 4)
        step("Second start → it exits soon and the existing window is shown again (P-13)",
             second.returncode == 0 and p, second_exit_s=round(dt, 2))
        fg = u32.GetForegroundWindow()
        mw = a.main_window()
        r["second_instance_foreground"] = bool(mw and fg == mw["hwnd"])

        # Sleep notification (the Slint event loop and the notification thread side by side)
        wh = a.watcher()
        step("The hidden notification window exists", wh)
        before = a.last()["remaining_ms"]
        t0 = time.time()
        ok, _ = send_msg(wh, WM_POWERBROADCAST, PBT_APMSUSPEND)
        held = time.time() - t0
        st = a.db_state()
        step("Sleep notification → saved as paused at once (D-04; the save completes while the notification is handled)",
             ok and st[1] == "paused", db=st, handler_s=round(held, 3))
        time.sleep(1.5)
        send_msg(wh, WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC)
        p = a.probe(lambda d: d["status"] == "paused", 2)
        time.sleep(1.0)
        p2 = a.last()
        step("Resume notification → still paused, same time left", p and p2["status"] == "paused" and abs(p2["remaining_ms"] - st[2]) < 5,
             remaining=p2.get("remaining_ms"), saved=st[2], before_suspend=before)
        # The shutdown query changes nothing; the confirmed shutdown saves as paused
        a.send("toggle")
        a.probe(lambda d: d["status"] == "running", 3)
        send_msg(wh, WM_QUERYENDSESSION, 0, 1)
        time.sleep(0.3)
        step("Windows shutdown query → keeps running (P-21)", a.db_state()[1] == "running" and a.last()["status"] == "running")
        ok, _ = send_msg(wh, WM_ENDSESSION, 1, 1)
        st = a.db_state()
        step("Windows shutdown confirmed → saved as paused", ok and st[1] == "paused", db=st)

        # Explicit quit → start again
        a.send("toggle")
        a.probe(lambda d: d["status"] == "running", 3)
        time.sleep(1.2)
        a.send("quit")
        try:
            a.p.wait(timeout=5)
        except subprocess.TimeoutExpired:
            pass
        st = a.db_state()
        step("Quit from the tray → the process ends, saved as paused", not a.alive() and st[1] == "paused", db=st)
        time.sleep(2)
        a.start()
        p = a.probe(lambda d: d.get("startup_ms", -1) >= 0, 10)
        step("Start again → a paused session with the same time left",
             p and p["status"] == "paused" and abs(p["remaining_ms"] - st[2]) < 5 and p["notice"] == "",
             remaining=p and p["remaining_ms"], saved=st[2])

        # In the tray from the start (--tray): starts without a window
        a.send("quit")
        a.p.wait(timeout=5)
        t = Running(exe, data, ["--tray"]).start()
        a = t
        p = a.probe(lambda d: d.get("startup_ms", -1) >= 0, 10)
        step("Start with --tray → tray only, no window", p and not p["visible"] and a.tray_window())
    finally:
        a.stop()
    r["passed"] = all(s["ok"] for s in r["steps"])
    print("Overall:", "PASS" if r["passed"] else "FAIL", f'{sum(s["ok"] for s in r["steps"])}/{len(r["steps"])}')
    if out_json:
        Path(out_json).write_text(json.dumps(r, ensure_ascii=False, indent=1), encoding="utf-8")
    return r


if __name__ == "__main__":
    run(sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else None)
