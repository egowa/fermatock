"""키보드만으로 쓰기 시험(AC-15, docs/15-keyboard-only.md). 시작·초기화 클릭음 횟수도 본다(TAKT_SILENT라 실제 소리는 안 냄): 실제 fermatock.exe에 키 메시지를 보내 마우스 없이 화면마다 할 일을 끝까지 해 본다
(할 일, 기록·미할당 붙이기, 확인 질문, 설정, 키 도움말, 입력 칸).

입력 장치(SendInput)를 쓰지 않는다: 앱 자신의 창에 WM_KEYDOWN/WM_CHAR/WM_KEYUP을 PostMessage로 넣을 뿐이라
사용자의 키보드·마우스·맨 앞 창을 건드리지 않는다. 그래서 Ctrl·Alt·Shift 조합은 여기서 보내지 못한다
(Windows가 수식키 상태를 실제 입력에서만 읽는다). 조합 키는 자동 테스트(tests/keyboard.rs)가 같은 표로 확인한다.
상태는 앱이 쓰는 probe 파일(TAKT_PROBE)로 읽는다. 시험용 임시 데이터 폴더를 쓰고, 띄운 앱만 끝낸다.

    py -3 tools/test_keyboard.py <fermatock.exe> <결과.json>
    py -3 tools/hidden.py tools/test_keyboard.py <fermatock.exe> <결과.json>    # 창을 화면에 내놓지 않고
"""
import ctypes, json, os, subprocess, sys, tempfile, time
from ctypes import wintypes as wt
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import winproc as sl  # noqa: E402

os.environ["TAKT_VIM"] = "1"  # 새 저장 파일은 Vim 키가 꺼져 있다. 글자 키로 시험하므로 켠다

u32 = ctypes.windll.user32
u32.PostMessageW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
u32.MapVirtualKeyW.argtypes = [wt.UINT, wt.UINT]
WM_KEYDOWN, WM_KEYUP, WM_CHAR = 0x100, 0x101, 0x102
VK = {"Space": 0x20, "Enter": 0x0D, "Esc": 0x1B, "Tab": 0x09, "Delete": 0x2E, "↑": 0x26, "↓": 0x28, "←": 0x25,
      "→": 0x27, "Home": 0x24, "End": 0x23, "F1": 0x70, "F2": 0x71}
EXT = {"Delete", "↑", "↓", "←", "→", "Home", "End"}
CHAR = {"Space": " ", "Enter": "\r", "Esc": "\x1b", "Tab": "\t"}


def post_key(hwnd, name):
    if name in VK:
        vk = VK[name]
        ch = CHAR.get(name)
    else:
        ch = name
        vk = ord(name.upper()) if name.isalpha() else u32.VkKeyScanW(ord(name)) & 0xFF
    sc = u32.MapVirtualKeyW(vk, 0)
    ext = (1 << 24) if name in EXT else 0
    down = 1 | (sc << 16) | ext
    up = down | (1 << 30) | (1 << 31)
    u32.PostMessageW(hwnd, WM_KEYDOWN, vk, down)
    if ch is not None:
        u32.PostMessageW(hwnd, WM_CHAR, ord(ch), down)
    u32.PostMessageW(hwnd, WM_KEYUP, vk, up & 0xFFFFFFFF)


def post_text(hwnd, text):
    """영문·숫자·공백만(키 메시지로 보낸다. 한글은 입력기가 필요해 이 방법으로는 못 넣는다)."""
    for c in text:
        post_key(hwnd, "Space" if c == " " else c)
        time.sleep(0.03)


