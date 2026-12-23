"""입력기 시험: 실제 입력기(한국어, 일본어, 중국어 병음)로 할 일을 쓰고, 조합 중인 글자가 사라지거나 두 번 들어가지 않는지,
조합 중에 누른 글자·Enter·Esc가 Vim 키나 단추로 새지 않는지 본다. 이 PC에 등록된 입력기만 쓰고 새로 설치하지 않는다.
실제 키보드를 쓰므로 안전장치는 real_input.py와 같다(사용자가 90초 이상 쓰지 않을 때만 시작, 입력이 감지되면 멈춤,
맨 앞 창이 자기 창일 때만 누름). 임시 데이터 폴더를 쓰고, 언어마다 25초쯤 걸린다. 끝나면 입력기를 원래 것으로 돌린다.

    py -3 tools/test_ime.py <fermatock.exe> <결과.json> <그림 폴더> [최대 대기 초=600] [ko|en|ja|zh-CN ...]
"""
import ctypes, json, os, sys, tempfile, time, tkinter
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import real_input as mt  # noqa: E402
from test_motion import grab  # noqa: E402
from test_system import Running  # noqa: E402

KO, JA, ZH = 0x0412, 0x0411, 0x0804
# 화면 언어: 화면의 글자들, 입력기(언어, 입력 방식), (칠 글자, 조합이 끝난 모양), Enter로 확정하는 입력기인지
CASES = {
    "ko": {"anchor": "집중 · 준비", "field": "할 일 추가 (Enter)", "add": "추가", "ime": (KO, 1), "type": ("gksrmf", ["한글"]), "enter": False},
    "en": {"anchor": "Focus · Ready", "field": "Add a task (Enter)", "add": "Add", "ime": (KO, 1), "type": ("gksrmf", ["한글"]), "enter": False},
    "ja": {"anchor": "集中 · 開始前", "field": "タスクを追加（Enter）", "add": "追加", "ime": (JA, 0x19), "type": ("nihongo", ["にほんご"]), "enter": True},
    "zh-CN": {"anchor": "专注 · 待开始", "field": "添加任务（Enter）", "add": "添加", "ime": (ZH, 0x401), "type": ("nihao", ["nihao", "ni'hao", "ni hao", "你好"]), "enter": True},
}
u32 = mt.u32
u32.GetKeyboardLayout.restype = ctypes.c_void_p
u32.LoadKeyboardLayoutW.restype = ctypes.c_void_p


def layouts():
    n = u32.GetKeyboardLayoutList(0, None)
    a = (ctypes.c_void_p * n)()
    u32.GetKeyboardLayoutList(n, a)
    return {(x or 0) & 0xFFFF: x for x in a}


def layout_of(hwnd):
    return u32.GetKeyboardLayout(u32.GetWindowThreadProcessId(ctypes.c_void_p(hwnd), None))


def use_layout(hwnd, hkl):
    u32.PostMessageW(ctypes.c_void_p(hwnd), 0x0050, 0, hkl)  # WM_INPUTLANGCHANGEREQUEST
    for _ in range(20):
        time.sleep(0.1)
        if layout_of(hwnd) == hkl:
            return
    raise mt.Abort("입력기를 바꾸지 못함")


