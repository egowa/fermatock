"""시험·측정 도구가 함께 쓰는 Windows 프로세스·창 함수 (표준 라이브러리 + ctypes, 화면 그림만 Pillow).

- 자기가 띄운 프로세스만 다룬다. 끝낼 때도 직접 띄운 PID와 그 자식만 끝낸다.
- 전역 키보드·마우스 입력을 보내지 않는다. 창 메시지는 자기가 띄운 창에만 보낸다.
"""
import ctypes
import ctypes.wintypes as wt
import os
import re
from pathlib import Path
import time
from pathlib import Path

# 시험 도구는 화면 글자를 한국어로 견준다. 시스템 언어와 상관없이 한국어로 띄운다(영어로 보려면 TAKT_LANG=en).
# 앱이 가진 언어(takt_core::Lang::ALL과 같은 순서).
LANGS = ("ko", "en", "ja", "zh-CN", "zh-TW")
os.environ.setdefault("TAKT_LANG", "ko")

_env = (Path(__file__).resolve().parents[1] / ".cargo" / "config.toml").read_text(encoding="utf-8")


def env(key):
    """.cargo/config.toml의 [env]에 적은 값."""
    return re.search(rf'^{key} = "([^"]*)"', _env, re.M)[1]


# 앱 이름과 데이터 폴더·자동 실행 등록 이름
APP_NAME, APP_ID = env("APP_NAME"), env("APP_ID")

k32 = ctypes.WinDLL("kernel32", use_last_error=True)
u32 = ctypes.WinDLL("user32", use_last_error=True)
psapi = ctypes.WinDLL("psapi", use_last_error=True)
gdi32 = ctypes.WinDLL("gdi32", use_last_error=True)

# ---------- 프로세스 트리 ----------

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
    """CPU 사이클 → 시간 환산값. 이 스레드를 0.5초씩 3번 바쁘게 돌려 사이클 수 ÷ 경과 시간의 최댓값을 쓴다
    (도중에 다른 스레드에 밀리면 값이 작아지므로 최댓값이 가장 정확하다). 사이클 계수기(TSC)는 CPU 클럭이 변해도 일정하게 센다."""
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
    """메모리(바이트)와 CPU 시간(100ns), 생성 시각. 열 수 없으면 None."""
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
    """root와 그 자손의 정보 목록. 부모보다 먼저 만들어진 프로세스(PID 재사용)는 뺀다."""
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
    """직접 띄운 root와 그 자손만 끝낸다."""
    for p in reversed(tree(root_pid)):
        h = k32.OpenProcess(PROCESS_TERMINATE, False, p["pid"])
        if h:
            k32.TerminateProcess(h, 1)
            k32.CloseHandle(h)


# ---------- 창 ----------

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
    ctypes.windll.shcore.SetProcessDpiAwareness(2)  # 실제 픽셀 크기로 창을 본다
except Exception:
    pass

WS_EX_TOPMOST = 0x8
WM_CLOSE = 0x10


def windows(pids, visible_only=True):
    """pids에 속한 최상위 창 목록."""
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
    """사용자를 덜 방해하도록 자기 창을 화면 오른쪽 아래로 옮긴다(크기·순서·포커스는 건드리지 않는다)."""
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
    """닫기 버튼을 누른 것과 같은 메시지를 자기 창에 보낸다."""
    u32.PostMessageW(hwnd, WM_CLOSE, 0, 0)


class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [("biSize", wt.DWORD), ("biWidth", ctypes.c_long), ("biHeight", ctypes.c_long),
                ("biPlanes", wt.WORD), ("biBitCount", wt.WORD), ("biCompression", wt.DWORD),
                ("biSizeImage", wt.DWORD), ("biXPelsPerMeter", ctypes.c_long),
                ("biYPelsPerMeter", ctypes.c_long), ("biClrUsed", wt.DWORD), ("biClrImportant", wt.DWORD)]


def capture(hwnd, path):
    """창 하나만 그림으로 저장한다(PrintWindow). 다른 창이나 화면 전체는 찍지 않는다."""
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
