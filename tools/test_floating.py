"""Tests on the real fermatock.exe: the floating timer, the command palette, colors, the start with Windows setting,
and starting a second instance.

Same method as test_keyboard.py: sends messages only to the app's own windows (the user's mouse and keyboard are not
used), uses a temporary data folder, and ends only the app it started. Start with Windows writes to a test key
(TAKT_AUTOSTART_KEY) instead of the real Run key, and the key is deleted at the end.

Keyboard focus check: polls the foreground window (GetForegroundWindow) rapidly from start to finish to see whether
a floating window ever becomes the foreground window.

    py -3 tools/test_floating.py <fermatock.exe> <results.json>
"""
import ctypes, json, os, subprocess, sys, tempfile, threading, time, winreg
from ctypes import wintypes as wt
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import test_keyboard as kt  # noqa: E402

u32 = ctypes.windll.user32
u32.GetForegroundWindow.restype = wt.HWND
u32.SendMessageW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
u32.GetWindowLongPtrW.argtypes = [wt.HWND, ctypes.c_int]
u32.GetWindowLongPtrW.restype = ctypes.c_ssize_t
u32.GetDpiForWindow.argtypes = [wt.HWND]
WM_MOUSEMOVE, WM_LDOWN, WM_LUP = 0x200, 0x201, 0x202
WM_SYSCOMMAND, SC_MINIMIZE, SC_RESTORE, WM_CLOSE, WM_DISPLAYCHANGE = 0x112, 0xF020, 0xF120, 0x10, 0x7E
EX_NOACTIVATE, EX_TOOL, EX_TOP, EX_APP = 0x08000000, 0x80, 0x8, 0x40000


class Watch(threading.Thread):
    """Records every change of the foreground window (polled every 2 ms)."""
    def __init__(self):
        super().__init__(daemon=True)
        self.seen, self.stop = [], False
        self.start()

    def run(self):
        last = None
        while not self.stop:
            h = u32.GetForegroundWindow()
            if h != last:
                self.seen.append((time.perf_counter(), h))
                last = h
            time.sleep(0.002)


def mouse(h, msg, x, y, down=False):
    u32.PostMessageW(h, msg, 1 if down else 0, ((y & 0xFFFF) << 16) | (x & 0xFFFF))