def run(exe, lang, out, step):
    os.environ.update(TAKT_LANG=lang, TAKT_VIM="1", TAKT_PROBE_POLL="1", TAKT_SILENT="1")
    n = CASES[lang]
    (tag, conv), (keys, want) = n["ime"], n["type"]
    hkl = layouts().get(tag)
    if not hkl:
        step(f"{lang}: 이 PC에 입력기가 없어 시험하지 않음", True, "건너뜀")
        return
    cursor = mt.wt.POINT()
    u32.GetCursorPos(ctypes.byref(cursor))
    a = Running(exe, Path(tempfile.mkdtemp(prefix="takt-ime-"))).start()
    m = mt.Mouse(a)
    helper = before = hwnd = None
    picture = lambda name: grab(hwnd).save(Path(out) / f"{lang}-{name}.png")
    titles = lambda: [t["title"] for t in a.last().get("tasks", [])]

    def focus_field():
        x, y, _ = mt.find(a.pid, n["field"], typ="Edit")
        m.click(x, y)
        mt.ime_set(True, conv)

    def press_add():
        x, y, _ = mt.find(a.pid, n["add"], typ="Button")
        m.click(x, y)

    try:
        a.probe(lambda d: d.get("startup_ms", -1) >= 0 and d["visible"], 15)
        time.sleep(1.0)
        mt.activate(a, m, anchor=n["anchor"])
        hwnd = a.main_window()["hwnd"]
        before = layout_of(hwnd)
        use_layout(hwnd, hkl)
        rect = a.main_window()["rect"]
        hx, hy = max(rect[0] - 340, 0), rect[1] + 40
        helper = tkinter.Tk()
        helper.title("시험 도움 창")
        helper.geometry(f"300x120+{hx}+{hy}")
        helper.attributes("-topmost", True)
        helper.update()
        mt.activate(a, m, anchor=n["anchor"])

        # 1. 조합 중에 다른 창으로 갔다 온다
        focus_field()
        m.keys(keys)
        time.sleep(0.5)
        s = a.last()
        composing = s["preedit"]
        picture("ime")
        step(f"{lang}: 치는 동안 조합 중인 글자가 보임", composing != "", {"add_text": s["add_text"], "preedit": composing})
        helper.update()
        m.check_user()
        m.click(hx + 150, hy + 80, guard=False)  # 이 스크립트가 띄운 도움 창만 누른다
        helper.update()
        time.sleep(0.6)
        got = a.last()["add_text"]
        step(f"{lang}: 조합 중 다른 창으로 가도 글자가 그대로 한 번만 들어감", got in want, got)
        mt.activate(a, m, anchor=n["anchor"])
        press_add()
        a.probe(lambda d: d["tasks"])
        step(f"{lang}: 추가 단추로 저장", len(titles()) == 1 and titles()[0] in want, titles())
        picture("ime-saved")

        # 2. 조합 중의 Vim 글자·Enter·Esc
        focus_field()
        m.keys("ddjkjkdd")  # Vim이면 삭제·이동
        time.sleep(0.4)
        s = a.last()
        step(f"{lang}: 조합 중의 d·j·k는 글자로만", len(s["tasks"]) == 1 and s["undo"] == "" and s["typing"] and s["add_text"] + s["preedit"] != "",
             {"add_text": s["add_text"], "preedit": s["preedit"]})
        if n["enter"]:
            m.keys(["enter"])
            time.sleep(0.4)
            s = a.last()
            step(f"{lang}: 조합 중 Enter는 글자를 확정할 뿐, 할 일을 추가하지 않음", len(s["tasks"]) == 1 and s["add_text"] != "" and s["preedit"] == "", s["add_text"])
            kept = s["add_text"]
            m.keys(keys)
            time.sleep(0.4)
            for _ in range(4):  # 일본어는 읽는 글자로 한 번, 조합을 버리는 데 한 번 더 걸릴 수 있다
                if a.last()["preedit"]:
                    m.keys(["esc"])
                    time.sleep(0.3)
            s = a.last()
            step(f"{lang}: 조합 중 Esc는 조합만 지우고 입력 칸에 남음", s["typing"] and s["add_text"] == kept and len(s["tasks"]) == 1, s["add_text"])
        m.keys(["enter"])
        time.sleep(0.4)
        s = a.last()
        step(f"{lang}: 확정한 뒤 Enter로 추가", len(s["tasks"]) == 2 and s["add_text"] == "", titles())

        # 3. 스페이스로 바꾼 글자(한자)
        if n["enter"]:
            m.keys(keys)
            m.keys(["space"])
            time.sleep(0.5)
            s = a.last()
            picture("ime-converted")
            m.keys(["enter"])
            time.sleep(0.3)
            if a.last()["add_text"]:
                m.keys(["enter"])
                time.sleep(0.4)
            t = titles()
            step(f"{lang}: 스페이스로 바꾼 글자를 확정해 추가", len(t) == 3 and any(0x4E00 <= ord(c) <= 0x9FFF for c in t[-1]), t)

        # 4. 입력 칸 밖에서는 입력기가 켜진 채로도 Vim 키
        count = len(titles())
        m.keys(["esc"])
        time.sleep(0.3)
        m.keys("j")
        moved = a.probe(lambda s: not s["typing"] and s["cursor"] > 0, 2) is not None  # 고른 할 일이 없으면 -1
        m.keys("dd")
        gone = a.probe(lambda s: len(s["tasks"]) == count - 1, 2) is not None
        step(f"{lang}: 입력 칸 밖에서는 같은 키로 이동·삭제", moved and gone, titles())
    except mt.Abort as e:
        step(f"{lang}: 중단", False, str(e))
    finally:
        try:
            if hwnd and before and u32.GetForegroundWindow() == hwnd:
                mt.ime_set(False, 0)
                use_layout(hwnd, before)
        except Exception:  # 무슨 일이 있어도 아래에서 앱은 끝낸다
            print("입력기를 원래대로 돌리지 못함")
        if helper:
            helper.destroy()
        u32.SetCursorPos(cursor.x, cursor.y)
        a.send("quit")
        try:
            a.p.wait(5)
        except Exception:
            a.stop()


def main():
    exe, dest, out = sys.argv[1:4]
    Path(out).mkdir(parents=True, exist_ok=True)
    end = time.time() + float(sys.argv[4] if len(sys.argv) > 4 else 600)
    while mt.idle_seconds() < mt.IDLE_NEED:
        if time.time() > end:
            sys.exit("사용자가 PC를 계속 써서 시작하지 않음")
        time.sleep(3)
    r = []

    def step(name, ok, detail=""):
        r.append({"name": name, "ok": bool(ok), "detail": detail})
        print("통과" if ok else "실패", name, detail, flush=True)

    for lang in sys.argv[5:] or CASES:
        run(exe, lang, out, step)
        if any(s["name"].endswith("중단") for s in r):  # 사용자가 돌아왔거나 창이 가려졌다
            break
    Path(dest).write_text(json.dumps(r, ensure_ascii=False, indent=1), encoding="utf-8")
    print(f"{sum(s['ok'] for s in r)}/{len(r)} 통과")


if __name__ == "__main__":
    main()
