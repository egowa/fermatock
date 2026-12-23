"""Input method test: writes tasks with real input methods (Korean, Japanese, Chinese pinyin) and checks that the
text being composed neither disappears nor is entered twice, and that letters, Enter and Esc pressed during
composition do not leak through to Vim keys or buttons. Only input methods already registered on this PC are used;
none is installed. The real keyboard is used, so the safeguards are those of real_input.py (start only when the
user has not used the PC for at least 90 seconds, stop when input is detected, press only while the tool's own
window is the foreground window). The test uses a temporary data folder and takes about 25 seconds per language.
At the end it switches the input method back to the original one.

    py -3 tools/test_ime.py <fermatock.exe> <results.json> <screenshot folder> [max wait in seconds=600] [ko|en|ja|zh-CN ...]
"""
import ctypes, json, os, sys, tempfile, time, tkinter
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import real_input as mt  # noqa: E402
from test_motion import grab  # noqa: E402
from test_system import Running  # noqa: E402

KO, JA, ZH = 0x0412, 0x0411, 0x0804
# Interface language: text on the screen, input method (language, conversion mode),
# (keys to type, forms the finished composition may take), whether the input method commits with Enter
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
    raise mt.Abort("could not switch the input method")


def run(exe, lang, out, step):
    os.environ.update(TAKT_LANG=lang, TAKT_VIM="1", TAKT_PROBE_POLL="1", TAKT_SILENT="1")
    n = CASES[lang]
    (tag, conv), (keys, want) = n["ime"], n["type"]
    hkl = layouts().get(tag)
    if not hkl:
        step(f"{lang}: not tested, this PC does not have the input method", True, "skipped")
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
        helper.title("Test helper window")
        helper.geometry(f"300x120+{hx}+{hy}")
        helper.attributes("-topmost", True)
        helper.update()
        mt.activate(a, m, anchor=n["anchor"])

        # 1. Go to another window and come back during composition
        focus_field()
        m.keys(keys)
        time.sleep(0.5)
        s = a.last()
        composing = s["preedit"]
        picture("ime")
        step(f"{lang}: the text being composed is shown while typing", composing != "", {"add_text": s["add_text"], "preedit": composing})
        helper.update()
        m.check_user()
        m.click(hx + 150, hy + 80, guard=False)  # clicks only the helper window that this script opened
        helper.update()
        time.sleep(0.6)
        got = a.last()["add_text"]
        step(f"{lang}: going to another window during composition keeps the text, entered exactly once", got in want, got)
        mt.activate(a, m, anchor=n["anchor"])
        press_add()
        a.probe(lambda d: d["tasks"])
        step(f"{lang}: saved with the Add button", len(titles()) == 1 and titles()[0] in want, titles())
        picture("ime-saved")

        # 2. Vim letters, Enter and Esc during composition
        focus_field()
        m.keys("ddjkjkdd")  # as Vim keys these would delete and move
        time.sleep(0.4)
        s = a.last()
        step(f"{lang}: d, j and k during composition are only text",
             len(s["tasks"]) == 1 and s["undo"] == "" and s["typing"] and s["add_text"] + s["preedit"] != "",
             {"add_text": s["add_text"], "preedit": s["preedit"]})
        if n["enter"]:
            m.keys(["enter"])
            time.sleep(0.4)
            s = a.last()
            step(f"{lang}: Enter during composition only commits the text and does not add a task",
                 len(s["tasks"]) == 1 and s["add_text"] != "" and s["preedit"] == "", s["add_text"])
            kept = s["add_text"]
            m.keys(keys)
            time.sleep(0.4)
            for _ in range(4):  # Japanese may take one Esc to go back to the reading and one more to discard the composition
                if a.last()["preedit"]:
                    m.keys(["esc"])
                    time.sleep(0.3)
            s = a.last()
            step(f"{lang}: Esc during composition clears only the composition and stays in the text field",
                 s["typing"] and s["add_text"] == kept and len(s["tasks"]) == 1, s["add_text"])
        m.keys(["enter"])
        time.sleep(0.4)
        s = a.last()
        step(f"{lang}: Enter after committing adds the task", len(s["tasks"]) == 2 and s["add_text"] == "", titles())

        # 3. Text converted with Space (Chinese characters)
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
            step(f"{lang}: text converted with Space is committed and added",
                 len(t) == 3 and any(0x4E00 <= ord(c) <= 0x9FFF for c in t[-1]), t)

        # 4. Outside the text field, Vim keys work even with the input method on
        count = len(titles())
        m.keys(["esc"])
        time.sleep(0.3)
        m.keys("j")
        moved = a.probe(lambda s: not s["typing"] and s["cursor"] > 0, 2) is not None  # -1 when the cursor is on no task
        m.keys("dd")
        gone = a.probe(lambda s: len(s["tasks"]) == count - 1, 2) is not None
        step(f"{lang}: outside the text field the same keys move and delete", moved and gone, titles())
    except mt.Abort as e:
        step(f"{lang}: aborted", False, str(e))
    finally:
        try:
            if hwnd and before and u32.GetForegroundWindow() == hwnd:
                mt.ime_set(False, 0)
                use_layout(hwnd, before)
        except Exception:  # whatever happens, the app is closed below
            print("could not switch the input method back")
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
            sys.exit("not started: the user kept using the PC")
        time.sleep(3)
    r = []

    def step(name, ok, detail=""):
        r.append({"name": name, "ok": bool(ok), "detail": detail})
        print("PASS" if ok else "FAIL", name, detail, flush=True)

    for lang in sys.argv[5:] or CASES:
        run(exe, lang, out, step)
        if any(s["name"].endswith("aborted") for s in r):  # the user came back or the window was covered
            break
    Path(dest).write_text(json.dumps(r, ensure_ascii=False, indent=1), encoding="utf-8")
    print(f"{sum(s['ok'] for s in r)}/{len(r)} passed")


if __name__ == "__main__":
    main()
