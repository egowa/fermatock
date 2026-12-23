"""Windows process and window helpers shared by the test and measurement tools (standard library + ctypes; Pillow only for screenshots).

- They handle only processes they started. When ending one, they end only the PID they started and its children.
- They send no global keyboard or mouse input. Window messages go only to windows they opened.
"""
import ctypes
import ctypes.wintypes as wt
import os
import re
from pathlib import Path
import time
from pathlib import Path

# The test tools compare interface text in Korean, so the app starts in Korean whatever the system language is
# (set TAKT_LANG=en to see it in English).
# The languages the app has (same order as takt_core::Lang::ALL).
LANGS = ("ko", "en", "ja", "zh-CN", "zh-TW")
os.environ.setdefault("TAKT_LANG", "ko")

_env = (Path(__file__).resolve().parents[1] / ".cargo" / "config.toml").read_text(encoding="utf-8")


def env(key):
    """A value from [env] in .cargo/config.toml."""
    return re.search(rf'^{key} = "([^"]*)"', _env, re.M)[1]


# The app name, and the name used for the data folder and the autostart entry
APP_NAME, APP_ID = env("APP_NAME"), env("APP_ID")

k32 = ctypes.WinDLL("kernel32", use_last_error=True)
u32 = ctypes.WinDLL("user32", use_last_error=True)
psapi = ctypes.WinDLL("psapi", use_last_error=True)
gdi32 = ctypes.WinDLL("gdi32", use_last_error=True)

# ---------- Process tree ----------

TH32CS_SNAPPROCESS = 0x2
PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
PROCESS_TERMINATE = 0x1
SYNCHRONIZE = 0x100000


class PROCESSENTRY32W(ctypes.Structure):
    _fields_ = [("dwSize", wt.DWORD), ("cntUsage", wt.DWORD), ("th32ProcessID", wt.DWORD),
                ("th32DefaultHeapID", ctypes.c_size_t), ("th32ModuleID", wt.DWORD),
                ("cntThreads", wt.DWORD), ("th32ParentProcessID", wt.DWORD),
                ("pcPriClassBase", ctypes.c_long), ("dwFlags", wt.DWORD),
                ("szExeFile", ctypes.c_wchar * 260)]


class PMC_EX2(ctypes.Structure):
    _fields_ = [("cb", wt.DWORD), ("PageFaultCount", wt.DWORD),
                ("PeakWorkingSetSize", ctypes.c_size_t), ("WorkingSetSize", ctypes.c_size_t),
                ("QuotaPeakPagedPoolUsage", ctypes.c_size_t), ("QuotaPagedPoolUsage", ctypes.c_size_t),
                ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t), ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
                ("PagefileUsage", ctypes.c_size_t), ("PeakPagefileUsage", ctypes.c_size_t),
                ("PrivateUsage", ctypes.c_size_t), ("PrivateWorkingSetSize", ctypes.c_size_t),
                ("SharedCommitUsage", ctypes.c_ulonglong)]


k32.CreateToolhelp32Snapshot.restype = wt.HANDLE
k32.OpenProcess.restype = wt.HANDLE
k32.OpenProcess.argtypes = [wt.DWORD, wt.BOOL, wt.DWORD]
k32.CloseHandle.argtypes = [wt.HANDLE]
k32.GetProcessTimes.argtypes = [wt.HANDLE] + [ctypes.POINTER(wt.FILETIME)] * 4
k32.Process32FirstW.argtypes = [wt.HANDLE, ctypes.POINTER(PROCESSENTRY32W)]
k32.Process32NextW.argtypes = [wt.HANDLE, ctypes.POINTER(PROCESSENTRY32W)]
k32.TerminateProcess.argtypes = [wt.HANDLE, wt.UINT]
k32.WaitForSingleObject.argtypes = [wt.HANDLE, wt.DWORD]
psapi.GetProcessMemoryInfo.argtypes = [wt.HANDLE, ctypes.c_void_p, wt.DWORD]


