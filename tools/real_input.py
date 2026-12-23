"""Helpers for tests that drive the app with the real mouse and keyboard (SendInput).

Safeguards
- A test starts only while nobody is using the PC (IDLE_NEED seconds since the last input) and stops as soon as
  user input is detected.
- Before every click, check that the app is the foreground window and that the window under the point belongs
  to the app. If not, stop without clicking.
- No other program's window is touched. Click positions are looked up by name in the app's accessibility tree
  (UI Automation, read-only).
"""
import ctypes, json, subprocess, sys, time
from ctypes import wintypes as wt
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import winproc as sl  # noqa: E402

u32, k32 = sl.u32, sl.k32
IDLE_NEED = 90
UIA = str(Path(__file__).resolve().parent / "uia.ps1")


class LASTINPUTINFO(ctypes.Structure):
    _fields_ = [("cbSize", wt.UINT), ("dwTime", wt.DWORD)]


class MOUSEINPUT(ctypes.Structure):
    _fields_ = [("dx", wt.LONG), ("dy", wt.LONG), ("mouseData", wt.DWORD), ("dwFlags", wt.DWORD), ("time", wt.DWORD), ("dwExtraInfo", ctypes.c_size_t)]


class KEYBDINPUT(ctypes.Structure):
    _fields_ = [("wVk", wt.WORD), ("wScan", wt.WORD), ("dwFlags", wt.DWORD), ("time", wt.DWORD), ("dwExtraInfo", ctypes.c_size_t)]


class _U(ctypes.Union):
    _fields_ = [("mi", MOUSEINPUT), ("ki", KEYBDINPUT), ("pad", ctypes.c_byte * 32)]


class INPUT(ctypes.Structure):
    _fields_ = [("type", wt.DWORD), ("u", _U)]


u32.WindowFromPoint.argtypes = [wt.POINT]
u32.WindowFromPoint.restype = wt.HWND
u32.GetAncestor.argtypes = [wt.HWND, wt.UINT]
u32.GetAncestor.restype = wt.HWND


class Abort(Exception):
    pass


def idle_seconds():
    l = LASTINPUTINFO()
    l.cbSize = ctypes.sizeof(l)
    u32.GetLastInputInfo(ctypes.byref(l))
    return ((k32.GetTickCount() - l.dwTime) & 0xFFFFFFFF) / 1000


def pid_of(hwnd):
    pid = wt.DWORD()
    u32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
    return pid.value


class Mouse:
    def __init__(self, app):
        self.app = app
        self.last_input = time.time()

    def check_user(self):
        # Stop if there was other input (= the user) after the last input we sent.
        if idle_seconds() + 0.7 < time.time() - self.last_input:
            raise Abort("stopped: user input detected")

    def guard_point(self, x, y):
        self.check_user()
        if pid_of(u32.GetForegroundWindow()) != self.app.pid:
            raise Abort("the foreground window is not the app, so not clicking")
        root = u32.GetAncestor(u32.WindowFromPoint(wt.POINT(int(x), int(y))), 2)
        if pid_of(root) != self.app.pid:
            raise Abort(f"({x},{y}) is not in an app window, so not clicking")

    def click(self, x, y, guard=True):
        if guard:
            self.guard_point(x, y)
        u32.SetCursorPos(int(x), int(y))
        time.sleep(0.06)
        for flag in (0x0002, 0x0004):  # LEFTDOWN, LEFTUP
            i = INPUT()
            i.type = 0
            i.u.mi = MOUSEINPUT(0, 0, 0, flag, 0, 0)
            u32.SendInput(1, ctypes.byref(i), ctypes.sizeof(i))
            time.sleep(0.04)
        self.last_input = time.time()
        time.sleep(0.35)

    def keys(self, names):
        """Presses physical keys (scan codes): they are composed if the Korean input method is on."""
        for n in names:
            self.check_user()
            if pid_of(u32.GetForegroundWindow()) != self.app.pid:
                raise Abort("the foreground window is not the app, so not typing")
            for up in (0, 0x0002):
                i = INPUT()
                i.type = 1
                i.u.ki = KEYBDINPUT(0, SCAN[n], 0x0008 | up, 0, 0)  # KEYEVENTF_SCANCODE
                u32.SendInput(1, ctypes.byref(i), ctypes.sizeof(i))
                time.sleep(0.03)
            self.last_input = time.time()
            time.sleep(0.06)

    def type_text(self, text):
        """Types only the characters of a title with the keyboard (direct Unicode input: the input method state does not matter)."""
        self.check_user()
        if pid_of(u32.GetForegroundWindow()) != self.app.pid:
            raise Abort("the foreground window is not the app, so not typing")
        for ch in text:
            for up in (0, 0x0002):
                i = INPUT()
                i.type = 1
                i.u.ki = KEYBDINPUT(0, ord(ch), 0x0004 | up, 0, 0)  # KEYEVENTF_UNICODE
                u32.SendInput(1, ctypes.byref(i), ctypes.sizeof(i))
                time.sleep(0.02)
        self.last_input = time.time()
        time.sleep(0.3)


