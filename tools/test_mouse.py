"""Mouse-only test of the interface: takes a release build through one full pass using nothing but the mouse.
Uses real mouse input (SendInput).

    py -3 tools/test_mouse.py <fermatock.exe> <results.json> <screenshot folder> [max wait in seconds]

Safeguards
- The test starts only while nobody is using the PC (at least IDLE_NEED seconds since the last input).
  Otherwise it waits, and in the end gives up.
- Before every click: check that the foreground window is the app and that the window under the point to click
  belongs to the app. If not, stop at once.
- If the mouse has moved from where the test left it (the user is back), stop at once.
- The app window is kept "always on top" only during the test and released at the end. No other program's window
  is touched.
- Only text entry (task titles) uses Unicode character input instead of the keyboard. No shortcuts are used.
- Positions of interface elements are looked up by name in the app window's accessibility tree
  (UI Automation, tools/uia-dump.ps1).
"""
import ctypes
import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import time
from ctypes import wintypes as wt
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import winproc as sl  # noqa: E402

HERE = Path(__file__).resolve().parent
IDLE_NEED = float(os.environ.get("TAKT_UI_IDLE_NEED", "30"))
u32, k32 = sl.u32, sl.k32
u32.WindowFromPoint.argtypes = [wt.POINT]
u32.WindowFromPoint.restype = wt.HWND
u32.GetAncestor.argtypes = [wt.HWND, wt.UINT]
u32.GetAncestor.restype = wt.HWND
u32.SendMessageW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
u32.SendMessageW.restype = ctypes.c_ssize_t
u32.SetWindowPos.argtypes = [wt.HWND, wt.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, wt.UINT]


class LASTINPUTINFO(ctypes.Structure):
    _fields_ = [("cbSize", wt.UINT), ("dwTime", wt.DWORD)]


class MOUSEINPUT(ctypes.Structure):
    _fields_ = [("dx", ctypes.c_long), ("dy", ctypes.c_long), ("mouseData", wt.DWORD), ("dwFlags", wt.DWORD),
                ("time", wt.DWORD), ("dwExtraInfo", ctypes.c_size_t)]


class KEYBDINPUT(ctypes.Structure):
    _fields_ = [("wVk", wt.WORD), ("wScan", wt.WORD), ("dwFlags", wt.DWORD), ("time", wt.DWORD), ("dwExtraInfo", ctypes.c_size_t)]


class _U(ctypes.Union):
    _fields_ = [("mi", MOUSEINPUT), ("ki", KEYBDINPUT), ("pad", ctypes.c_byte * 32)]


class INPUT(ctypes.Structure):
    _fields_ = [("type", wt.DWORD), ("u", _U)]


class Abort(Exception):
    pass


def idle_seconds():
    li = LASTINPUTINFO()
    li.cbSize = ctypes.sizeof(li)
    u32.GetLastInputInfo(ctypes.byref(li))
    return ((k32.GetTickCount() - li.dwTime) & 0xFFFFFFFF) / 1000


def last_input_tick():
    li = LASTINPUTINFO()
    li.cbSize = ctypes.sizeof(li)
    u32.GetLastInputInfo(ctypes.byref(li))
    return li.dwTime


def cursor():
    p = wt.POINT()
    u32.GetCursorPos(ctypes.byref(p))
    return p.x, p.y


def window_pid(hwnd):
    pid = wt.DWORD()
    u32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
    return pid.value

# Buttons whose names for screen readers changed later: (old name, role) → start of the new name (same role)
RENAMED = {**{(x, "Button"): x + " (" for x in ("시작", "일시정지", "재개", "초기화", "계속하기", "버리기", "실행 취소")},
           **{(x, "Button"): x + ": " for x in ("위로", "아래로", "수정", "삭제", "할당", "기록 삭제")},
           ("완료", "CheckBox"): "완료: ", ("변경", "Button"): "할당 변경: ",
           ("기록", "Button"): "기록 화면", ("설정", "Button"): "설정 화면", ("할 일", "Button"): "할 일 화면으로"}