def drag(h, dx, dy, steps=1):
    """Drags the floating window. The window follows the mouse, so, as real Windows does, each step also sends a move
    back to the point that was pressed."""
    mouse(h, WM_MOUSEMOVE, 40, 40)
    mouse(h, WM_LDOWN, 40, 40, True)
    time.sleep(0.05)
    for _ in range(steps):
        mouse(h, WM_MOUSEMOVE, 40 + dx // steps, 40 + dy // steps, True)
        time.sleep(0.03)
        mouse(h, WM_MOUSEMOVE, 40, 40, True)
        time.sleep(0.03)


def drop(h):
    mouse(h, WM_LUP, 40, 40)
    time.sleep(0.4)


class App(kt.Run):
    """A Run that can reuse an existing data folder."""
    def __init__(self, exe, data=None, extra=(), key=None):
        self.exe = exe
        self.data = Path(data or tempfile.mkdtemp(prefix="takt-float-"))
        self.probe = self.data / "probe.json"
        self.probe.unlink(missing_ok=True)
        self.env = dict(os.environ, TAKT_PROBE=str(self.probe), TAKT_PROBE_POLL="1", TAKT_SILENT="1")
        self.env.pop("TAKT_AUTOSTART_KEY", None)
        if key:
            self.env["TAKT_AUTOSTART_KEY"] = key
        self.p = subprocess.Popen([exe, "--data", str(self.data), *extra], env=self.env)
        self.hwnd = None
        t0 = time.time()
        while time.time() - t0 < 15 and not self.probe.exists():
            time.sleep(0.05)
        while "--tray" not in extra and time.time() - t0 < 15:
            ws = [w for w in kt.sl.windows([self.p.pid]) if kt.sl.APP_NAME in w["title"]]
            if ws:
                self.hwnd = ws[0]["hwnd"]
                kt.sl.park(self.hwnd)
                break
            time.sleep(0.05)
        time.sleep(0.8)

    def cmd(self, c, wait=0.5):
        subprocess.run([self.exe, "--data", str(self.data), "--cmd", c], env=self.env, check=True)
        time.sleep(wait)
        return self.state()

    def quit(self):
        self.cmd("quit", 0)
        try:
            self.p.wait(8)
        except subprocess.TimeoutExpired:
            self.close()
            raise

    def until(self, f, secs=3.0):
        t0 = time.time()
        while True:
            s = self.state()
            if f(s) or time.time() - t0 > secs:
                return s
            time.sleep(0.05)

    def float_windows(self):
        return [w for w in kt.sl.windows([self.p.pid]) if w["title"] == "플로팅 타이머"]


def delete_tree(key):
    ctypes.windll.advapi32.RegDeleteTreeW(ctypes.c_void_p(0x80000001), key)


def main():
    exe, out = sys.argv[1], sys.argv[2]
    results = []

    def check(name, ok, detail=""):
        results.append({"step": name, "ok": bool(ok), "detail": str(detail)})
        print(("PASS " if ok else "FAIL ") + name + (f"  ({detail})" if detail != "" else ""))

    watch = Watch()
    floats = set()
    fg0 = u32.GetForegroundWindow()
    testkey = rf"Software\TaktTest-float-{os.getpid()}"

    # ---------- Floating timer ----------
    r = App(exe)
    try:
        s = r.state()
        check("off by default, no window created", not s["float"]["on"] and s["float"]["hwnd"] == 0)
        s = r.key("f", wait=0.1)
        s = r.until(lambda s: s["float"]["on"] and s["float"]["hwnd"])
        time.sleep(0.4)
        s = r.state()
        h = s["float"]["hwnd"]
        floats.add(h)
        ws = r.float_windows()
        check("f → the floating window appears", len(ws) == 1 and ws[0]["hwnd"] == h, ws and ws[0]["rect"])
        ex = u32.GetWindowLongPtrW(h, -20)
        check("always on top", ex & EX_TOP)
        check("not in the taskbar or Alt+Tab (tool window, not an app window)", ex & EX_TOOL and not ex & EX_APP, hex(ex & 0xFFFFFFFF))
        check("window that is never activated", ex & EX_NOACTIVATE)
        dpi = u32.GetDpiForWindow(h)
        l, t, rr, b = s["float"]["rect"]
        check("size = 128×48 × display scaling (the 200% pitfall)", (rr - l, b - t) == (128 * dpi // 96, 48 * dpi // 96), f"{rr-l}×{b-t}, {dpi} dpi")
        work = wt.RECT()
        u32.SystemParametersInfoW(0x30, 0, ctypes.byref(work), 0)
        check("starts inside the bottom right of the work area", l > work.right // 2 and rr <= work.right and b <= work.bottom, s["float"]["rect"])
        check("time matches the main window", s["float"]["time"] == s["time"] == "25:00", s["float"]["time"])
        s = r.key("Space", wait=1.4)
        check("floating timer also ticks while running", s["status"] == "running" and s["float"]["time"] == s["time"] != "25:00", s["float"]["time"])

        drag(h, -500, -300, 10)
        drop(h)
        s = r.state()
        moved = (s["float"]["rect"][0] - l, s["float"]["rect"][1] - t)
        check("move by dragging", moved == (-500, -300), moved)
        check("dragging leaves the main window and the session unchanged", s["status"] == "running" and s["visible"])
        # If the real cursor is on the path of the drag (a horizontal line), Windows mixes in real WM_MOUSEMOVE messages
        # when the window passes under it. Move off that line first.
        cur = wt.POINT()
        u32.GetCursorPos(ctypes.byref(cur))
        if s["float"]["rect"][1] - 40 < cur.y < s["float"]["rect"][3] + 40:
            drag(h, 0, -300)
            drop(h)
            s = r.state()
        spot = s["float"]["rect"]
        # Dragged off the screen, it moves back inside on release
        drag(h, -spot[0] - 100, 0, 4)
        time.sleep(0.25)
        away = r.state()["float"]["rect"]
        drop(h)
        s = r.state()
        check("released off the screen, it moves back inside", away[0] < 0 and s["float"]["rect"][0] == 0, f"{away[0]} → {s['float']['rect'][0]}")
        # Back to the original position
        drag(h, spot[0], 0, 4)
        drop(h)
        s = r.state()
        spot = s["float"]["rect"]
        # Turn off and on, several times (a winit pitfall: it used to activate the window from the second time on)
        for _ in range(4):
            r.key("f", wait=0.15)
        s = r.until(lambda s: s["float"]["on"])
        ex = u32.GetWindowLongPtrW(h, -20)
        check("position and window styles survive turning it off and on several times",
              s["float"]["rect"] == spot and ex & EX_NOACTIVATE and ex & EX_TOOL and ex & EX_TOP, s["float"]["rect"])
        # Mode color
        page = s["colors"]["page"]
        s = r.key("Space", wait=0.2)
        s = r.key("2", wait=0.2)  # a focus session is running, so the app asks
        for _ in range(30):
            if s["focus"].startswith("버리기"):
                break
            s = r.key("Tab", wait=0.05)
        s = r.key("Enter", wait=0.6)
        check("changing the mode changes the color too", s["mode"] != "focus" and s["colors"]["page"] != page, f"{page} → {s['colors']['page']}")
        from test_motion import grab
        img = grab(h)
        px = img.getpixel((img.width // 2, 6))
        want = tuple(int(s["colors"]["page"][i:i + 2], 16) for i in (1, 3, 5))
        check("floating window background = current mode color (from a capture)", max(abs(a - b) for a, b in zip(px, want)) <= 2, f"{px} / {want}")
        # Double-click opens the main window
        r.cmd("hide")
        mouse(h, WM_LDOWN, 40, 40, True); mouse(h, WM_LUP, 40, 40)
        mouse(h, WM_LDOWN, 40, 40, True); mouse(h, WM_LUP, 40, 40)
        s = r.until(lambda s: s["visible"])
        check("double-clicking the floating timer opens the main window", s["visible"])
        check("one turned on by hand stays when the main window opens", s["float"]["on"])
        r.quit()
        check("no window left after quitting", r.p.poll() is not None)
    finally:
        if r.p.poll() is None:
            r.close()

    # Start again: it remembers that it was on, and its position
    r2 = App(exe, r.data)
    try:
        s = r2.until(lambda s: s["float"]["on"] and s["float"]["hwnd"])
        floats.add(s["float"]["hwnd"])
        check("after a restart: still on, same position", s["float"]["on"] and s["float"]["rect"] == spot, f"{s['float']['rect']} / {spot}")
        # If the saved position is on a monitor that is gone, it moves inside: placed again on a display change notification
        r2.quit()
    finally:
        if r2.p.poll() is None:
            r2.close()
    import sqlite3
    db = sqlite3.connect(r.data / "takt.db")
    db.execute("UPDATE settings SET value='6000,3000,3840,0,7680,4320' WHERE key='float.place'")
    db.commit(); db.close()
    r3 = App(exe, r.data)
    try:
        s = r3.until(lambda s: s["float"]["on"] and s["float"]["hwnd"])
        time.sleep(0.3)
        s = r3.state()
        floats.add(s["float"]["hwnd"])
        l, t, rr, b = s["float"]["rect"]
        W, H = u32.GetSystemMetrics(0), u32.GetSystemMetrics(1)
        check("position saved on a missing monitor → moved inside the current screen", 0 <= l and rr <= W and 0 <= t and b <= H, s["float"]["rect"])
        # It also stays inside after a display change notification (sent only to the app's watcher window)
        kt.sl.u32.SetWindowPos(s["float"]["hwnd"], None, W - 20, 100, 0, 0, 0x1 | 0x4 | 0x10)
        for w in kt.sl.windows([r3.p.pid], visible_only=False):
            if w["class"] == "TaktPlatformWatcher":
                u32.PostMessageW(w["hwnd"], WM_DISPLAYCHANGE, 32, 0)
        time.sleep(1.0)
        s = r3.state()
        check("display change notification → placed inside the screen again", s["float"]["rect"][2] <= W, s["float"]["rect"])
    finally:
        r3.close()

    # Show when minimized or closed
    r = App(exe)
    try:
        u32.PostMessageW(r.hwnd, WM_SYSCOMMAND, SC_MINIMIZE, 0)
        time.sleep(0.8)
        s = r.state()
        check("without 'show when minimized or closed', minimizing does not show it", s["float"]["away"] and not s["float"]["on"])
        u32.PostMessageW(r.hwnd, WM_SYSCOMMAND, SC_RESTORE, 0)
        time.sleep(0.8)
        r.quit()
        db = sqlite3.connect(r.data / "takt.db")
        db.execute("UPDATE settings SET value='1' WHERE key='float.auto'")
        if not db.execute("SELECT 1 FROM settings WHERE key='float.auto'").fetchone():
            db.execute("INSERT INTO settings VALUES('float.auto','1')")
        db.execute("INSERT OR REPLACE INTO settings VALUES('ui.close_hint_shown','1')")
        db.commit(); db.close()
        r = App(exe, r.data)
        s = r.state()
        check("'show when minimized or closed' on: not shown while the main window is open", s["float"]["auto"] and not s["float"]["on"])
        r.key("Space")
        for how, go, back in [("minimize", (WM_SYSCOMMAND, SC_MINIMIZE), lambda: u32.PostMessageW(r.hwnd, WM_SYSCOMMAND, SC_RESTORE, 0)),
                              ("close", (WM_CLOSE, 0), lambda: r.cmd("show"))]:
            u32.PostMessageW(r.hwnd, go[0], go[1], 0)
            s = r.until(lambda s: s["float"]["on"] and s["float"]["hwnd"])
            time.sleep(0.5)
            s = r.state()
            floats.add(s["float"]["hwnd"])
            check(f"{how} → appears by itself", s["float"]["on"] and r.float_windows(), s["float"]["rect"])
            a = s["float"]["time"]
            time.sleep(1.3)
            s = r.state()
            check(f"{how}: counts down every second meanwhile", s["float"]["time"] < a, f"{a} → {s['float']['time']}")
            back()
            s = r.until(lambda s: not s["float"]["on"])
            time.sleep(0.2)
            check(f"{how}: disappears when the main window is opened again", not s["float"]["on"] and not r.float_windows())
        r.cmd("hide")
        s = r.until(lambda s: s["float"]["on"])
        s = r.cmd("float")
        check("turning off one that appeared by itself (from the tray) keeps it off", not s["float"]["on"] and s["float"]["auto"])
        r.cmd("show")
        r.cmd("hide")
        s = r.until(lambda s: s["float"]["on"])
        check("appears again the next time the window is closed", s["float"]["on"])
        r.quit()
        r = App(exe, r.data, ["--tray"])
        check("does not appear by itself when started in the tray", not r.state()["float"]["on"])
        # When the app is already running and start with Windows launches it again, no window is shown
        subprocess.run([exe, "--data", str(r.data), "--tray"], env=r.env, timeout=10)
        time.sleep(0.6)
        check("starting it twice with --tray shows no window", not r.state()["visible"])
        subprocess.run([exe, "--data", str(r.data)], env=r.env, timeout=10)
        s = r.until(lambda s: s["visible"])
        check("starting it a second time normally brings the window to the front (P-13)", s["visible"])
    finally:
        if r.p.poll() is None:
            r.close()

    # ---------- Command palette ----------
    r = App(exe)
    try:
        s = r.key(":")
        check(": → command palette, keyboard focus in the text field", s["palette"] and s["typing"] and "명령어" in s["focus"], s["focus"])
        check("7 commands are listed", len(s["palette"]["rows"]) == 7, [x["usage"] for x in s["palette"]["rows"]])
        s = r.text("t")
        check("typing narrows the list", [x["usage"] for x in s["palette"]["rows"]] == [":timer 분"])
        s = r.key("Tab")
        check("Tab → completes the command", s["palette"]["input"] == ":timer ", s["palette"]["input"])
        s = r.text("5")
        s = r.key("Enter")
        check(":timer 5 → 5 min, this session only; palette closes", s["palette"] is None and s["time"] == "05:00" and not s["typing"], s["note"])
        check("closing returns keyboard focus to its default place", s["focus"].startswith("시작"), s["focus"])
        def run(line):
            r.key(":")
            r.text(line)
            return r.key("Enter")
        s = run("start")
        check(":start → running", s["status"] == "running")
        s = run("timer 10")
        check(":timer 10 while running → from the next focus session", s["time"].startswith("0") and s["note"].startswith("다음 집중만 10분"), s["note"])
        s = run("stop")
        check(":stop → paused (not discarded)", s["status"] == "paused" and s["time"] != "05:00", s["time"])
        s = run("reset")
        check(":reset → confirmation prompt, keyboard focus on Keep going (P-03)", s["confirm"] and s["focus"].startswith("계속하기"), s["focus"])
        s = r.key("Enter")
        check("Enter → not discarded", s["confirm"] == "" and s["status"] == "paused")
        s = run("add report")
        check(":add → task", [t["title"] for t in s["tasks"]] == ["report"])
        s = run("nope")
        check("unknown command → the palette says why", s["palette"] and "모르는 명령" in s["palette"]["error"], s["palette"] and s["palette"]["error"])
        s = r.key("Esc")
        check("Esc → closes", s["palette"] is None and not s["typing"], s["focus"])
        s = r.key(":")
        s = r.key("↑", "Enter", wait=0.2)
        r.p.wait(8)
        check(":quit chosen with ↑ → quits, saved as paused", r.p.returncode == 0)
        db = sqlite3.connect(r.data / "takt.db")
        check("saved status", db.execute("SELECT status FROM timer_state").fetchone()[0] == "paused")
        db.close()
    finally:
        if r.p.poll() is None:
            r.close()

    # ---------- Colors and start with Windows: the Settings screen by keys only ----------
    r = App(exe, key=testkey)
    try:
        s = r.key(",")
        check("Settings: start with Windows is off by default", s["autostart"] is False, s["autostart"])

        def tab_to(prefix, n=60):
            for _ in range(n):
                s = r.key("Tab", wait=0.04)
                if s["focus"].startswith(prefix):
                    return s
            raise RuntimeError("keyboard focus not found: " + prefix)
        tab_to("Windows에 로그인하면")
        s = r.key("Enter")
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, testkey + r"\Run") as k:
                v = winreg.QueryValueEx(k, kt.sl.APP_ID)[0]
        except OSError:
            v = ""
        check("turning it on adds one entry to the (test) Run key", s["autostart"] and v.lower() == f'"{os.path.abspath(exe)}" --tray'.lower(), v)
        s = r.key("Enter")
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, testkey + r"\Run") as k:
            left = winreg.QueryInfoKey(k)[1]
        check("turning it off removes the entry", s["autostart"] is False and left == 0, left)
        page0 = s["colors"]["page"]
        tab_to("색 견본")          # swatch row: choose with left/right, then Enter (blue is the third)
        s = r.key("→", "→", "Enter")
        check("swatch → Focus background changes at once", s["colors"]["page"] == "#2f5f96" and s["colors"]["custom"][0] == "#2f5f96", s["colors"])
        tab_to("입력 칸: 집중 색 값")
        for _ in range(7):
            kt.post_key(r.hwnd, "End")
            u32.PostMessageW(r.hwnd, 0x100, 0x08, 1 | (14 << 16))
            u32.PostMessageW(r.hwnd, 0x102, 0x08, 1 | (14 << 16))
            u32.PostMessageW(r.hwnd, 0x101, 0x08, (1 | (14 << 16) | (3 << 30)) & 0xFFFFFFFF)
            time.sleep(0.03)
        s = r.text("ffff00")
        s = r.key("Enter")
        check("very bright color → the code is saved as typed, but drawn darker",
              s["colors"]["custom"][0] == "#ffff00" and s["colors"]["page"] not in ("#ffff00", page0), s["colors"]["page"])
        s = r.key("Esc")
        check("Esc in the color code field → only leaves it (no task is created)", not s["typing"] and s["page"] == 2 and not s["tasks"], s["focus"])
        tab_to("모든 색을 기본으로")
        s = r.key("Enter")
        check("reset all colors", s["colors"]["page"] == page0 and not any(s["colors"]["custom"]), s["colors"]["page"])
        r.quit()
    finally:
        if r.p.poll() is None:
            r.close()
        delete_tree(testkey)

    watch.stop = True
    time.sleep(0.05)
    stole = [h for _, h in watch.seen if h in floats]
    check("the floating window never became the foreground window (keyboard focus)", floats and not stole,
          f"floating windows: {len(floats)}, foreground window changed {len(watch.seen)} times")
    try:
        winreg.OpenKey(winreg.HKEY_CURRENT_USER, testkey)
        gone = False
    except OSError:
        gone = True
    check("test registry key deleted", gone)
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Run") as k:
        names = [winreg.EnumValue(k, i)[0] for i in range(winreg.QueryInfoKey(k)[1])]
    check("the app is not in the real Run key", kt.sl.APP_ID not in names)

    Path(out).parent.mkdir(parents=True, exist_ok=True)
    Path(out).write_text(json.dumps({"exe": exe, "when": time.strftime("%Y-%m-%d %H:%M:%S"), "results": results}, ensure_ascii=False, indent=1), encoding="utf-8")
    bad = [x for x in results if not x["ok"]]
    print(f"{len(results) - len(bad)}/{len(results)} passed")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