class Run:
    def __init__(self, exe, extra=(), vim=True):
        self.data = Path(tempfile.mkdtemp(prefix="takt-key-"))
        self.probe = self.data / "probe.json"
        env = dict(os.environ, TAKT_PROBE=str(self.probe), TAKT_PROBE_POLL="1", TAKT_SILENT="1", TAKT_VIM="1" if vim else "0")
        self.p = subprocess.Popen([exe, "--data", str(self.data), *extra], env=env)
        self.hwnd = None
        t0 = time.time()
        while time.time() - t0 < 15:
            ws = [w for w in sl.windows([self.p.pid]) if sl.APP_NAME in w["title"]]
            if ws and self.probe.exists():
                self.hwnd = ws[0]["hwnd"]
                break
            time.sleep(0.1)
        if not self.hwnd:
            raise RuntimeError("창을 찾지 못함")
        sl.park(self.hwnd)
        time.sleep(0.8)

    def state(self):
        for _ in range(20):
            try:
                return json.loads(self.probe.read_text(encoding="utf-8"))
            except Exception:
                time.sleep(0.05)
        raise RuntimeError("probe 읽기 실패")

    def key(self, *names, wait=0.25):
        for n in names:
            post_key(self.hwnd, n)
            time.sleep(0.06)
        time.sleep(wait)
        return self.state()

    def text(self, s, wait=0.3):
        post_text(self.hwnd, s)
        time.sleep(wait)
        return self.state()

    def close(self):
        self.p.kill()
        self.p.wait()


