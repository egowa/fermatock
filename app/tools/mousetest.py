"""AC-14: release 빌드를 마우스만으로 한 번 통과(제목 글자 입력만 키보드).

안전장치
- 사용자가 PC를 쓰지 않는 틈에만 시작한다(마지막 입력 후 IDLE_NEED초 이상). 도중에 사용자 입력이 감지되면 바로 멈춘다.
- 누를 때마다 (1) 맨 앞 창이 앱인지, (2) 누를 지점의 창이 앱 창인지 확인한다. 아니면 누르지 않고 멈춘다.
- 다른 프로그램 창은 건드리지 않는다. 누를 좌표는 앱의 접근성 트리(UI Automation, 읽기만)에서 이름으로 찾는다.
- 임시 데이터 폴더를 쓴다. 끝나면 마우스 커서를 원래 자리로 돌린다.

    py -3 tools/mousetest.py <fermatock.exe> <결과 JSON> [최대 대기 초=1800]
"""
import ctypes, json, subprocess, sys, tempfile, time
from ctypes import wintypes as wt
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from systest import Running, send_msg  # noqa: E402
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
        # 우리가 마지막으로 넣은 입력 뒤에 다른 입력이 있었으면(=사용자) 멈춘다.
        if idle_seconds() + 0.7 < time.time() - self.last_input:
            raise Abort("사용자 입력이 감지되어 멈춤")

    def guard_point(self, x, y):
        self.check_user()
        if pid_of(u32.GetForegroundWindow()) != self.app.pid:
            raise Abort("맨 앞 창이 앱이 아니어서 누르지 않음")
        root = u32.GetAncestor(u32.WindowFromPoint(wt.POINT(int(x), int(y))), 2)
        if pid_of(root) != self.app.pid:
            raise Abort(f"({x},{y}) 지점이 앱 창이 아니어서 누르지 않음")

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
        """물리 키(스캔 코드)로 누른다: 한글 입력기가 켜져 있으면 조합된다."""
        for n in names:
            self.check_user()
            if pid_of(u32.GetForegroundWindow()) != self.app.pid:
                raise Abort("맨 앞 창이 앱이 아니어서 입력하지 않음")
            for up in (0, 0x0002):
                i = INPUT()
                i.type = 1
                i.u.ki = KEYBDINPUT(0, SCAN[n], 0x0008 | up, 0, 0)  # KEYEVENTF_SCANCODE
                u32.SendInput(1, ctypes.byref(i), ctypes.sizeof(i))
                time.sleep(0.03)
            self.last_input = time.time()
            time.sleep(0.06)

    def type_text(self, text):
        """제목 글자만 키보드로(유니코드 직접 입력: 입력기 상태와 무관)."""
        self.check_user()
        if pid_of(u32.GetForegroundWindow()) != self.app.pid:
            raise Abort("맨 앞 창이 앱이 아니어서 입력하지 않음")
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
    """맨 앞 창(앱)의 입력기를 한글/영문으로(앱 창에만 보낸다)."""
    return ime_set(on, 1 if on else 0)


def ime_set(on, conversion):
    """맨 앞 창(앱)의 입력기를 켜고 끄고, 입력 방식(IME_CMODE_*)을 정한다."""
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
    raise Abort(f"화면에서 '{name}'을(를) 찾지 못함")


def activate(a, m, anchor="집중 · 준비"):
    """앱 창을 잠깐 항상 위로 올리고 빈 곳(anchor 글자)을 실제로 눌러 활성화한다(자기 창만 바꾼다)."""
    mw = a.main_window()
    hwnd = mw["hwnd"]
    flags = 0x0001 | 0x0002 | 0x0010
    u32.SetWindowPos(hwnd, wt.HWND(-1), 0, 0, 0, 0, flags)
    time.sleep(0.3)
    x, y, _ = find(a.pid, anchor)
    root = u32.GetAncestor(u32.WindowFromPoint(wt.POINT(x, y)), 2)
    if root != hwnd:
        u32.SetWindowPos(hwnd, wt.HWND(-2), 0, 0, 0, 0, flags)
        raise Abort("앱 창이 가려져 있어 누르지 않음")
    m.check_user()
    m.click(x, y, guard=False)
    u32.SetWindowPos(hwnd, wt.HWND(-2), 0, 0, 0, 0, flags)
    time.sleep(0.3)
    if u32.GetForegroundWindow() != hwnd:
        raise Abort("눌렀지만 앱 창이 맨 앞으로 오지 않음")