def _ft(ft):
    return (ft.dwHighDateTime << 32) | ft.dwLowDateTime


def snapshot():
    """{pid: (ppid, exe)}"""
    snap = k32.CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
    out = {}
    e = PROCESSENTRY32W()
    e.dwSize = ctypes.sizeof(e)
    ok = k32.Process32FirstW(snap, ctypes.byref(e))
    while ok:
        out[e.th32ProcessID] = (e.th32ParentProcessID, e.szExeFile)
        ok = k32.Process32NextW(snap, ctypes.byref(e))
    k32.CloseHandle(snap)
    return out


k32.QueryProcessCycleTime.argtypes = [wt.HANDLE, ctypes.POINTER(ctypes.c_uint64)]
k32.QueryThreadCycleTime.argtypes = [wt.HANDLE, ctypes.POINTER(ctypes.c_uint64)]
k32.GetCurrentThread.restype = wt.HANDLE

_CYCLES_PER_S = None


def cycles_per_second():
    """Conversion factor from CPU cycles to time. Keeps this thread busy for 0.5 s three times and uses the largest
    cycles ÷ elapsed time (the value drops when another thread preempts this one, so the maximum is the most accurate).
    The cycle counter (TSC) counts at a constant rate even when the CPU clock changes."""
    global _CYCLES_PER_S
    if _CYCLES_PER_S is None:
        best = 0.0
        th = k32.GetCurrentThread()
        for _ in range(3):
            c0 = ctypes.c_uint64(0); c1 = ctypes.c_uint64(0)
            k32.QueryThreadCycleTime(th, ctypes.byref(c0))
            t0 = time.perf_counter()
            while time.perf_counter() - t0 < 0.5:
                pass
            dt = time.perf_counter() - t0
            k32.QueryThreadCycleTime(th, ctypes.byref(c1))
            best = max(best, (c1.value - c0.value) / dt)
        _CYCLES_PER_S = best
    return _CYCLES_PER_S


def proc_info(pid):
    """Memory (bytes), CPU time (100 ns) and creation time. None if the process cannot be opened."""
    h = k32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
    if not h:
        return None
    try:
        c, x, kt, ut = wt.FILETIME(), wt.FILETIME(), wt.FILETIME(), wt.FILETIME()
        if not k32.GetProcessTimes(h, ctypes.byref(c), ctypes.byref(x), ctypes.byref(kt), ctypes.byref(ut)):
            return None
        m = PMC_EX2()
        m.cb = ctypes.sizeof(m)
        if not psapi.GetProcessMemoryInfo(h, ctypes.byref(m), m.cb):
            return None
        cyc = ctypes.c_uint64(0)
        k32.QueryProcessCycleTime(h, ctypes.byref(cyc))
        return {"pid": pid, "created": _ft(c), "cpu_100ns": _ft(kt) + _ft(ut), "cycles": cyc.value,
                "ws": m.WorkingSetSize, "private": m.PrivateUsage, "private_ws": m.PrivateWorkingSetSize}
    finally:
        k32.CloseHandle(h)


def tree(root_pid):
    """Info for root and its descendants. Processes created before their parent (a reused PID) are left out."""
    snap = snapshot()
    root = proc_info(root_pid)
    if root is None:
        return []
    root["exe"] = snap.get(root_pid, (0, "?"))[1]
    out, frontier = [root], [root]
    while frontier:
        parent = frontier.pop()
        for pid, (ppid, exe) in snap.items():
            if ppid == parent["pid"] and pid != parent["pid"] and all(p["pid"] != pid for p in out):
                info = proc_info(pid)
                if info and info["created"] >= parent["created"]:
                    info["exe"] = exe
                    out.append(info)
                    frontier.append(info)
    return out


