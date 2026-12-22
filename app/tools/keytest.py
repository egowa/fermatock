"""5단계 키보드 시험(AC-15, 5-1·5-2). 시작·초기화 클릭음 횟수도 본다(TAKT_SILENT라 실제 소리는 안 냄): 실제 fermatock.exe에 키 메시지를 보내 마우스 없이 주요 흐름을 돌린다.

입력 장치(SendInput)를 쓰지 않는다: 앱 자신의 창에 WM_KEYDOWN/WM_CHAR/WM_KEYUP을 PostMessage로 넣을 뿐이라
사용자의 키보드·마우스·맨 앞 창을 건드리지 않는다. 그래서 Ctrl·Alt·Shift 조합은 여기서 보내지 못한다
(Windows가 수식키 상태를 실제 입력에서만 읽는다). 조합 키는 자동 테스트(tests/keyboard.rs)가 같은 표로 확인한다.
상태는 앱이 쓰는 probe 파일(TAKT_PROBE)로 읽는다. 시험용 임시 데이터 폴더를 쓰고, 띄운 앱만 끝낸다.

    py -3 tools/keytest.py <fermatock.exe> <결과.json>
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
        s = r.text("jkrdo report")
        check("입력 칸에서 j k r d o는 글자로(AC-16)", s["status"] == "paused" and not s["tasks"], f"status={s['status']}")
        s = r.key("Enter")
        s = r.text("mail")
        s = r.key("Enter")
        s = r.text("slides")
        s = r.key("Esc")
        titles = [t["title"] for t in s["tasks"]]
        check("Enter로 추가, Vim Esc는 남은 글자를 추가하고 나감", titles == ["jkrdo report", "mail", "slides"] and not s["typing"], str(titles))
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
        check("x → 완료(목록에서 빠짐)", titles == ["jkrdo report", "slides"] and len(s["done_tasks"]) == 1, str(titles))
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
        check("Esc(Vim) → 바꾼 것 없이 저장하고 나감", not s["editing"] and s["tasks"][0]["title"] == "jkrdo report", s["tasks"][0]["title"])
        s = r.key("Delete")
        check("Delete → 삭제", len(s["tasks"]) == 1 and s["undo"] != "", s["undo"])
        # 초기화 확인: r → 질문(포커스는 계속하기) → Enter = 계속하기
        s = r.key("Space")
        s = r.key("r")
        check("r(진행 중 집중) → 확인 질문, 포커스는 '계속하기'", s["confirm"] != "" and s["focus"].startswith("계속하기"), s["focus"])
        s = r.key("Enter")
        check("Enter → 계속하기(버리지 않음)", s["confirm"] == "" and s["status"] == "running", s["status"])
        s = r.key("r")
        s = r.key("Esc")
        check("Esc → 계속하기", s["confirm"] == "" and s["status"] == "running", s["status"])
        s = r.key("r")
        before = s["focus"]
        s = r.key("Tab")
        check("질문 중 Tab → 다음 단추로", before.startswith("계속하기") and s["focus"] != before, f"{before} → {s['focus']}")
        s = r.key("Esc")
        check("Esc → 질문 거두기(계속), 포커스는 기본 자리", s["confirm"] == "" and s["status"] == "running" and s["focus"] != "", s["focus"])
        # 키 도움말
        s = r.key("F1")
        check("F1 → 키 도움말, 포커스는 닫기", s["help"] and s["focus"].startswith("닫기"), s["focus"])
        s = r.key("Esc")
        check("Esc → 도움말 닫기", not s["help"], "")
        # 화면: , → 설정(포커스 첫 단추), Esc → 할 일
        s = r.key(",")
        check(", → 설정 화면", s["page"] == 2 and "돌아가기" in s["focus"], s["focus"])
        s = r.key("Tab", "Tab")
        check("설정에서 Tab 이동", s["focus"] != "" and "돌아가기" not in s["focus"], s["focus"])
        s = r.key("Esc")
        check("Esc → 할 일 화면", s["page"] == 0, str(s["page"]))
        # Tab 순서 한 바퀴(입력 장치 없이)
        seen = []
        for _ in range(22):
            s = r.key("Tab", wait=0.12)
            seen.append(s["focus"])
        check("Tab으로 화면을 한 바퀴 돈다", "할 일 추가 (Enter)" in " ".join(seen) and any(x.startswith("시작") or x.startswith("일시정지") for x in seen), " → ".join(seen))
        # 소리: 1분 집중을 끝까지
        r.key("Esc", "Esc")
    finally:
        r.close()

    # 기록 화면을 키로만: Tab으로 "기록 화면" → Enter → 할당 단추 → Enter(팝업) → Tab → Enter
    r = Run(exe, ["--demo"])
    try:
        s = r.state()
        un0 = s["unassigned"]
        for _ in range(15):
            s = r.key("Tab", wait=0.1)
            if s["focus"].startswith("기록 화면"):
                break
        s = r.key("Enter")
        check("Tab·Enter → 기록 화면", s["page"] == 1, s["focus"])
        for _ in range(6):
            s = r.key("Tab", wait=0.1)
            if s["focus"].startswith("할당:"):
                break
        check("Tab → 미할당 기록의 '할당' 단추", s["focus"].startswith("할당:"), s["focus"])
        s = r.key("Enter", wait=0.4)
        opened = s["focus"]
        s = r.key("Tab", wait=0.2)
        first = s["focus"]
        s = r.key("Enter", wait=0.4)
        check("팝업에서 Tab·Enter로 할 일에 할당", s["unassigned"] == un0 - 1, f"열림 포커스={opened}, Tab 뒤={first}, 미할당 {un0}→{s['unassigned']}")
        check("팝업을 닫은 뒤 포커스가 기본 자리로(키가 먹통이 되지 않음)", s["focus"].startswith("미할당만"), s["focus"])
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