class Session:
    def __init__(self, exe, shots):
        self.exe = exe
        self.shots = Path(shots)
        self.data = Path(tempfile.mkdtemp(prefix="takt-ui-"))
        self.probe_path = self.data / "probe.json"
        self.proc = None
        self.hwnd = None
        self.last_pos = None
        self.our_tick = None  # when the test last sent input (GetTickCount)
        self.focus_lost = []  # each time the foreground window was lost without user input
        self.steps = []
        self.home = cursor()

    # ---- Process ----
    def launch(self, *args):
        env = dict(os.environ, TAKT_PROBE=str(self.probe_path))
        if self.probe_path.exists():
            self.probe_path.unlink()
        self.proc = subprocess.Popen([self.exe, "--data", str(self.data), *args], env=env)
        self.wait(lambda p: p.get("startup_ms", -1) > 0, 10, "startup")
        self.hwnd = self.find_main()

    def second(self, *args):
        t0 = time.perf_counter()
        r = subprocess.run([self.exe, "--data", str(self.data), *args], timeout=15)
        return round((time.perf_counter() - t0) * 1000), r.returncode

    def find_main(self):
        t0 = time.time()
        while time.time() - t0 < 5:
            for w in sl.windows([self.proc.pid], visible_only=False):
                if w["title"].endswith(sl.APP_NAME) and w["class"] != "#32768":
                    return w["hwnd"]
            time.sleep(0.1)
        raise Abort("app window not found")

    def probe(self):
        for _ in range(20):
            try:
                return json.loads(self.probe_path.read_text(encoding="utf-8"))
            except Exception:
                time.sleep(0.05)
        return {}

    def wait(self, cond, timeout=5.0, what=""):
        t0 = time.time()
        p = {}
        while time.time() - t0 < timeout:
            self.check_user()
            p = self.probe()
            try:
                if p and cond(p):
                    return p
            except (KeyError, IndexError, TypeError):
                pass
            time.sleep(0.1)
        raise Abort(f"the expected state did not arrive: {what} / last state {json.dumps(p, ensure_ascii=False)[:400]}")

    def db(self, sql):
        c = sqlite3.connect(f"file:{self.data / 'takt.db'}?mode=ro", uri=True)
        try:
            return c.execute(sql).fetchall()
        finally:
            c.close()

    # ---- Interface elements ----
    def elements(self):
        out = []
        for w in sl.windows([self.proc.pid]):
            r = subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(HERE / "uia-dump.ps1"), "-Hwnd", str(w["hwnd"])],
                               capture_output=True, timeout=30)
            txt = r.stdout.decode("utf-8", "replace").strip()
            if not txt:
                continue
            items = json.loads(txt)
            if isinstance(items, dict):
                items = [items]
            out += [i for i in items if not i.get("off")]
        return out

    def find(self, name, typ=None, prefix=False, within=None, nth=0):
        if (name, typ) in RENAMED:
            name, prefix = RENAMED[(name, typ)], True
        elif typ == "TabItem":
            prefix = True  # the selected tab has ", 선택됨" appended to its name
        els = [e for e in self.elements()
               if (e["name"].startswith(name) if prefix else e["name"] == name)
               and (typ is None or e["type"].endswith(typ))
               and (within is None or within[0] <= e["y"] + e["h"] / 2 <= within[1])]
        els.sort(key=lambda e: (e["y"], e["x"]))
        if len(els) <= nth:
            raise Abort(f"interface element not found: {name} ({typ})")
        return els[nth]

    def row_band(self, title):
        e = self.find(title, "Text")
        mid = e["y"] + e["h"] / 2
        return (mid - 40, mid + 40), e

    # ---- Input ----
    def sent(self):
        self.our_tick = k32.GetTickCount()

    def check_user(self):
        """If there was input (key, mouse, touch) after what the test sent, take it that the user is back and stop."""
        if self.our_tick is not None and ((last_input_tick() - self.our_tick) & 0xFFFFFFFF) < 0x7FFFFFFF \
                and ((last_input_tick() - self.our_tick) & 0xFFFFFFFF) > 150:
            raise Abort("stopped: user input detected (keyboard or mouse)")
        if self.last_pos is not None and cursor() != self.last_pos:
            raise Abort("the mouse moved (stopped: the user appears to be back)")

    def guard_point(self, x, y):
        self.check_user()
        fg = u32.GetForegroundWindow()
        if window_pid(fg) != self.proc.pid:
            # Another program's window came to the front without user input (a notification, for example): only while
            # the user is idle, and at most 3 times, click an empty spot of the app window to take the foreground back.
            title = ctypes.create_unicode_buffer(256)
            cls = ctypes.create_unicode_buffer(128)
            u32.GetWindowTextW(fg, title, 256)
            u32.GetClassNameW(fg, cls, 128)
            self.focus_lost.append({"class": cls.value, "title": title.value[:60], "at": time.strftime("%H:%M:%S"),
                                    "step": len(self.steps), "probe_time": self.probe().get("time")})
            self.check_user()  # stops here if there was user input
            if len(self.focus_lost) > 3:
                raise Abort(f"the foreground window is not the app ({cls.value} '{title.value[:40]}')")
            time.sleep(1.0)
            self.check_user()
            self.activate()
            self.check_user()
        root = u32.GetAncestor(u32.WindowFromPoint(wt.POINT(int(x), int(y))), 2)
        if window_pid(root) != self.proc.pid:
            raise Abort("the point to click is not in an app window")

    def move(self, x, y):
        u32.SetCursorPos(int(x), int(y))
        time.sleep(0.03)
        i = INPUT()
        i.type = 0
        i.u.mi = MOUSEINPUT(1, 0, 0, 0x0001, 0, 0)  # MOVE (relative, 1px) → makes sure the window learns the mouse moved
        u32.SendInput(1, ctypes.byref(i), ctypes.sizeof(i))
        time.sleep(0.03)
        i.u.mi = MOUSEINPUT(-1, 0, 0, 0x0001, 0, 0)
        u32.SendInput(1, ctypes.byref(i), ctypes.sizeof(i))
        self.sent()
        time.sleep(0.15)
        self.last_pos = cursor()

    def click_xy(self, x, y, after=0.35):
        self.guard_point(x, y)
        self.move(x, y)
        self.guard_point(x, y)
        for flag in (0x0002, 0x0004):  # LEFTDOWN, LEFTUP
            i = INPUT()
            i.type = 0
            i.u.mi = MOUSEINPUT(0, 0, 0, flag, 0, 0)
            u32.SendInput(1, ctypes.byref(i), ctypes.sizeof(i))
            self.sent()
            time.sleep(0.04)
        time.sleep(after)
        self.last_pos = cursor()

    def click(self, name, typ=None, **kw):
        e = self.find(name, typ, **kw)
        self.click_xy(e["x"] + e["w"] / 2, e["y"] + e["h"] / 2)
        return e

    def hover(self, e):
        self.guard_point(e["x"] + e["w"] / 2, e["y"] + e["h"] / 2)
        self.move(e["x"] + e["w"] / 2, e["y"] + e["h"] / 2)

    def type_text(self, text):
        for ch in text:
            if window_pid(u32.GetForegroundWindow()) != self.proc.pid:
                raise Abort("the foreground window changed while typing")
            self.check_user()
            for up in (False, True):
                i = INPUT()
                i.type = 1
                i.u.ki = KEYBDINPUT(0, ord(ch), 0x0004 | (0x0002 if up else 0), 0, 0)  # KEYEVENTF_UNICODE
                u32.SendInput(1, ctypes.byref(i), ctypes.sizeof(i))
                self.sent()
                time.sleep(0.02)
            time.sleep(0.03)
        time.sleep(0.2)

    def click_close_button(self):
        """Really clicks Close (X) in the window's title bar. First asks the window whether that point is the Close button."""
        r = wt.RECT()
        ctypes.windll.dwmapi.DwmGetWindowAttribute(self.hwnd, 9, ctypes.byref(r), ctypes.sizeof(r))
        scale = ctypes.windll.user32.GetDpiForWindow(self.hwnd) / 96
        x, y = r.right - int(22 * scale), r.top + int(14 * scale)
        hit = u32.SendMessageW(self.hwnd, 0x0084, 0, (y << 16) | (x & 0xFFFF))  # WM_NCHITTEST
        if hit != 20:  # HTCLOSE
            raise Abort(f"not the position of the Close button (hit {hit})")
        self.click_xy(x, y, after=0.6)

    def activate(self):
        """Puts the app window on top and activates it with a real click where nothing can be pressed (the time left)."""
        u32.SetWindowPos(self.hwnd, wt.HWND(-1), 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010)
        time.sleep(0.3)
        e = self.find("남은 시간", prefix=True)
        x, y = e["x"] + e["w"] / 2, e["y"] + e["h"] / 2
        root = u32.GetAncestor(u32.WindowFromPoint(wt.POINT(int(x), int(y))), 2)
        if window_pid(root) != self.proc.pid:
            raise Abort("the app window is covered, so not clicking")
        self.last_pos = None
        self.move(x, y)
        for flag in (0x0002, 0x0004):
            i = INPUT()
            i.type = 0
            i.u.mi = MOUSEINPUT(0, 0, 0, flag, 0, 0)
            u32.SendInput(1, ctypes.byref(i), ctypes.sizeof(i))
            self.sent()
            time.sleep(0.04)
        time.sleep(0.4)
        if u32.GetForegroundWindow() != self.hwnd:
            raise Abort("clicked, but the app window did not come to the foreground")
        self.last_pos = cursor()

    def shot(self, name):
        path = self.shots / f"{name}.png"
        sl.capture(self.hwnd, path)
        try:
            from PIL import Image
            r, f = wt.RECT(), wt.RECT()
            u32.GetWindowRect(self.hwnd, ctypes.byref(r))
            ctypes.windll.dwmapi.DwmGetWindowAttribute(self.hwnd, 9, ctypes.byref(f), ctypes.sizeof(f))
            Image.open(path).crop((f.left - r.left, f.top - r.top, f.right - r.left, f.bottom - r.top)).save(path)
        except Exception:
            pass

    def step(self, name, ok, **info):
        self.steps.append({"step": name, "ok": bool(ok), **info})
        print(("PASS " if ok else "FAIL ") + name, json.dumps(info, ensure_ascii=False)[:300], flush=True)
        if not ok:
            raise Abort("check failed: " + name)

    def finish(self):
        try:
            if self.hwnd:
                u32.SetWindowPos(self.hwnd, wt.HWND(-2), 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010)  # release always-on-top
        except Exception:
            pass
        if self.proc and self.proc.poll() is None:
            subprocess.run([self.exe, "--data", str(self.data), "--cmd", "quit"], timeout=15)
            try:
                self.proc.wait(timeout=10)
            except Exception:
                self.proc.kill()
        u32.SetCursorPos(*self.home)