def tree_totals(root_pid):
    t = tree(root_pid)
    mb = 1024 * 1024
    return {
        "procs": len(t),
        "private_mb": round(sum(p["private"] for p in t) / mb, 1),
        "ws_mb": round(sum(p["ws"] for p in t) / mb, 1),
        "private_ws_mb": round(sum(p["private_ws"] for p in t) / mb, 1),
        "cpu_ms": round(sum(p["cpu_100ns"] for p in t) / 10_000, 1),
        "cycles": sum(p["cycles"] for p in t),
        "by_exe": sorted({p["exe"] for p in t}),
        "detail": [{"pid": p["pid"], "exe": p["exe"], "private_mb": round(p["private"] / mb, 1),
                    "ws_mb": round(p["ws"] / mb, 1), "private_ws_mb": round(p["private_ws"] / mb, 1),
                    "cpu_ms": round(p["cpu_100ns"] / 10_000, 1)} for p in t],
    }


def alive(pid):
    h = k32.OpenProcess(SYNCHRONIZE, False, pid)
    if not h:
        return False
    r = k32.WaitForSingleObject(h, 0)
    k32.CloseHandle(h)
    return r == 0x102  # WAIT_TIMEOUT


def kill_tree(root_pid):
    """Ends only root, which the tool started, and its descendants."""
    for p in reversed(tree(root_pid)):
        h = k32.OpenProcess(PROCESS_TERMINATE, False, p["pid"])
        if h:
            k32.TerminateProcess(h, 1)
            k32.CloseHandle(h)


# ---------- Windows ----------

EnumWindowsProc = ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
u32.GetWindowThreadProcessId.argtypes = [wt.HWND, ctypes.POINTER(wt.DWORD)]
u32.IsWindowVisible.argtypes = [wt.HWND]
u32.GetWindowTextW.argtypes = [wt.HWND, ctypes.c_wchar_p, ctypes.c_int]
u32.GetClassNameW.argtypes = [wt.HWND, ctypes.c_wchar_p, ctypes.c_int]
u32.GetWindowLongPtrW.argtypes = [wt.HWND, ctypes.c_int]
u32.GetWindowLongPtrW.restype = ctypes.c_ssize_t
u32.GetWindowRect.argtypes = [wt.HWND, ctypes.POINTER(wt.RECT)]
u32.PostMessageW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
u32.GetForegroundWindow.restype = wt.HWND
u32.GetDC.argtypes = [wt.HWND]
u32.GetDC.restype = wt.HDC
u32.ReleaseDC.argtypes = [wt.HWND, wt.HDC]
u32.PrintWindow.argtypes = [wt.HWND, wt.HDC, wt.UINT]
gdi32.CreateCompatibleDC.argtypes = [wt.HDC]
gdi32.CreateCompatibleDC.restype = wt.HDC
gdi32.CreateCompatibleBitmap.argtypes = [wt.HDC, ctypes.c_int, ctypes.c_int]
gdi32.CreateCompatibleBitmap.restype = wt.HBITMAP
gdi32.SelectObject.argtypes = [wt.HDC, wt.HGDIOBJ]
gdi32.SelectObject.restype = wt.HGDIOBJ
gdi32.DeleteObject.argtypes = [wt.HGDIOBJ]
gdi32.DeleteDC.argtypes = [wt.HDC]
gdi32.GetDIBits.argtypes = [wt.HDC, wt.HBITMAP, wt.UINT, wt.UINT, ctypes.c_void_p, ctypes.c_void_p, wt.UINT]

try:
    ctypes.windll.shcore.SetProcessDpiAwareness(2)  # see windows at their real pixel size
except Exception:
    pass

WS_EX_TOPMOST = 0x8
WM_CLOSE = 0x10