def run(exe, out_json, wait_s=1800):
    r = {"exe": exe, "steps": []}

    def step(name, ok, **info):
        r["steps"].append({"name": name, "ok": bool(ok), **info})
        print(("통과" if ok else "실패"), name, json.dumps(info, ensure_ascii=False) if info else "", flush=True)

    t_end = time.time() + wait_s
    while idle_seconds() < IDLE_NEED:
        if time.time() > t_end:
            r["skipped"] = f"{wait_s}초 동안 사용자가 PC를 계속 써서 시작하지 않음"
            print(r["skipped"])
            Path(out_json).write_text(json.dumps(r, ensure_ascii=False, indent=1), encoding="utf-8")
            return r
        time.sleep(5)
    r["started_after_idle_s"] = round(idle_seconds(), 1)

    cursor = wt.POINT()
    u32.GetCursorPos(ctypes.byref(cursor))
    data = Path(tempfile.mkdtemp(prefix="takt-mouse-"))
    a = Running(exe, data).start()
    m = Mouse(a)
    P = a.probe
    try:
        P(lambda d: d.get("startup_ms", -1) >= 0 and d["visible"], 15)
        for _ in range(100):
            if a.main_window():
                break
            time.sleep(0.05)
        time.sleep(0.8)
        activate(a, m)

        def press(name, **kw):
            if kw.get("typ") == "ListItem":
                kw.setdefault("contains", True)  # 선택된 줄은 ", 이번 세션 대상"이 붙는다
            x, y, _ = find(a.pid, name, **kw)
            m.click(x, y)

        # ---- 4-2 타이머 ----
        press("시작", typ="Button")
        step("시작 → 진행 중(AC-01, 할 일 없이 25분 집중)", P(lambda d: d["status"] == "running" and d["mode"] == "focus"))
        press("일시정지", typ="Button")
        p1 = P(lambda d: d["status"] == "paused")
        time.sleep(1.5)
        p2 = a.last()
        step("일시정지 → 시간 멈춤(AC-03)", p1 and p2["remaining_ms"] == p1["remaining_ms"])
        press("재개", typ="Button")
        step("재개 → 진행 중", P(lambda d: d["status"] == "running"))
        press("초기화", typ="Button")
        step("진행 중 초기화 → 확인 질문, 타이머 계속(P-03)", P(lambda d: d["confirm"] != "" and d["status"] == "running"))
        press("계속하기", typ="Button")
        step("계속하기 → 질문 닫힘, 계속 진행", P(lambda d: d["confirm"] == "" and d["status"] == "running"))
        press("초기화", typ="Button")
        P(lambda d: d["confirm"] != "")
        press("버리기", typ="Button")
        step("버리기 → 준비, 기록 없음(AC-04)", P(lambda d: d["status"] == "ready" and d["time"] == "25:00"))
        press("이번 세션 1분 줄이기")
        press("이번 세션 1분 줄이기")
        step("이번 세션 길이 −2분 → 23:00(D-06)", P(lambda d: d["time"] == "23:00"))
        press("기본으로", typ="Button")
        step("기본으로 → 25:00", P(lambda d: d["time"] == "25:00"))
        press("짧은 휴식", typ="TabItem")
        step("모드 전환 → 짧은 휴식 05:00", P(lambda d: d["mode"] == "short_break" and d["time"] == "05:00"))
        press("집중", typ="TabItem")
        P(lambda d: d["mode"] == "focus")

        # ---- 4-3 할 일 ----
        for title in ["보고서 쓰기", "메일 답장", "정리"]:
            press("할 일 추가 (Enter)", typ="Edit")
            m.type_text(title)
            press("추가", typ="Button")
            P(lambda d, t=title: any(x["title"] == t for x in d["tasks"]))
        names = [t["title"] for t in a.last()["tasks"]]
        step("할 일 3개 추가(제목만 키보드, 추가는 버튼)", names == ["보고서 쓰기", "메일 답장", "정리"], tasks=names)
        press("메일 답장", typ="ListItem")
        step("할 일 줄 누르기 → 이번 세션 대상(D-02)", P(lambda d: d["session_target"] == "이번 세션 → 메일 답장"))
        press("위로", typ="Button")
        step("위로 → 순서 변경", P(lambda d: [t["title"] for t in d["tasks"]][:2] == ["메일 답장", "보고서 쓰기"]))
        press("수정", typ="Button")
        P(lambda d: d["editing"])
        press("예상 세션 늘리기")
        press("예상 세션 늘리기")
        press("저장", typ="Button")
        step("수정 → 예상 세션 2(4-3)", P(lambda d: not d["editing"] and d["tasks"][0]["progress"] == "0 / 2"))
        # 완료 → 숨김 → 펼쳐 보기 → 되돌리기
        x, y, _ = find(a.pid, "완료", typ="CheckBox", nth=2)  # 세 번째 줄(정리)
        m.click(x, y)
        step("완료 체크 → 목록에서 숨김(AC-13)", P(lambda d: [t["title"] for t in d["tasks"]] == ["메일 답장", "보고서 쓰기"] and len(d["done_tasks"]) == 1))
        press("완료한 할 일 1개 보기", typ="Button")
        step("완료한 할 일 펼쳐 보기(AC-13)", P(lambda d: d["show_done"]))
        press("완료 취소", typ="CheckBox")
        step("완료 취소 → 목록으로", P(lambda d: len(d["tasks"]) == 3))
        # 삭제 → 실행 취소
        x, y, _ = find(a.pid, "정리", typ="ListItem", contains=True)
        m.click(x - 200, y)  # 줄을 눌러 선택(삭제 버튼이 보이게)
        press("삭제", typ="Button")
        step("삭제 → 목록에서 사라지고 실행 취소 안내", P(lambda d: len(d["tasks"]) == 2 and d["undo"] != ""))
        press("실행 취소", typ="Button")
        step("실행 취소 → 되살아남", P(lambda d: len(d["tasks"]) == 3 and d["undo"] == ""))
        press("정리", typ="ListItem")  # 선택 해제(메일 답장으로 돌려놓기)
        press("메일 답장", typ="ListItem")
        P(lambda d: d["session_target"] == "이번 세션 → 메일 답장")

        # ---- 1분 집중 두 번: 할 일에 하나, 미할당 하나 ----
        for k in range(24):
            press("이번 세션 1분 줄이기")
        step("길이 01:00", P(lambda d: d["time"] == "01:00"))
        press("시작", typ="Button")
        P(lambda d: d["status"] == "running")
        time.sleep(61)
        step("1분 집중 완료 → 선택한 할 일에 1회·1분(AC-05)",
             P(lambda d: d["mode"] == "short_break" and any(t["title"] == "메일 답장" and t["progress"] == "1 / 2" and t["time"] == "1분" for t in d["tasks"]), 5))
        press("집중", typ="TabItem")
        press("메일 답장", typ="ListItem")  # 선택 해제 → 미할당
        P(lambda d: "할 일 없음" in d["session_target"])
        for k in range(24):
            press("이번 세션 1분 줄이기")
        press("시작", typ="Button")
        time.sleep(61)
        step("할 일 없이 완료 → 미할당 1건(AC-06)", P(lambda d: d["unassigned"] == 1, 5))

        # ---- 4-4 기록 ----
        press("기록 · 미할당 1", typ="Button")
        step("기록 화면(미할당만)", P(lambda d: d["page"] == 1 and len(d["records"]) == 1))
        press("할당", typ="Button")
        time.sleep(0.6)
        press("보고서 쓰기", typ="Button")
        step("사후 할당 → 할 일 집계 증가, 미할당 0(AC-06)",
             P(lambda d: d["unassigned"] == 0 and any(t["title"] == "보고서 쓰기" and t["time"] == "1분" for t in d["tasks"])))
        press("전체", typ="TabItem")
        P(lambda d: len(d["records"]) == 2)
        press("변경", typ="Button", nth=0)
        time.sleep(0.6)
        press("할당 해제", typ="Button")
        step("할당 해제 → 다시 미할당 1(AC-06 집계 일치)", P(lambda d: d["unassigned"] == 1))
        press("기록 삭제", typ="Button", nth=0)
        step("기록 삭제 → 실행 취소 안내(D-09)", P(lambda d: len(d["records"]) == 1 and d["undo"] != ""))
        press("실행 취소", typ="Button")
        step("기록 삭제 실행 취소", P(lambda d: len(d["records"]) == 2))

        # ---- 설정 ----
        press("설정", typ="Button")
        P(lambda d: d["page"] == 2)
        press("집중 길이 늘리기")
        press("집중이 끝나면 휴식을 자동으로 시작", typ="CheckBox")
        time.sleep(0.4)
        press("집중 길이 줄이기")
        press("집중이 끝나면 휴식을 자동으로 시작", typ="CheckBox")
        step("설정 화면 조작(길이, 자동 시작)", True)
        press("할 일", typ="Button")

        # ---- 4-5 창 닫기(X) ----
        mw = a.main_window()
        f = wt.RECT()
        ctypes.windll.dwmapi.DwmGetWindowAttribute(mw["hwnd"], 9, ctypes.byref(f), ctypes.sizeof(f))
        # 제목 표시줄의 닫기 단추 자리(보이는 창 오른쪽 위). 누르기 전에 그 지점이 앱 창인지 확인한다.
        m.click(f.right - 40, f.top + 25)
        step("닫기(X) 처음 → 창 안 안내(P-12)", P(lambda d: "트레이" in d["notice"] and d["visible"]))
        press("트레이로 숨기기", typ="Button")
        step("트레이로 숨기기 → 창 숨김, 프로세스 유지(AC-09)", P(lambda d: not d["visible"]) and a.alive())

        # ---- 한글 조합 유실 우회(#10861) 확인: 새 화면의 두 입력 칸 ----
        a.send("show")
        P(lambda d: d["visible"])
        time.sleep(0.6)
        activate(a, m, anchor="이번 세션 → 할 일 없음(미할당으로 기록)")
        import tkinter
        helper = tkinter.Tk()
        helper.title("앱 시험 도움 창")
        mw = a.main_window()
        hx, hy = max(mw["rect"][0] - 340, 0), mw["rect"][1] + 40
        helper.geometry(f"300x120+{hx}+{hy}")
        helper.attributes("-topmost", True)
        helper.update()
        try:
            press("할 일 추가 (Enter)", typ="Edit")
            ime_set_hangul(True)
            m.keys("gksrmf")  # 한 + 글(조합 중)
            time.sleep(0.4)
            composing = a.last().get("add_text")
            helper.update()
            hr = wt.RECT(); u32.GetWindowRect(helper.winfo_id(), ctypes.byref(hr))
            m.check_user()
            m.click(hx + 150, hy + 80, guard=False)  # 이 스크립트가 띄운 도움 창(앱 아님)만 누른다
            helper.update()
            time.sleep(0.6)
            p = a.last()
            step("할 일 칸: 조합 중 다른 창으로 포커스 이동 → 마지막 글자 유지", p.get("add_text") == "한글",
                 add_text=p.get("add_text"), while_composing=composing)
            activate(a, m, anchor="이번 세션 → 할 일 없음(미할당으로 기록)")
            press("추가", typ="Button")
            step("한글 할 일 추가·저장", P(lambda d: any(t["title"] == "한글" for t in d["tasks"])))
            # 수정 칸
            press("한글", typ="ListItem")
            press("수정", typ="Button")
            P(lambda d: d["editing"])
            ime_set_hangul(True)
            m.keys("dlfrl")  # 일 + 기(조합 중) — 수정 칸은 전체 선택 상태라 "일기"로 바뀐다
            time.sleep(0.4)
            helper.update()
            m.check_user()
            m.click(hx + 150, hy + 80, guard=False)
            helper.update()
            time.sleep(0.6)
            p = a.last()
            step("수정 칸: 전체 선택 후 한글 → 교체, 포커스 이동에도 마지막 글자 유지", p.get("edit_text") == "일기", edit_text=p.get("edit_text"))
            activate(a, m, anchor="이번 세션 → 한글")
            press("저장", typ="Button")
            step("수정한 한글 제목 저장", P(lambda d: any(t["title"] == "일기" for t in d["tasks"])))
            ime_set_hangul(False)
        finally:
            helper.destroy()
    except Abort as e:
        r["aborted"] = str(e)
        print("중단:", e)
    finally:
        u32.SetCursorPos(cursor.x, cursor.y)
        if a.alive():
            a.send("quit")
            try:
                a.p.wait(5)
            except Exception:
                a.stop()
    r["passed"] = not r.get("aborted") and all(s["ok"] for s in r["steps"])
    print("전체:", "통과" if r["passed"] else "실패/중단", f'{sum(s["ok"] for s in r["steps"])}/{len(r["steps"])}')
    Path(out_json).write_text(json.dumps(r, ensure_ascii=False, indent=1), encoding="utf-8")
    return r


if __name__ == "__main__":
    run(sys.argv[1], sys.argv[2], int(sys.argv[3]) if len(sys.argv) > 3 else 1800)