def task(p, title):
    for t in p["tasks"]:
        if t["title"] == title:
            return t
    return None


def scenario(s: Session):
    s.launch()
    s.activate()
    p = s.probe()
    # ---- First screen and start ----
    s.step("First screen: Focus, ready, 25:00; can start without a task",
           p["mode"] == "focus" and p["status"] == "ready" and p["time"] == "25:00"
           and "할 일 없음" in p["session_target"], time=p["time"])
    s.shot("ui-01-first")
    s.click("시작", "Button")
    p = s.wait(lambda p: p["status"] == "running", 3, "start")
    s.step("One click on Start runs a 25-minute focus session", p["mode"] == "focus" and p["remaining_ms"] > 24 * 60_000)
    # ---- Pause and resume ----
    s.click("일시정지", "Button")
    p1 = s.wait(lambda p: p["status"] == "paused", 3, "pause")
    time.sleep(1.5)
    p2 = s.probe()
    s.step("The time does not go down while paused", p1["time"] == p2["time"], time=p2["time"])
    s.click("재개", "Button")
    s.wait(lambda p: p["status"] == "running", 3, "resume")
    # ---- Reset during a running focus session (P-03, D-16) ----
    s.click("초기화", "Button")
    p = s.wait(lambda p: p["confirm"] != "", 3, "confirmation prompt")
    s.step("Reset during a running focus session → confirmation prompt at the bottom of the window, the timer keeps running",
           p["status"] == "running"
           and p["confirm"] == "진행 중인 집중을 버릴까요? 이 세션은 기록되지 않습니다.", confirm=p["confirm"])
    s.shot("ui-02-confirm")
    s.click("계속하기", "Button")
    p = s.wait(lambda p: p["confirm"] == "", 3, "keep going")
    s.step("Keep going → the session runs on as it was", p["status"] == "running")
    s.click("초기화", "Button")
    s.wait(lambda p: p["confirm"] != "", 3)
    s.click("버리기", "Button")
    p = s.wait(lambda p: p["status"] == "ready", 3, "discard")
    s.step("Discard → ready, no record", p["time"] == "25:00" and s.db("SELECT COUNT(*) FROM focus_records")[0][0] == 0)
    # ---- Length of this session only (D-06) ----
    minus = s.find("이번 세션 1분 줄이기", "Button")
    for _ in range(24):
        s.click_xy(minus["x"] + minus["w"] / 2, minus["y"] + minus["h"] / 2, after=0.08)
    p = s.wait(lambda p: p["time"] == "01:00", 3, "set to 1 minute")
    s.step("This session only: down to 1 minute (− 24 times) (D-06)", True, time=p["time"])
    s.shot("ui-03-length")
    s.click("기본으로", "Button")
    s.wait(lambda p: p["time"] == "25:00", 3, "use default")
    for _ in range(24):
        s.click_xy(minus["x"] + minus["w"] / 2, minus["y"] + minus["h"] / 2, after=0.08)
    s.wait(lambda p: p["time"] == "01:00", 3)
    s.step("Use default → 25:00, then 1 minute again (D-06)",
           s.db("SELECT value FROM settings WHERE key='timer.focus_ms'") in ([], [("1500000",)]))
    # ---- Adding tasks ----
    for title in ["보고서 쓰기", "메일 정리", "회의 준비"]:
        s.click("할 일 추가 (Enter)", "Edit")
        s.type_text(title)
        s.click("추가", "Button")
        s.wait(lambda p, t=title: task(p, t) is not None, 3, "add " + title)
    p = s.probe()
    s.step("Three tasks added (Korean titles)", [t["title"] for t in p["tasks"]] == ["보고서 쓰기", "메일 정리", "회의 준비"])
    # Select (D-02)
    s.click("보고서 쓰기", "Text")
    p = s.wait(lambda p: task(p, "보고서 쓰기")["selected"], 3, "select")
    s.step("Clicking a task picks it for this session", p["session_target"] == "이번 세션 → 보고서 쓰기")
    # Reorder
    band, _ = s.row_band("보고서 쓰기")
    s.click("아래로", "Button", within=band)
    p = s.wait(lambda p: [t["title"] for t in p["tasks"]][1] == "보고서 쓰기", 3, "move down")
    s.step("Reorder: move down", [t["title"] for t in p["tasks"]] == ["메일 정리", "보고서 쓰기", "회의 준비"])
    band, _ = s.row_band("보고서 쓰기")
    s.click("위로", "Button", within=band)
    p = s.wait(lambda p: p["tasks"][0]["title"] == "보고서 쓰기", 3, "move up")
    s.step("Reorder: move up", True)
    # Edit: title and number of estimated sessions
    band, _ = s.row_band("보고서 쓰기")
    s.click("수정", "Button", within=band)
    s.wait(lambda p: p["editing"], 3, "editing starts")
    s.type_text("보고서 초안")  # the edit field opens with everything selected → typing replaces it
    s.click("예상 세션 늘리기", "Button")
    s.click("예상 세션 늘리기", "Button")
    s.shot("ui-04-edit")
    s.click("저장", "Button")
    p = s.wait(lambda p: not p["editing"], 3, "save")
    t = task(p, "보고서 초안")
    s.step("Edit: new title + 2 estimated sessions", t is not None and t["progress"] == "0 / 2" and t["selected"], task=t)
    # ---- 1-minute focus session: close and reopen the window while it runs ----
    s.click("시작", "Button")
    s.wait(lambda p: p["status"] == "running", 3)
    started = time.time()
    s.shot("ui-05-running")
    s.click_close_button()
    p = s.wait(lambda p: p["notice"] != "", 3, "first-close notice")
    s.step("First close: tray notice inside the window, the window stays (P-12)", p["visible"] and "트레이" in p["notice"])
    s.shot("ui-06-close-hint")
    s.click("트레이로 숨기기", "Button")
    p = s.wait(lambda p: not p["visible"], 3, "hidden")
    s.step("Closing the window hides it to the tray; process and timer keep running", s.proc.poll() is None and p["status"] == "running")
    time.sleep(2)
    ms, rc = s.second()
    p = s.wait(lambda p: p["visible"], 3, "reopen")
    s.step("Starting the app a second time shows the existing window again, same state (P-13)",
           p["status"] == "running" and p["mode"] == "focus",
           second_instance_ms=ms, rc=rc, time=p["time"])
    s.activate()
    s.click_close_button()
    p = s.wait(lambda p: not p["visible"], 3, "second close")
    s.step("From the second close on, the window hides right away", p["notice"] == "" or "트레이" not in p["notice"])
    # The session ends while hidden → the tray icon changes shape (D-08)
    rest = 62 - (time.time() - started)
    if rest > 0:
        time.sleep(rest)
    p = s.wait(lambda p: p["mode"] == "short_break", 10, "ended while hidden")
    s.step("Ended while hidden: short break ready, tray icon in its 'finished' shape (D-08)",
           p["status"] == "ready" and p["tray_done"], tray_tip=p["tray_tip"])
    s.second()
    p = s.wait(lambda p: p["visible"], 3)
    s.activate()
    p = s.probe()
    t = task(p, "보고서 초안")
    s.step("The selected task gets 1 session and 1 minute; opening the window restores the icon",
           t["progress"] == "1 / 2" and t["time"] == "1분" and not p["tray_done"],
           task=t, status_line=p.get("title"))
    s.shot("ui-07-completed")
    # ---- Delete and undo ----
    band, txt = s.row_band("메일 정리")
    s.hover(txt)
    s.click("삭제", "Button", within=band)
    p = s.wait(lambda p: p["undo"] != "", 3, "delete")
    s.step("Delete a task → undo line", task(p, "메일 정리") is None, undo=p["undo"])
    s.shot("ui-08-undo")
    s.click("실행 취소", "Button")
    p = s.wait(lambda p: task(p, "메일 정리") is not None, 3, "undo")
    s.step("Undo → the task is back", p["undo"] == "")
    # ---- Marking a task done and the folded list of completed tasks ----
    band, _ = s.row_band("회의 준비")
    s.click("완료", "CheckBox", within=band)
    p = s.wait(lambda p: task(p, "회의 준비") is None, 3, "mark done")
    s.step("A completed task is hidden from the list", any(t["title"] == "회의 준비" for t in p["done_tasks"]) and not p["show_done"])
    s.click("완료한 할 일", "Button", prefix=True)
    p = s.wait(lambda p: p["show_done"], 3, "unfold")
    s.step("The completed tasks can be unfolded", True)
    s.shot("ui-09-done-shown")
    # ---- History screen (D-09) ----
    s.click("기록", "Button", prefix=True)
    s.wait(lambda p: p["page"] == 1, 3)
    s.click("전체", "TabItem")
    p = s.wait(lambda p: len(p["records"]) == 1, 3, "all records")
    s.step("History screen: newest first, the assigned record is shown", p["records"][0]["task"] == "보고서 초안")
    s.click("변경", "Button")
    time.sleep(0.5)
    s.shot("ui-10-assign-popup")
    s.click("회의 준비 (완료)", "Button")
    p = s.wait(lambda p: p["records"][0]["task"] == "회의 준비", 3, "change task")
    rows = s.db("SELECT t.title, COUNT(r.id) FROM tasks t LEFT JOIN focus_records r ON r.task_id = t.id AND r.deleted_at_utc IS NULL GROUP BY t.id ORDER BY t.title")
    s.step("Changing a record's task afterwards moves the totals",
           dict(rows).get("회의 준비") == 1 and dict(rows).get("보고서 초안") == 0, counts=rows)
    s.click("변경", "Button")
    time.sleep(0.5)
    s.click("할당 해제", "Button")
    p = s.wait(lambda p: p["unassigned"] == 1, 3, "unassign")
    s.step("Unassign → 1 unassigned", p["records"][0]["task"] == "미할당")
    s.click("미할당만", "TabItem", prefix=True)
    p = s.wait(lambda p: len(p["records"]) == 1, 3)
    s.click("할당", "Button")
    time.sleep(0.5)
    s.click("보고서 초안", "Button")
    p = s.wait(lambda p: p["unassigned"] == 0, 3, "unassigned → assigned")
    s.step("An unassigned record can be assigned afterwards", len(p["records"]) == 0)
    s.click("전체", "TabItem")
    s.wait(lambda p: len(p["records"]) == 1, 3)
    s.shot("ui-11-records")
    s.click("기록 삭제", "Button")
    p = s.wait(lambda p: len(p["records"]) == 0 and p["undo"] != "", 3, "delete record")
    s.step("Delete a record → undo line (D-09)", True, undo=p["undo"])
    s.click("실행 취소", "Button")
    p = s.wait(lambda p: len(p["records"]) == 1, 3, "restore record")
    s.step("Undo → the record is back (D-09)", True)
    # ---- Settings ----
    s.click("설정", "Button")
    s.wait(lambda p: p["page"] == 2, 3)
    dec = s.find("집중 길이 줄이기", "Button")
    for _ in range(20):
        s.click_xy(dec["x"] + dec["w"] / 2, dec["y"] + dec["h"] / 2, after=0.08)
    time.sleep(0.4)
    s.click("집중이 끝나면 휴식을 자동으로 시작", "CheckBox")
    time.sleep(0.4)
    st = dict(s.db("SELECT key, value FROM settings"))
    s.step("Settings: focus 5 minutes, auto-start of breaks on (saved)",
           st.get("timer.focus_ms") == "300000" and st.get("timer.auto_start_breaks") in ("1", "true"), settings=st)
    s.shot("ui-12-settings")
    s.click("할 일", "Button")
    # ---- Cycle display ----
    p = s.probe()
    s.step("Cycle display shows 1 / 4", p["cycle"] == "1 / 4")
    s.click("순환", "Button", prefix=True)
    p = s.wait(lambda p: p["cycle"] == "0 / 4", 3, "cycle 0")
    s.step("Clicking the cycle display sets it to 0", True)
    # ---- Switching modes; the new focus length applies ----
    s.click("집중", "TabItem")
    p = s.wait(lambda p: p["mode"] == "focus", 3, "to Focus")
    s.step("Focus is ready at 5 minutes", p["time"] == "05:00" and p["confirm"] == "", time=p["time"])
    # ---- Quit while running → start again ----
    s.click("시작", "Button")
    s.wait(lambda p: p["status"] == "running", 3)
    time.sleep(3)
    s.second("--cmd", "quit")  # the same action as "Quit" in the tray menu
    s.proc.wait(timeout=10)
    saved = s.db("SELECT status, remaining_ms FROM timer_state")[0]
    time.sleep(2)
    s.launch()
    p = s.probe()
    s.step("Quit while running → on restart, paused with the same time left", saved[0] == "paused" and p["status"] == "paused"
           and abs(p["remaining_ms"] - saved[1]) < 50 and p["notice"] == "", saved=saved, time=p["time"])
    s.hwnd = s.find_main()
    s.activate()
    s.shot("ui-13-restored")
    s.click("재개", "Button")
    s.wait(lambda p: p["status"] == "running", 3)
    s.step("Resume", True)


