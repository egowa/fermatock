"""4단계 시스템 시험: 실제 fermatock.exe(release)를 띄워 창·트레이·단일 실행·절전/종료 통지·종료/복원을 확인한다.

마우스·키보드 입력은 보내지 않는다. 메시지는 앱 자신의 창(메인 창, 트레이 창, 숨은 통지 창)과
앱의 명령 파이프에만 보낸다. 다른 프로그램 창은 건드리지 않는다. 임시 데이터 폴더를 쓴다.

    py -3 tools/test_system.py <fermatock.exe> [결과 JSON]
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
    """takt-platform::instance_name과 같은 계산(FNV-1a 64) + 세션 번호."""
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
            h = u32.FindWindowExW(wt.HWND(-3), h, None, None)  # 메시지 전용 창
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
        out.append((buf.value or "(구분선)") + (" [흐림]" if state & 0x3 else ""))
    return out


def run(exe, out_json=None):
    data = Path(tempfile.mkdtemp(prefix="takt-sys-"))
    r = {"exe": exe, "data": str(data), "steps": []}

    def step(name, ok, **info):
        r["steps"].append({"name": name, "ok": bool(ok), **info})
        print(("통과" if ok else "실패"), name, json.dumps(info, ensure_ascii=False) if info else "")

    a = Running(exe, data).start()
    try:
        p = a.probe(lambda d: d.get("startup_ms", -1) >= 0 and d.get("visible"), timeout=15)
        step("실행 → 메인 창, 집중 25:00 준비(AC-01 화면)", p and p["status"] == "ready" and p["time"] == "25:00" and p["mode"] == "focus",
             startup_ms=p and p["startup_ms"])
        mw = a.main_window()
        if mw:
            sl.park(mw["hwnd"])
        tw = a.tray_window()
        step("트레이 아이콘 창 있음(system-tray 기능 포함)", tw)

        # 트레이 오른쪽 클릭 → 메뉴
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
        step("트레이 오른쪽 클릭 → 메뉴(상태 줄, 시작, 창 열기, 종료)",
             items[:1] and items[0].startswith("집중 · 준비") and "시작" in items and "창 열기" in items and "종료" in items, items=items)

        # 시작(트레이 메뉴의 시작과 같은 경로: window_cmd("toggle"))
        a.send("toggle")
        p = a.probe(lambda d: d["status"] == "running", 3)
        step("시작 → 진행 중", p)

        # 닫기 1: 안내만, 창은 그대로(P-12)
        send_msg(a.main_window()["hwnd"], WM_CLOSE)
        p = a.probe(lambda d: "트레이" in d.get("notice", ""), 3)
        step("첫 닫기 → 창 안 안내, 창 유지", p and p["visible"], notice=p and p["notice"])
        # 닫기 2: 트레이로
        send_msg(a.main_window()["hwnd"], WM_CLOSE)
        p = a.probe(lambda d: not d["visible"], 3)
        r0 = a.last().get("remaining_ms")
        time.sleep(3)
        alive = a.alive()
        step("두 번째 닫기 → 트레이로 숨김, 프로세스 살아 있음(AC-09)", p and alive and a.main_window() is None)
        # 숨은 동안 30초마다만 깨어나므로 probe 값 대신 다시 연 뒤 화면 값으로 비교한다
        u32.PostMessageW(tw, 0x8001, 1, WM_LBUTTONUP)
        p = a.probe(lambda d: d["visible"], 4)
        step("트레이 왼쪽 클릭 → 창 다시 열림, 같은 세션이 계속 진행(AC-09)",
             p and p["status"] == "running" and p["remaining_ms"] < r0 - 2500, before=r0, after=p and p["remaining_ms"])

        # 단일 실행: 숨긴 뒤 두 번째 실행
        a.send("hide")
        a.probe(lambda d: not d["visible"], 3)
        t0 = time.time()
        second = subprocess.Popen([exe, "--data", str(data)])
        second.wait(timeout=10)
        dt = time.time() - t0
        p = a.probe(lambda d: d["visible"], 4)
        step("두 번째 실행 → 곧 끝나고 기존 창이 다시 보임(P-13)", second.returncode == 0 and p, second_exit_s=round(dt, 2))
        fg = u32.GetForegroundWindow()
        mw = a.main_window()
        r["second_instance_foreground"] = bool(mw and fg == mw["hwnd"])

        # 절전 통지(Slint 이벤트 루프와 통지 스레드의 공존)
        wh = a.watcher()
        step("숨은 통지 창 있음", wh)
        before = a.last()["remaining_ms"]
        t0 = time.time()
        ok, _ = send_msg(wh, WM_POWERBROADCAST, PBT_APMSUSPEND)
        held = time.time() - t0
        st = a.db_state()
        step("절전 진입 통지 → 즉시 일시정지 저장(D-04, 통지 처리 중 저장 완료)", ok and st[1] == "paused", db=st, handler_s=round(held, 3))
        time.sleep(1.5)
        send_msg(wh, WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC)
        p = a.probe(lambda d: d["status"] == "paused", 2)
        time.sleep(1.0)
        p2 = a.last()
        step("복귀 통지 → 일시정지 유지, 남은 시간 그대로", p and p2["status"] == "paused" and abs(p2["remaining_ms"] - st[2]) < 5,
             remaining=p2.get("remaining_ms"), saved=st[2], before_suspend=before)
        # 종료 질문은 아무것도 바꾸지 않고, 종료 확정은 일시정지 저장
        a.send("toggle")
        a.probe(lambda d: d["status"] == "running", 3)
        send_msg(wh, WM_QUERYENDSESSION, 0, 1)
        time.sleep(0.3)
        step("Windows 종료 질문 → 계속 진행(P-21)", a.db_state()[1] == "running" and a.last()["status"] == "running")
        ok, _ = send_msg(wh, WM_ENDSESSION, 1, 1)
        st = a.db_state()
        step("Windows 종료 확정 → 일시정지 저장", ok and st[1] == "paused", db=st)

        # 명시적 종료 → 재실행(AC-10)
        a.send("toggle")
        a.probe(lambda d: d["status"] == "running", 3)
        time.sleep(1.2)
        a.send("quit")
        try:
            a.p.wait(timeout=5)
        except subprocess.TimeoutExpired:
            pass
        st = a.db_state()
        step("트레이 종료 → 프로세스 끝남, 일시정지로 저장(AC-10)", not a.alive() and st[1] == "paused", db=st)
        time.sleep(2)
        a.start()
        p = a.probe(lambda d: d.get("startup_ms", -1) >= 0, 10)
        step("재실행 → 같은 남은 시간의 일시정지 세션(AC-10)", p and p["status"] == "paused" and abs(p["remaining_ms"] - st[2]) < 5 and p["notice"] == "",
             remaining=p and p["remaining_ms"], saved=st[2])

        # 처음부터 트레이로(--tray): 창 없이 시작
        a.send("quit")
        a.p.wait(timeout=5)
        t = Running(exe, data, ["--tray"]).start()
        a = t
        p = a.probe(lambda d: d.get("startup_ms", -1) >= 0, 10)
        step("--tray 실행 → 창 없이 트레이만", p and not p["visible"] and a.tray_window())
    finally:
        a.stop()
    r["passed"] = all(s["ok"] for s in r["steps"])
    print("전체:", "통과" if r["passed"] else "실패", f'{sum(s["ok"] for s in r["steps"])}/{len(r["steps"])}')
    if out_json:
        Path(out_json).write_text(json.dumps(r, ensure_ascii=False, indent=1), encoding="utf-8")
    return r


if __name__ == "__main__":
    run(sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else None)
