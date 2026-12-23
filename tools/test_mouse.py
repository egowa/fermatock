"""4단계 화면 시험: release 빌드를 마우스만으로 한 번 통과시킨다(AC-14). 실제 마우스 입력(SendInput)을 쓴다.

    py -3 tools/test_mouse.py <fermatock.exe> <결과.json> <그림 폴더> [최대 대기초]

안전 장치
- 사용자가 PC를 쓰고 있지 않을 때만 시작한다(마지막 입력 후 IDLE_NEED초 이상). 아니면 기다리다 포기한다.
- 누르기 전마다: 맨 앞 창이 앱인지, 누를 점 아래의 창이 앱인지 확인한다. 아니면 즉시 중단한다.
- 마우스가 시험이 둔 자리에서 움직였으면(사용자가 돌아옴) 즉시 중단한다.
- 앱 창은 시험 동안만 '항상 위'로 두고 끝나면 푼다. 다른 프로그램 창은 건드리지 않는다.
- 글자 입력(할 일 제목)만 키보드 대신 유니코드 문자 입력을 쓴다. 단축키는 쓰지 않는다.
- 화면 요소 위치는 앱 창의 접근성 트리(UI Automation, tools/uia-dump.ps1)에서 이름으로 찾는다.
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

# 4단계 뒤에 화면 낭독기용 이름이 바뀐 단추: (옛 이름, 역할) → (새 이름의 앞부분, 역할)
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
        self.our_tick = None  # 시험이 마지막으로 입력을 보낸 때(GetTickCount)
        self.focus_lost = []  # 사용자 입력 없이 맨 앞 창을 잃은 기록
        self.steps = []
        self.home = cursor()

    # ---- 프로세스 ----
    def launch(self, *args):
        env = dict(os.environ, TAKT_PROBE=str(self.probe_path))
        if self.probe_path.exists():
            self.probe_path.unlink()
        self.proc = subprocess.Popen([self.exe, "--data", str(self.data), *args], env=env)
        self.wait(lambda p: p.get("startup_ms", -1) > 0, 10, "기동")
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
        raise Abort("앱 창을 찾지 못함")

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
        raise Abort(f"기다린 상태가 오지 않음: {what} / 마지막 상태 {json.dumps(p, ensure_ascii=False)[:400]}")

    def db(self, sql):
        c = sqlite3.connect(f"file:{self.data / 'takt.db'}?mode=ro", uri=True)
        try:
            return c.execute(sql).fetchall()
        finally:
            c.close()

    # ---- 화면 요소 ----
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
            prefix = True  # 고른 탭은 이름 뒤에 ", 선택됨"이 붙는다
        els = [e for e in self.elements()
               if (e["name"].startswith(name) if prefix else e["name"] == name)
               and (typ is None or e["type"].endswith(typ))
               and (within is None or within[0] <= e["y"] + e["h"] / 2 <= within[1])]
        els.sort(key=lambda e: (e["y"], e["x"]))
        if len(els) <= nth:
            raise Abort(f"화면 요소를 찾지 못함: {name} ({typ})")
        return els[nth]

    def row_band(self, title):
        e = self.find(title, "Text")
        mid = e["y"] + e["h"] / 2
        return (mid - 40, mid + 40), e

    # ---- 입력 ----
    def sent(self):
        self.our_tick = k32.GetTickCount()

    def check_user(self):
        """시험이 보낸 것보다 뒤에 입력이 있었으면(키·마우스·터치) 사용자가 돌아온 것으로 보고 멈춘다."""
        if self.our_tick is not None and ((last_input_tick() - self.our_tick) & 0xFFFFFFFF) < 0x7FFFFFFF \
                and ((last_input_tick() - self.our_tick) & 0xFFFFFFFF) > 150:
            raise Abort("사용자 입력이 감지되어 중단(키보드 또는 마우스)")
        if self.last_pos is not None and cursor() != self.last_pos:
            raise Abort("마우스가 움직였음(사용자가 돌아온 것으로 보고 중단)")

    def guard_point(self, x, y):
        self.check_user()
        fg = u32.GetForegroundWindow()
        if window_pid(fg) != self.proc.pid:
            # 사용자 입력 없이 다른 프로그램 창이 앞으로 나온 경우(알림 등): 사용자가 쉬는 중일 때만, 3번까지 앱 창의 빈 곳을 눌러 되찾는다.
            title = ctypes.create_unicode_buffer(256)
            cls = ctypes.create_unicode_buffer(128)
            u32.GetWindowTextW(fg, title, 256)
            u32.GetClassNameW(fg, cls, 128)
            self.focus_lost.append({"class": cls.value, "title": title.value[:60], "at": time.strftime("%H:%M:%S"),
                                    "step": len(self.steps), "probe_time": self.probe().get("time")})
            self.check_user()  # 사용자 입력이 있었으면 여기서 멈춘다
            if len(self.focus_lost) > 3:
                raise Abort(f"맨 앞 창이 앱이 아님({cls.value} '{title.value[:40]}')")
            time.sleep(1.0)
            self.check_user()
            self.activate()
            self.check_user()
        root = u32.GetAncestor(u32.WindowFromPoint(wt.POINT(int(x), int(y))), 2)
        if window_pid(root) != self.proc.pid:
            raise Abort("누를 자리가 앱 창이 아님")

    def move(self, x, y):
        u32.SetCursorPos(int(x), int(y))
        time.sleep(0.03)
        i = INPUT()
        i.type = 0
        i.u.mi = MOUSEINPUT(1, 0, 0, 0x0001, 0, 0)  # MOVE(상대 1px) → 창에 마우스 이동을 확실히 알린다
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
                raise Abort("글자 입력 중 맨 앞 창이 바뀜")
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
        """창 제목 표시줄의 닫기(X)를 실제로 누른다. 누르기 전에 그 점이 닫기 단추인지 창에 물어 확인한다."""
        r = wt.RECT()
        ctypes.windll.dwmapi.DwmGetWindowAttribute(self.hwnd, 9, ctypes.byref(r), ctypes.sizeof(r))
        scale = ctypes.windll.user32.GetDpiForWindow(self.hwnd) / 96
        x, y = r.right - int(22 * scale), r.top + int(14 * scale)
        hit = u32.SendMessageW(self.hwnd, 0x0084, 0, (y << 16) | (x & 0xFFFF))  # WM_NCHITTEST
        if hit != 20:  # HTCLOSE
            raise Abort(f"닫기 단추 위치가 아님(hit {hit})")
        self.click_xy(x, y, after=0.6)

    def activate(self):
        """앱 창을 항상 위로 올리고, 누를 것이 없는 곳(남은 시간 숫자)을 실제로 눌러 활성화한다."""
        u32.SetWindowPos(self.hwnd, wt.HWND(-1), 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010)
        time.sleep(0.3)
        e = self.find("남은 시간", prefix=True)
        x, y = e["x"] + e["w"] / 2, e["y"] + e["h"] / 2
        root = u32.GetAncestor(u32.WindowFromPoint(wt.POINT(int(x), int(y))), 2)
        if window_pid(root) != self.proc.pid:
            raise Abort("앱 창이 가려져 있어 누르지 않음")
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
            raise Abort("눌렀지만 앱 창이 맨 앞으로 오지 않음")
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
        print(("통과 " if ok else "실패 ") + name, json.dumps(info, ensure_ascii=False)[:300], flush=True)
        if not ok:
            raise Abort("확인 실패: " + name)

    def finish(self):
        try:
            if self.hwnd:
                u32.SetWindowPos(self.hwnd, wt.HWND(-2), 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010)  # 항상 위 해제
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
    # ---- AC-01 ----
    s.step("AC-01 처음 화면: 집중 준비 25:00, 할 일 없이 시작 가능", p["mode"] == "focus" and p["status"] == "ready" and p["time"] == "25:00"
           and "할 일 없음" in p["session_target"], time=p["time"])
    s.shot("ui-01-first")
    s.click("시작", "Button")
    p = s.wait(lambda p: p["status"] == "running", 3, "시작")
    s.step("AC-01 시작 한 번에 25분 집중 진행", p["mode"] == "focus" and p["remaining_ms"] > 24 * 60_000)
    # ---- AC-03 일시정지·재개 ----
    s.click("일시정지", "Button")
    p1 = s.wait(lambda p: p["status"] == "paused", 3, "일시정지")
    time.sleep(1.5)
    p2 = s.probe()
    s.step("AC-03 일시정지 동안 줄지 않음", p1["time"] == p2["time"], time=p2["time"])
    s.click("재개", "Button")
    s.wait(lambda p: p["status"] == "running", 3, "재개")
    # ---- P-03, D-16 ----
    s.click("초기화", "Button")
    p = s.wait(lambda p: p["confirm"] != "", 3, "확인 질문")
    s.step("결정(나) 진행 중 집중 초기화 → 창 아래 확인 문구, 타이머는 계속", p["status"] == "running"
           and p["confirm"] == "진행 중인 집중을 버릴까요? 이 세션은 기록되지 않습니다.", confirm=p["confirm"])
    s.shot("ui-02-confirm")
    s.click("계속하기", "Button")
    p = s.wait(lambda p: p["confirm"] == "", 3, "계속하기")
    s.step("계속하기 → 그대로 진행", p["status"] == "running")
    s.click("초기화", "Button")
    s.wait(lambda p: p["confirm"] != "", 3)
    s.click("버리기", "Button")
    p = s.wait(lambda p: p["status"] == "ready", 3, "버리기")
    s.step("AC-04 버리기 → 준비, 기록 없음", p["time"] == "25:00" and s.db("SELECT COUNT(*) FROM focus_records")[0][0] == 0)
    # ---- D-06 ----
    minus = s.find("이번 세션 1분 줄이기", "Button")
    for _ in range(24):
        s.click_xy(minus["x"] + minus["w"] / 2, minus["y"] + minus["h"] / 2, after=0.08)
    p = s.wait(lambda p: p["time"] == "01:00", 3, "1분으로 조정")
    s.step("D-06 이번 세션만 1분으로(− 24번)", True, time=p["time"])
    s.shot("ui-03-length")
    s.click("기본으로", "Button")
    s.wait(lambda p: p["time"] == "25:00", 3, "기본으로")
    for _ in range(24):
        s.click_xy(minus["x"] + minus["w"] / 2, minus["y"] + minus["h"] / 2, after=0.08)
    s.wait(lambda p: p["time"] == "01:00", 3)
    s.step("D-06 기본으로 → 25:00, 다시 1분", s.db("SELECT value FROM settings WHERE key='timer.focus_ms'") in ([], [("1500000",)]))
    # ---- 4-3 할 일 추가 ----
    for title in ["보고서 쓰기", "메일 정리", "회의 준비"]:
        s.click("할 일 추가 (Enter)", "Edit")
        s.type_text(title)
        s.click("추가", "Button")
        s.wait(lambda p, t=title: task(p, t) is not None, 3, "추가 " + title)
    p = s.probe()
    s.step("할 일 3개 추가(한글 제목)", [t["title"] for t in p["tasks"]] == ["보고서 쓰기", "메일 정리", "회의 준비"])
    # 선택(D-02)
    s.click("보고서 쓰기", "Text")
    p = s.wait(lambda p: task(p, "보고서 쓰기")["selected"], 3, "선택")
    s.step("할 일을 눌러 이번 세션 대상으로 선택", p["session_target"] == "이번 세션 → 보고서 쓰기")
    # 순서 변경
    band, _ = s.row_band("보고서 쓰기")
    s.click("아래로", "Button", within=band)
    p = s.wait(lambda p: [t["title"] for t in p["tasks"]][1] == "보고서 쓰기", 3, "아래로")
    s.step("순서 변경: 아래로", [t["title"] for t in p["tasks"]] == ["메일 정리", "보고서 쓰기", "회의 준비"])
    band, _ = s.row_band("보고서 쓰기")
    s.click("위로", "Button", within=band)
    p = s.wait(lambda p: p["tasks"][0]["title"] == "보고서 쓰기", 3, "위로")
    s.step("순서 변경: 위로", True)
    # 수정: 제목·예상 세션 수
    band, _ = s.row_band("보고서 쓰기")
    s.click("수정", "Button", within=band)
    s.wait(lambda p: p["editing"], 3, "수정 시작")
    s.type_text("보고서 초안")  # 수정 칸은 열릴 때 전체 선택 → 바꿔 쓰기
    s.click("예상 세션 늘리기", "Button")
    s.click("예상 세션 늘리기", "Button")
    s.shot("ui-04-edit")
    s.click("저장", "Button")
    p = s.wait(lambda p: not p["editing"], 3, "저장")
    t = task(p, "보고서 초안")
    s.step("수정: 제목 바꾸기 + 예상 세션 2", t is not None and t["progress"] == "0 / 2" and t["selected"], task=t)
    # ---- 1분 집중: 진행 중에 창 닫기·다시 열기(AC-09) ----
    s.click("시작", "Button")
    s.wait(lambda p: p["status"] == "running", 3)
    started = time.time()
    s.shot("ui-05-running")
    s.click_close_button()
    p = s.wait(lambda p: p["notice"] != "", 3, "첫 닫기 안내")
    s.step("P-12 처음 닫기: 창 안에 트레이 안내, 창은 그대로", p["visible"] and "트레이" in p["notice"])
    s.shot("ui-06-close-hint")
    s.click("트레이로 숨기기", "Button")
    p = s.wait(lambda p: not p["visible"], 3, "숨김")
    s.step("AC-09 창 닫기 → 트레이로 숨김, 프로세스와 타이머 계속", s.proc.poll() is None and p["status"] == "running")
    time.sleep(2)
    ms, rc = s.second()
    p = s.wait(lambda p: p["visible"], 3, "다시 열기")
    s.step("AC-09/P-13 두 번째 실행 → 기존 창이 다시 보임, 같은 상태", p["status"] == "running" and p["mode"] == "focus",
           second_instance_ms=ms, rc=rc, time=p["time"])
    s.activate()
    s.click_close_button()
    p = s.wait(lambda p: not p["visible"], 3, "두 번째 닫기")
    s.step("두 번째 닫기부터는 바로 숨김", p["notice"] == "" or "트레이" not in p["notice"])
    # 숨긴 채 완료 → 트레이 아이콘 모양 바뀜(D-08)
    rest = 62 - (time.time() - started)
    if rest > 0:
        time.sleep(rest)
    p = s.wait(lambda p: p["mode"] == "short_break", 10, "숨긴 채 완료")
    s.step("숨긴 채 완료: 짧은 휴식 준비, 트레이 아이콘 '완료' 모양(D-08)", p["status"] == "ready" and p["tray_done"], tray_tip=p["tray_tip"])
    s.second()
    p = s.wait(lambda p: p["visible"], 3)
    s.activate()
    p = s.probe()
    t = task(p, "보고서 초안")
    s.step("AC-05 선택한 할 일에 1회·1분 기록, 창을 열면 아이콘 원래대로", t["progress"] == "1 / 2" and t["time"] == "1분" and not p["tray_done"],
           task=t, status_line=p.get("title"))
    s.shot("ui-07-completed")
    # ---- 삭제와 실행 취소 ----
    band, txt = s.row_band("메일 정리")
    s.hover(txt)
    s.click("삭제", "Button", within=band)
    p = s.wait(lambda p: p["undo"] != "", 3, "삭제")
    s.step("할 일 삭제 → 실행 취소 줄", task(p, "메일 정리") is None, undo=p["undo"])
    s.shot("ui-08-undo")
    s.click("실행 취소", "Button")
    p = s.wait(lambda p: task(p, "메일 정리") is not None, 3, "실행 취소")
    s.step("실행 취소 → 되살아남", p["undo"] == "")
    # ---- 완료 처리와 접기(AC-13) ----
    band, _ = s.row_band("회의 준비")
    s.click("완료", "CheckBox", within=band)
    p = s.wait(lambda p: task(p, "회의 준비") is None, 3, "완료 처리")
    s.step("AC-13 완료한 할 일은 목록에서 숨김", any(t["title"] == "회의 준비" for t in p["done_tasks"]) and not p["show_done"])
    s.click("완료한 할 일", "Button", prefix=True)
    p = s.wait(lambda p: p["show_done"], 3, "펼치기")
    s.step("AC-13 펼쳐 보기", True)
    s.shot("ui-09-done-shown")
    # ---- 기록 화면(AC-06, D-09) ----
    s.click("기록", "Button", prefix=True)
    s.wait(lambda p: p["page"] == 1, 3)
    s.click("전체", "TabItem")
    p = s.wait(lambda p: len(p["records"]) == 1, 3, "기록 전체")
    s.step("기록 화면: 최근순, 할당된 기록 보임", p["records"][0]["task"] == "보고서 초안")
    s.click("변경", "Button")
    time.sleep(0.5)
    s.shot("ui-10-assign-popup")
    s.click("회의 준비 (완료)", "Button")
    p = s.wait(lambda p: p["records"][0]["task"] == "회의 준비", 3, "할당 변경")
    rows = s.db("SELECT t.title, COUNT(r.id) FROM tasks t LEFT JOIN focus_records r ON r.task_id = t.id AND r.deleted_at_utc IS NULL GROUP BY t.id ORDER BY t.title")
    s.step("AC-06 사후 할당 변경 → 집계가 옮겨감", dict(rows).get("회의 준비") == 1 and dict(rows).get("보고서 초안") == 0, counts=rows)
    s.click("변경", "Button")
    time.sleep(0.5)
    s.click("할당 해제", "Button")
    p = s.wait(lambda p: p["unassigned"] == 1, 3, "할당 해제")
    s.step("AC-06 할당 해제 → 미할당 1", p["records"][0]["task"] == "미할당")
    s.click("미할당만", "TabItem", prefix=True)
    p = s.wait(lambda p: len(p["records"]) == 1, 3)
    s.click("할당", "Button")
    time.sleep(0.5)
    s.click("보고서 초안", "Button")
    p = s.wait(lambda p: p["unassigned"] == 0, 3, "미할당 → 할당")
    s.step("AC-06 미할당 기록에 사후 할당", len(p["records"]) == 0)
    s.click("전체", "TabItem")
    s.wait(lambda p: len(p["records"]) == 1, 3)
    s.shot("ui-11-records")
    s.click("기록 삭제", "Button")
    p = s.wait(lambda p: len(p["records"]) == 0 and p["undo"] != "", 3, "기록 삭제")
    s.step("D-09 기록 삭제 → 실행 취소 줄", True, undo=p["undo"])
    s.click("실행 취소", "Button")
    p = s.wait(lambda p: len(p["records"]) == 1, 3, "기록 되살리기")
    s.step("D-09 실행 취소 → 기록 되살아남", True)
    # ---- 설정(AC-02, AC-08) ----
    s.click("설정", "Button")
    s.wait(lambda p: p["page"] == 2, 3)
    dec = s.find("집중 길이 줄이기", "Button")
    for _ in range(20):
        s.click_xy(dec["x"] + dec["w"] / 2, dec["y"] + dec["h"] / 2, after=0.08)
    time.sleep(0.4)
    s.click("집중이 끝나면 휴식을 자동으로 시작", "CheckBox")
    time.sleep(0.4)
    st = dict(s.db("SELECT key, value FROM settings"))
    s.step("AC-02/08 설정: 집중 5분, 휴식 자동 시작 켬(저장됨)", st.get("timer.focus_ms") == "300000" and st.get("timer.auto_start_breaks") in ("1", "true"), settings=st)
    s.shot("ui-12-settings")
    s.click("할 일", "Button")
    # ---- 순환 표시 ----
    p = s.probe()
    s.step("순환 표시 1 / 4", p["cycle"] == "1 / 4")
    s.click("순환", "Button", prefix=True)
    p = s.wait(lambda p: p["cycle"] == "0 / 4", 3, "순환 0")
    s.step("순환 표시를 눌러 0으로(C3-(c))", True)
    # ---- 모드 전환과 AC-02 ----
    s.click("집중", "TabItem")
    p = s.wait(lambda p: p["mode"] == "focus", 3, "집중으로")
    s.step("AC-02 집중 5분으로 준비", p["time"] == "05:00" and p["confirm"] == "", time=p["time"])
    # ---- AC-10: 진행 중 종료 → 재실행 ----
    s.click("시작", "Button")
    s.wait(lambda p: p["status"] == "running", 3)
    time.sleep(3)
    s.second("--cmd", "quit")  # 트레이 메뉴 "종료"와 같은 동작
    s.proc.wait(timeout=10)
    saved = s.db("SELECT status, remaining_ms FROM timer_state")[0]
    time.sleep(2)
    s.launch()
    p = s.probe()
    s.step("AC-10 진행 중 종료 → 재실행 시 남은 시간 그대로 일시정지", saved[0] == "paused" and p["status"] == "paused"
           and abs(p["remaining_ms"] - saved[1]) < 50 and p["notice"] == "", saved=saved, time=p["time"])
    s.hwnd = s.find_main()
    s.activate()
    s.shot("ui-13-restored")
    s.click("재개", "Button")
    s.wait(lambda p: p["status"] == "running", 3)
    s.step("재개", True)


def main():
    exe, dest, shots = sys.argv[1], sys.argv[2], sys.argv[3]
    max_wait = float(sys.argv[4]) if len(sys.argv) > 4 else 1800
    Path(shots).mkdir(parents=True, exist_ok=True)
    r = {"exe": exe, "started": time.strftime("%Y-%m-%d %H:%M:%S")}
    t0 = time.time()
    while idle_seconds() < IDLE_NEED:
        if time.time() - t0 > max_wait:
            r["result"] = "not_run"
            r["reason"] = f"{int(max_wait)}초 동안 사용자가 PC를 계속 써서 시작하지 않음"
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
        print("중단:", e)
    except Exception as e:  # 시험 도구 오류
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