def main():
    exe, out = sys.argv[1], sys.argv[2]
    results = []

    def check(name, ok, detail=""):
        results.append({"step": name, "ok": bool(ok), "detail": detail})
        print(("통과 " if ok else "실패 ") + name + (f"  ({detail})" if detail else ""))

    def goto(r, row, down="j"):
        """설정 화면에서 그 줄까지 키로 간다."""
        s = r.key("Home", wait=0.15)
        for _ in range(40):
            if s["keys"]["setting"]["row"] == row:
                break
            s = r.key(down, wait=0.1)
        return s

    # ---------- 할 일 화면, 확인 질문, 키 도움말, 설정 (Vim 켬. 표준 키도 함께) ----------
    r = Run(exe)
    try:
        s = r.state()
        check("처음 포커스는 시작 단추(01 문서 3.3절)", s["focus"].startswith("시작"), s["focus"])
        # AC-01: Space 한 번으로 시작
        s = r.key("Space")
        check("Space → 집중 진행(AC-01)", s["status"] == "running", s["status"])
        s = r.key("Space")
        check("Space → 일시정지", s["status"] == "paused", s["status"])
        # Vim(켜고 시작): o → 추가 칸, 글자, Enter, Esc
        s = r.key("o")
        check("o → 할 일 추가 칸(Insert)", s["typing"] and "할 일 추가" in s["focus"], s["focus"])
        s = r.text("jkrdo 123 hl")
        check("입력 칸에서 글자 키와 숫자 키는 글자로(AC-16): 타이머·모드·화면 그대로", s["status"] == "paused" and s["mode"] == "focus" and s["page"] == 0 and not s["tasks"],
              f"status={s['status']} mode={s['mode']} page={s['page']} 칸={s['add_text']}")
        s = r.key("Enter")
        s = r.text("mail")
        s = r.key("Enter")
        s = r.text("slides")
        s = r.key("Esc")
        titles = [t["title"] for t in s["tasks"]]
        check("Enter로 추가, Vim Esc는 남은 글자를 추가하고 나감", titles == ["jkrdo 123 hl", "mail", "slides"] and not s["typing"], str(titles))
        s = r.key("j", "j")
        check("j j → 커서 둘째 줄, 포커스도 그 줄", s["cursor"] == s["tasks"][1]["id"] and s["focus"] == "할 일: mail", f"{s['cursor']} {s['focus']}")
        s = r.key("Enter")
        check("Enter → 이번 세션 대상 선택", s["tasks"][1]["selected"] and s["session_target"].endswith("mail"), s["session_target"])
        s = r.key("i")
        check("i → 수정 칸", s["editing"] and s["typing"], s["focus"])
        s = r.key("End")
        s = r.text(" reply")
        s = r.key("Esc")
        titles = [t["title"] for t in s["tasks"]]
        check("Vim Esc → 수정 저장(01 문서 3.4절)", titles[1] == "mail reply" and not s["editing"], str(titles))
        s = r.key("x")
        titles = [t["title"] for t in s["tasks"]]
        check("x → 완료(목록에서 빠짐)", titles == ["jkrdo 123 hl", "slides"] and len(s["done_tasks"]) == 1, str(titles))
        # 완료한 할 일을 펼치는 단추도 위아래 키로 간다
        s = r.key("j")
        check("j(마지막 할 일 아래) → '완료한 할 일 보기' 단추", s["keys"]["done_cursor"] and s["focus"].startswith("완료한 할 일"), s["focus"])
        s = r.key("Enter")
        check("Enter → 완료한 할 일 펼치기", s["show_done"], str(s["show_done"]))
        s = r.key("j")
        check("j → 완료한 할 일 줄", s["cursor"] == s["done_tasks"][0]["id"] and s["focus"] == "할 일: mail reply", s["focus"])
        s = r.key("k", "Enter", "k")
        check("k Enter k → 접고 마지막 할 일로", not s["show_done"] and s["cursor"] == s["tasks"][1]["id"], f"{s['show_done']} {s['focus']}")
        s = r.key("d", "d")
        titles = [t["title"] for t in s["tasks"]]
        check("dd → 삭제 + 실행 취소 줄", len(titles) == 1 and s["undo"] != "", f"{titles} / {s['undo']}")
        s = r.key("u")
        check("u → 실행 취소", len(s["tasks"]) == 2, str([t["title"] for t in s["tasks"]]))
        # 표준 키(Vim도 켜진 채 동작): ↑ ↓ Home End F2 Delete
        s = r.key("Home")
        check("Home → 첫 줄", s["cursor"] == s["tasks"][0]["id"], str(s["cursor"]))
        s = r.key("F2")
        check("F2 → 수정 칸", s["editing"], s["focus"])
        s = r.key("Esc")
        check("Esc(Vim) → 바꾼 것 없이 저장하고 나감", not s["editing"] and s["tasks"][0]["title"] == "jkrdo 123 hl", s["tasks"][0]["title"])
        s = r.key("Delete")
        check("Delete → 삭제", len(s["tasks"]) == 1 and s["undo"] != "", s["undo"])

        # 확인 질문: r → 질문(포커스는 계속하기). 좌우·Tab으로 단추를 옮기고 Enter로 누른다. y 버리기, n·Esc 계속하기
        s = r.key("Space")
        s = r.key("r")
        check("r(진행 중 집중) → 확인 질문, 포커스는 '계속하기'", s["confirm"] != "" and s["focus"].startswith("계속하기"), s["focus"])
        s = r.key("Enter")
        check("Enter → 계속하기(버리지 않음)", s["confirm"] == "" and s["status"] == "running", s["status"])
        s = r.key("r")
        s = r.key("Esc")
        check("Esc → 계속하기", s["confirm"] == "" and s["status"] == "running", s["status"])
        s = r.key("r")
        s = r.key("Tab")
        check("질문 중 Tab → '버리기' 단추로", s["focus"].startswith("버리기") and s["keys"]["confirm_discard"], s["focus"])
        s = r.key("Tab")
        check("Tab 한 번 더 → 다시 '계속하기'(두 단추 밖으로 나가지 않음)", s["focus"].startswith("계속하기") and not s["keys"]["confirm_discard"], s["focus"])
        s = r.key("→")
        a = s["focus"]
        s = r.key("←")
        check("→ ← 로 단추 옮기기", a.startswith("버리기") and s["focus"].startswith("계속하기"), f"{a} / {s['focus']}")
        s = r.key("l")
        a = s["focus"]
        s = r.key("j", "3", ",")
        check("h l로도 옮기고, 답하기 전에는 다른 키가 끼어들지 않음", a.startswith("버리기") and s["confirm"] != "" and s["page"] == 0 and s["mode"] == "focus" and s["focus"].startswith("버리기"),
              f"{a} / page={s['page']} mode={s['mode']} {s['focus']}")
        s = r.key("Enter")
        check("'버리기'에서 Enter → 버림(준비 상태), 포커스는 기본 자리", s["confirm"] == "" and s["status"] == "ready" and s["focus"] != "" and not s["focus"].startswith("버리기"), f"{s['status']} {s['focus']}")
        s = r.key("Space", "r", "n")
        check("n → 계속하기", s["confirm"] == "" and s["status"] == "running", s["status"])
        s = r.key("r", "y")
        check("y → 버리기", s["confirm"] == "" and s["status"] == "ready", s["status"])

        # 모드: 숫자 1 2 3 (좌우 화살표는 영역 이동)
        s = r.key("2")
        a = s["mode"]
        s = r.key("3")
        b = s["mode"]
        s = r.key("1")
        check("2 3 1 → 짧은 휴식, 긴 휴식, 집중", (a, b, s["mode"]) == ("short_break", "long_break", "focus"), f"{a} {b} {s['mode']}")

        # 키 도움말
        s = r.key("F1")
        check("F1 → 키 도움말, 포커스는 닫기", s["help"] and s["focus"].startswith("닫기"), s["focus"])
        s = r.key("j", "End", "2", "r", ",")
        check("도움말에서 위아래 키는 넘기기만, 다른 키는 듣지 않음", s["help"] and s["status"] == "ready" and s["mode"] == "focus" and s["page"] == 0, f"{s['status']} {s['mode']} page={s['page']}")
        s = r.key("Esc")
        check("Esc → 도움말 닫기", not s["help"], "")

        # 설정: 위아래로 줄, 좌우로 값, Enter·Space로 켜고 끄기
        s = r.key(",")
        check(", → 설정 화면, 커서와 포커스는 첫 줄(집중 길이)", s["page"] == 2 and s["keys"]["setting"]["row"] == "FocusLen" and s["focus"].startswith("집중 길이"), s["focus"])
        s = r.key("l")
        a = s["keys"]["focus_min"]
        s = r.key("h", "h")
        b = s["keys"]["focus_min"]
        s = r.key("+")
        check("l h h + → 집중 길이 26, 24, 25분", (a, b, s["keys"]["focus_min"]) == (26, 24, 25), f"{a} {b} {s['keys']['focus_min']}")
        s = r.key("↓", "j")
        check("↓ j → 셋째 줄(긴 휴식 길이)로, 포커스도 그 줄", s["keys"]["setting"]["row"] == "LongLen" and s["focus"].startswith("긴 휴식 길이"), s["focus"])
        s = goto(r, "AutoBreaks")
        s = r.key("Enter")
        a = s["keys"]["auto_breaks"]
        s = r.key("Space")
        b = s["keys"]["auto_breaks"]
        s = r.key("l")
        c = s["keys"]["auto_breaks"]
        s = r.key("h")
        check("켜고 끄는 줄: Enter 켬, Space 끔, l 켬, h 끔(타이머는 그대로)", (a, b, c, s["keys"]["auto_breaks"]) == (True, False, True, False) and s["status"] == "ready",
              f"{a} {b} {c} {s['keys']['auto_breaks']} {s['status']}")
        s = goto(r, "Theme")
        s = r.key("l", wait=0.5)
        a = s["theme"]
        s = r.key("l", wait=0.5)
        b = s["theme"]
        s = r.key("h", "h", wait=0.5)
        check("테마 줄: l l → 라이트, 다크, h h → 시스템", (a, b, s["theme"]) == ("light", "dark", "system"), f"{a} {b} {s['theme']}")
        s = goto(r, "Vim")
        s = r.key("Enter")
        a = s["vim"]
        s = r.key("Enter")
        check("Vim 줄: Enter로 끄고 다시 켬", (a, s["vim"]) == (False, True), f"{a} {s['vim']}")
        s = goto(r, "Volume")
        s = r.key("h")
        check("음량 줄: h → 60%", s["volume"] == 60, str(s["volume"]))
        s = goto(r, "FocusVoice")
        n0, v0 = s["sounds_played"], s["focus_voice"]
        s = r.key("l")
        a = (s["sounds_played"], s["focus_voice"])
        s = r.key("Enter")
        check("소리 줄: l → 다음 음색(바로 들려줌), Enter → 들어 보기", a[0] == n0 + 1 and a[1] != v0 and s["sounds_played"] == n0 + 2, f"{n0},{v0} → {a} → {s['sounds_played']}")
        s = goto(r, "ColorTarget")
        s = r.key("l")
        check("색 대상 줄: l → 짧은 휴식", s["keys"]["setting"]["target"] == 1, str(s["keys"]["setting"]))
        s = r.key("j", "l", "l")
        a = dict(s["keys"]["setting"]), list(s["colors"]["custom"])
        s = r.key("Enter")
        check("색 견본 줄: l l로 고르고 Enter로 그 색을 씀", a[0]["row"] == "ColorPreset" and a[0]["preset"] == 2 and a[1][1] == "" and s["colors"]["custom"][1] != "",
              f"{a} → {s['colors']['custom']}")
        s = r.key("j", "Enter")
        check("색 값 줄: Enter → 색 값 칸에 들어감", s["typing"] and "색 값" in s["focus"], s["focus"])
        s = r.text("336699")
        s = r.key("Enter")
        a = s["colors"]["custom"][1]
        s = r.key("Esc")
        check("색 값을 적고 Enter → 적용, Esc → 칸에서 나와 그 줄로", a == "#336699" and not s["typing"] and s["keys"]["setting"]["row"] == "ColorValue" and "색 값" in s["focus"], f"{a} {s['focus']}")
        s = r.key("l", "Enter")
        check("색 값 줄: l로 '기본으로' 단추, Enter → 그 색만 기본으로", s["colors"]["custom"][1] == "", str(s["colors"]["custom"]))
        s = r.key("End")
        a = s["focus"]
        s = r.key("Enter")
        check("End → 마지막 줄(정보), Enter → 정보 화면", s["page"] == 3 and "정보" in a, f"{a} page={s['page']}")
        s = r.key("j", "j")
        s = r.key("Esc")
        check("Esc → 할 일 화면", s["page"] == 0, str(s["page"]))
        s = r.key(",")
        check("설정을 다시 열면 보던 줄에 커서", s["keys"]["setting"]["row"] == "About", s["keys"]["setting"]["row"])
        # 설정에서 Tab: 줄마다 한 번씩(줄 안의 단추마다 서지 않는다)
        s = r.key("Home")
        seen = []
        for _ in range(4):
            s = r.key("Tab", wait=0.12)
            seen.append(s["keys"]["setting"]["row"])
        check("설정에서 Tab도 줄을 차례로 옮긴다", seen == ["ShortLen", "LongLen", "Interval", "AutoBreaks"], str(seen))
        s = r.key("Esc")

        # Tab 순서 한 바퀴(입력 장치 없이)
        seen = []
        for _ in range(22):
            s = r.key("Tab", wait=0.12)
            seen.append(s["focus"])
        check("Tab으로 화면을 한 바퀴 돈다", "할 일 추가 (Enter)" in " ".join(seen) and any(x.startswith("시작") or x.startswith("일시정지") for x in seen), " → ".join(seen))
        r.key("Esc", "Esc")
    finally:
        r.close()

    # ---------- 기록 화면: 미할당 기록을 할 일에 붙이기 (Vim 키) ----------
    r = Run(exe, ["--demo"])
    try:
        s = r.state()
        un0 = s["unassigned"]
        s = r.key("l")
        check("l → 미할당 영역, 첫 기록에 커서와 포커스", s["page"] == 1 and s["keys"]["unassigned_only"] and s["records"] and s["keys"]["record_cursor"] == s["records"][0]["id"] and s["focus"].startswith("기록:"),
              f"page={s['page']} {s['focus']}")
        s = r.key("j")
        a = s["keys"]["record_cursor"]
        s = r.key("k")
        check("j k → 기록 사이 이동", len(s["records"]) < 2 or (a == s["records"][1]["id"] and s["keys"]["record_cursor"] == s["records"][0]["id"]), f"{a} {s['keys']['record_cursor']}")
        s = r.key("Enter", wait=0.4)
        asg = s["keys"]["assign"]
        check("Enter → 붙일 할 일 고르기 목록(첫 줄에서 시작)", asg is not None and asg["pick"] == 0 and len(asg["rows"]) >= 2, str(asg))
        s = r.key("Space", "l", "2")
        check("고르는 동안 다른 키는 듣지 않음", s["keys"]["assign"] is not None and s["status"] == "ready" and s["mode"] == "focus" and s["keys"]["unassigned_only"], f"{s['status']} {s['mode']}")
        s = r.key("j")
        want = s["keys"]["assign"]["rows"][1]
        check("j → 둘째 할 일", s["keys"]["assign"]["pick"] == 1, str(s["keys"]["assign"]["pick"]))
        s = r.key("Enter", wait=0.4)
        check("Enter → 그 할 일에 붙음(미할당이 하나 줄고 목록이 닫힘)", s["unassigned"] == un0 - 1 and s["keys"]["assign"] is None, f"미할당 {un0}→{s['unassigned']}")
        check("붙인 뒤에도 키가 먹통이 되지 않음(포커스는 다음 기록이나 시작 단추)", s["focus"].startswith("기록:") or s["focus"].startswith("시작"), s["focus"])
        if s["records"]:
            s = r.key("Enter", wait=0.4)
            asg = s["keys"]["assign"]
            check("다시 Enter → 방금 붙인 할 일에서 시작", asg is not None and asg["rows"][asg["pick"]] == want, f"{asg} / {want}")
            s = r.key("Esc")
            check("Esc → 고르기만 닫힘(기록 화면 그대로)", s["keys"]["assign"] is None and s["page"] == 1, f"page={s['page']}")
        s = r.key("l")
        check("l → 전체 기록 영역", s["page"] == 1 and not s["keys"]["unassigned_only"] and len(s["records"]) >= 2, f"{len(s['records'])}줄")
        n = len(s["records"])
        assigned = next((i for i, x in enumerate(s["records"]) if x["task"] != "미할당"), None)
        s = r.key("Home")
        for _ in range(assigned or 0):
            s = r.key("j", wait=0.1)
        s = r.key("Enter", wait=0.4)
        asg = s["keys"]["assign"]
        check("붙어 있는 기록에서 Enter → 목록 맨 끝에 '할당 해제'", asg is not None and asg["rows"][-1] == "할당 해제", str(asg and asg["rows"][-3:]))
        un1 = s["unassigned"]
        s = r.key("End", "Enter", wait=0.4)
        check("End Enter → 할당 해제(미할당이 하나 늘어남)", s["unassigned"] == un1 + 1 and len(s["records"]) == n, f"미할당 {un1}→{s['unassigned']}")
        s = r.key("d", "d")
        check("dd → 기록 삭제 + 실행 취소 줄", len(s["records"]) == n - 1 and s["undo"] != "", s["undo"])
        s = r.key("u")
        check("u → 실행 취소", len(s["records"]) == n, f"{len(s['records'])}줄")
        s = r.key("l")
        a = (s["page"], s["keys"]["unassigned_only"])
        s = r.key("h")
        b = (s["page"], s["keys"]["unassigned_only"])
        s = r.key("h")
        c = s["page"]
        s = r.key("h")
        check("l(끝에서 멈춤) h h h → 전체, 미할당, 할 일, 할 일", (a, b, c, s["page"]) == ((1, False), (1, True), 0, 0) and s["mode"] == "focus", f"{a} {b} {c} {s['page']} {s['mode']}")
    finally:
        r.close()

    # ---------- 같은 일을 표준 키만으로(Vim 끔) ----------
    r = Run(exe, ["--demo"], vim=False)
    try:
        s = r.state()
        un0 = s["unassigned"]
        s = r.key("l", "j", "x", ",")
        check("Vim을 끄면 글자 키는 아무 일도 하지 않음", s["page"] == 0 and s["cursor"] == -1 and not s["done_tasks"] or s["page"] == 0 and s["cursor"] == -1, f"page={s['page']} cursor={s['cursor']}")
        s = r.key("→")
        check("→ → 미할당 영역, 첫 기록에 커서", s["page"] == 1 and s["keys"]["unassigned_only"] and s["keys"]["record_cursor"] == s["records"][0]["id"], s["focus"])
        s = r.key("↓", "Enter", wait=0.4)
        s = r.key("↓", "Enter", wait=0.4)
        check("↓ Enter ↓ Enter → 둘째 기록을 둘째 할 일에 붙임", s["unassigned"] == un0 - 1 and s["keys"]["assign"] is None, f"미할당 {un0}→{s['unassigned']}")
        s = r.key("→")
        n = len(s["records"])
        s = r.key("End", "Delete")
        check("→ End Delete → 전체 기록의 마지막 줄 삭제", not s["keys"]["unassigned_only"] and len(s["records"]) == n - 1 and s["undo"] != "", s["undo"])
        s = r.key("←", "←")
        check("← ← → 할 일 화면", s["page"] == 0 and s["mode"] == "focus", f"page={s['page']} mode={s['mode']}")
        # 확인 질문을 표준 키로: 진행 중 집중에서 2(짧은 휴식) → 질문 → → → Enter
        s = r.key("Space", "2")
        check("진행 중 집중에서 2 → 확인 질문, 포커스는 '계속하기'", s["confirm"] != "" and s["focus"].startswith("계속하기") and s["mode"] == "focus", s["focus"])
        s = r.key("h", "l")
        check("Vim을 끄면 질문에서 h l은 단추를 옮기지 않음", s["focus"].startswith("계속하기"), s["focus"])
        s = r.key("→", "Enter")
        check("→ Enter → 버리고 짧은 휴식으로", s["confirm"] == "" and s["mode"] == "short_break" and s["status"] == "ready", f"{s['mode']} {s['status']}")
        s = r.key("1", "Space", "3", "n")
        check("1 Space 3 n → 집중을 이어감", s["confirm"] == "" and s["mode"] == "focus" and s["status"] == "running", f"{s['mode']} {s['status']}")
        # 설정을 표준 키로: 설정 단추까지 Tab, Enter, ↓ →, Esc
        s = r.key("Space")
        for _ in range(20):
            s = r.key("Tab", wait=0.1)
            if s["focus"].startswith("설정 화면"):
                break
        s = r.key("Enter", wait=0.5)
        check("Tab으로 설정 단추, Enter → 설정 화면(커서는 첫 줄)", s["page"] == 2 and s["keys"]["setting"]["row"] == "FocusLen" and s["focus"].startswith("집중 길이"), s["focus"])
        s = r.key("→", "↓", "↓", "↓", "↓", "Space")
        check("→ ↓↓↓↓ Space → 집중 26분, 자동 휴식 켬", s["keys"]["focus_min"] == 26 and s["keys"]["auto_breaks"], f"{s['keys']['focus_min']} {s['keys']['auto_breaks']}")
        s = r.key("Esc")
        check("Esc → 할 일 화면", s["page"] == 0, str(s["page"]))
    finally:
        r.close()

    # AC-18 실제 앱: 1분 집중 완료 → 소리 1번
    r = Run(exe)
    try:
        n = 0
        s = r.state()
        while s["time"] != "01:00" and n < 40:
            s = r.key("-", wait=0.08)
            n += 1
        check("- 키로 이번 세션 1분(D-06)", s["time"] == "01:00", f"{s['time']} ({n}번)")
        s = r.key("Space")
        check("Space(시작 단추) → 클릭음 1번", s.get("clicks_played") == 1 and s.get("last_click") == "start", f"{s.get('clicks_played')} {s.get('last_click')}")
        t0 = time.time()
        while time.time() - t0 < 75:
            s = r.state()
            if s["sounds_played"] > 0 and s["status"] != "running":
                break
            time.sleep(0.5)
        time.sleep(3)
        s = r.state()
        check("1분 집중 완료 → 알림음 정확히 1번(AC-18)", s["sounds_played"] == 1 and s["last_sound"].endswith(":focus"), f"{s['sounds_played']} {s['last_sound']}")
        check("완료는 클릭음을 내지 않음", s["clicks_played"] == 1, str(s["clicks_played"]))
        s = r.key("r")
        check("r(초기화 단추) → 클릭음, 낮은 소리 쪽", s["clicks_played"] == 2 and s["last_click"] == "reset", f"{s['clicks_played']} {s['last_click']}")
    finally:
        r.close()

    Path(out).parent.mkdir(parents=True, exist_ok=True)
    Path(out).write_text(json.dumps({"exe": exe, "when": time.strftime("%Y-%m-%d %H:%M:%S"), "results": results}, ensure_ascii=False, indent=1), encoding="utf-8")
    bad = [x for x in results if not x["ok"]]
    print(f"{len(results) - len(bad)}/{len(results)} 통과")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