def windows(pids, visible_only=True):
    """Top-level windows that belong to pids."""
    pids = set(pids)
    out = []

    def cb(hwnd, _):
        pid = wt.DWORD()
        u32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        if pid.value in pids:
            vis = bool(u32.IsWindowVisible(hwnd))
            if vis or not visible_only:
                title = ctypes.create_unicode_buffer(256)
                cls = ctypes.create_unicode_buffer(256)
                u32.GetWindowTextW(hwnd, title, 256)
                u32.GetClassNameW(hwnd, cls, 256)
                r = wt.RECT()
                u32.GetWindowRect(hwnd, ctypes.byref(r))
                ex = u32.GetWindowLongPtrW(hwnd, -20)
                out.append({"hwnd": hwnd, "pid": pid.value, "title": title.value, "class": cls.value,
                            "visible": vis, "topmost": bool(ex & WS_EX_TOPMOST),
                            "rect": (r.left, r.top, r.right, r.bottom)})
        return True

    u32.EnumWindows(EnumWindowsProc(cb), 0)
    return out


def app_windows(root_pid, visible_only=True):
    return windows([p["pid"] for p in tree(root_pid)], visible_only)


u32.SetWindowPos.argtypes = [wt.HWND, wt.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, wt.UINT]
u32.IsIconic.argtypes = [wt.HWND]


def park(hwnd, slot=0):
    """Moves the tool's own window to the bottom right of the screen to disturb the user less
    (size, Z-order and keyboard focus are untouched)."""
    area = wt.RECT()
    u32.SystemParametersInfoW(0x0030, 0, ctypes.byref(area), 0)
    r = wt.RECT()
    u32.GetWindowRect(hwnd, ctypes.byref(r))
    w, h = r.right - r.left, r.bottom - r.top
    x = area.right - (w + 12) * (slot + 1)
    u32.SetWindowPos(hwnd, None, x, area.bottom - h - 12, 0, 0, 0x0001 | 0x0004 | 0x0010)  # NOSIZE|NOZORDER|NOACTIVATE


def minimized(hwnd):
    return bool(u32.IsIconic(hwnd))


def close_window(hwnd):
    """Sends the tool's own window the same message as a click on the close button."""
    u32.PostMessageW(hwnd, WM_CLOSE, 0, 0)


class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [("biSize", wt.DWORD), ("biWidth", ctypes.c_long), ("biHeight", ctypes.c_long),
                ("biPlanes", wt.WORD), ("biBitCount", wt.WORD), ("biCompression", wt.DWORD),
                ("biSizeImage", wt.DWORD), ("biXPelsPerMeter", ctypes.c_long),
                ("biYPelsPerMeter", ctypes.c_long), ("biClrUsed", wt.DWORD), ("biClrImportant", wt.DWORD)]


def capture(hwnd, path):
    """Saves a single window as an image (PrintWindow). Other windows and the whole screen are never captured."""
    from PIL import Image
    r = wt.RECT()
    u32.GetWindowRect(hwnd, ctypes.byref(r))
    w, h = r.right - r.left, r.bottom - r.top
    if w <= 0 or h <= 0:
        return False
    wdc = u32.GetDC(hwnd)
    mdc = gdi32.CreateCompatibleDC(wdc)
    bmp = gdi32.CreateCompatibleBitmap(wdc, w, h)
    old = gdi32.SelectObject(mdc, bmp)
    ok = u32.PrintWindow(hwnd, mdc, 2)  # PW_RENDERFULLCONTENT
    bi = BITMAPINFOHEADER()
    bi.biSize = ctypes.sizeof(bi)
    bi.biWidth, bi.biHeight, bi.biPlanes, bi.biBitCount = w, -h, 1, 32
    buf = ctypes.create_string_buffer(w * h * 4)
    gdi32.GetDIBits(mdc, bmp, 0, h, buf, ctypes.byref(bi), 0)
    gdi32.SelectObject(mdc, old)
    gdi32.DeleteObject(bmp)
    gdi32.DeleteDC(mdc)
    u32.ReleaseDC(hwnd, wdc)
    img = Image.frombuffer("RGBA", (w, h), buf, "raw", "BGRA", 0, 1).convert("RGB")
    Path(path).parent.mkdir(parents=True, exist_ok=True)
    img.save(path)
    return bool(ok)