SCAN = {"esc": 0x01, "ctrl": 0x1D, "enter": 0x1C, "space": 0x39}
for start, row in ((0x10, "qwertyuiop"), (0x1E, "asdfghjkl"), (0x2C, "zxcvbnm")):
    for i, ch in enumerate(row):
        SCAN[ch] = start + i

imm32 = ctypes.WinDLL("imm32")
imm32.ImmGetDefaultIMEWnd.restype = wt.HWND
imm32.ImmGetDefaultIMEWnd.argtypes = [wt.HWND]


def ime_set_hangul(on=True):
    """Switches the input method of the foreground window (the app) to Hangul or English (sent to the app window only)."""
    return ime_set(on, 1 if on else 0)


def ime_set(on, conversion):
    """Turns the input method of the foreground window (the app) on or off and sets its conversion mode (IME_CMODE_*)."""
    hw = imm32.ImmGetDefaultIMEWnd(u32.GetForegroundWindow())
    if not hw:
        return False
    r = ctypes.c_size_t()
    u32.SendMessageTimeoutW(hw, 0x283, 0x006, int(bool(on)), 2, 500, ctypes.byref(r))  # IMC_SETOPENSTATUS
    u32.SendMessageTimeoutW(hw, 0x283, 0x002, conversion, 2, 500, ctypes.byref(r))  # IMC_SETCONVERSIONMODE
    time.sleep(0.15)
    return True


def uia(pid):
    handles = [str(w["hwnd"]) for w in sl.windows([pid])]
    out = subprocess.run(["powershell", "-NoProfile", "-File", UIA, str(pid), *handles], capture_output=True, timeout=60)
    txt = out.stdout.decode("utf-8", "replace").strip()
    if not txt:
        return []
    d = json.loads(txt)
    return d if isinstance(d, list) else [d]


def find(pid, name, typ=None, nth=0, contains=False, retries=3):
    for _ in range(retries):
        els = [e for e in uia(pid) if (name in (e["name"] or "") if contains else e["name"] == name)
               and (typ is None or e["type"].endswith(typ))]
        if len(els) > nth:
            e = els[nth]
            return e["x"] + e["w"] // 2, e["y"] + e["h"] // 2, e
        time.sleep(0.4)
    raise Abort(f"could not find '{name}' on the screen")


def activate(a, m, anchor="집중 · 준비"):
    """Puts the app window on top for a moment and activates it with a real click on an empty spot (the anchor text).
    Only the app's own window is changed."""
    mw = a.main_window()
    hwnd = mw["hwnd"]
    flags = 0x0001 | 0x0002 | 0x0010
    u32.SetWindowPos(hwnd, wt.HWND(-1), 0, 0, 0, 0, flags)
    time.sleep(0.3)
    x, y, _ = find(a.pid, anchor)
    root = u32.GetAncestor(u32.WindowFromPoint(wt.POINT(x, y)), 2)
    if root != hwnd:
        u32.SetWindowPos(hwnd, wt.HWND(-2), 0, 0, 0, 0, flags)
        raise Abort("the app window is covered, so not clicking")
    m.check_user()
    m.click(x, y, guard=False)
    u32.SetWindowPos(hwnd, wt.HWND(-2), 0, 0, 0, 0, flags)
    time.sleep(0.3)
    if u32.GetForegroundWindow() != hwnd:
        raise Abort("clicked, but the app window did not come to the foreground")