def main():
    exe, dest, shots = sys.argv[1], sys.argv[2], sys.argv[3]
    max_wait = float(sys.argv[4]) if len(sys.argv) > 4 else 1800
    Path(shots).mkdir(parents=True, exist_ok=True)
    r = {"exe": exe, "started": time.strftime("%Y-%m-%d %H:%M:%S")}
    t0 = time.time()
    while idle_seconds() < IDLE_NEED:
        if time.time() - t0 > max_wait:
            r["result"] = "not_run"
            r["reason"] = f"{int(max_wait)} seconds passed with the user still using the PC, so the test was not started"
            Path(dest).write_text(json.dumps(r, ensure_ascii=False, indent=1), encoding="utf-8")
            print(r["reason"])
            return
        time.sleep(2)
    r["waited_s"] = round(time.time() - t0)
    s = Session(exe, shots)
    try:
        scenario(s)
        r["result"] = "pass"
    except Abort as e:
        r["result"] = "aborted"
        r["reason"] = str(e)
        print("Aborted:", e)
    except Exception as e:  # error in the test tool
        import traceback
        r["result"] = "error"
        r["reason"] = traceback.format_exc()
        print(r["reason"])
    finally:
        s.finish()
    r["steps"] = s.steps
    r["focus_lost"] = s.focus_lost
    r["ended"] = time.strftime("%Y-%m-%d %H:%M:%S")
    Path(dest).write_text(json.dumps(r, ensure_ascii=False, indent=1), encoding="utf-8")


if __name__ == "__main__":
    main()
