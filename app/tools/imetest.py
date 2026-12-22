"""한글 입력 시험: 한국어·영어 화면에서 실제 한글 입력기로 제목을 쓰고, 조합 중에 창을 떠나도 마지막 글자가 남는지 본다.
실제 키보드를 쓰므로 안전장치는 mousetest.py와 같다(사용자가 90초 이상 쓰지 않을 때만 시작, 입력이 감지되면 멈춤,
맨 앞 창이 자기 창일 때만 누름). 임시 데이터 폴더를 쓰고, 언어마다 20초쯤 걸린다.

    py -3 tools/imetest.py <fermatock.exe> <결과.json> <그림 폴더> [최대 대기 초=600] [ko|en ...]
"""
import json, os, sys, tempfile, time, tkinter
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import mousetest as mt  # noqa: E402
from motion import grab  # noqa: E402
from systest import Running  # noqa: E402

NAMES = {
    "ko": {"anchor": "집중 · 준비", "field": "할 일 추가 (Enter)", "add": "추가"},
    "en": {"anchor": "Focus · Ready", "field": "Add a task (Enter)", "add": "Add"},
}


def run(exe, lang, out, step):
    os.environ["TAKT_LANG"] = lang
    n = NAMES[lang]
    cursor = mt.wt.POINT()
    mt.u32.GetCursorPos(mt.ctypes.byref(cursor))
    a = Running(exe, Path(tempfile.mkdtemp(prefix="takt-ime-"))).start()
    m = mt.Mouse(a)
    helper = None
    try:
        a.probe(lambda d: d.get("startup_ms", -1) >= 0 and d["visible"], 15)
        time.sleep(1.0)
        mt.activate(a, m, anchor=n["anchor"])
        rect = a.main_window()["rect"]
        hx, hy = max(rect[0] - 340, 0), rect[1] + 40
        helper = tkinter.Tk()
        helper.title("시험 도움 창")
        helper.geometry(f"300x120+{hx}+{hy}")
        helper.attributes("-topmost", True)
        helper.update()
        mt.activate(a, m, anchor=n["anchor"])
        x, y, _ = mt.find(a.pid, n["field"], typ="Edit")
        m.click(x, y)
        mt.ime_set_hangul(True)
        m.keys("gksrmf")  # 한 + 글(조합 중)
        time.sleep(0.4)
        grab(a.main_window()["hwnd"]).save(Path(out) / f"{lang}-ime.png")
        helper.update()
        m.check_user()
        m.click(hx + 150, hy + 80, guard=False)  # 이 스크립트가 띄운 도움 창만 누른다
        helper.update()
        time.sleep(0.6)
        mt.activate(a, m, anchor=n["anchor"])
        x, y, _ = mt.find(a.pid, n["add"], typ="Button")
        m.click(x, y)
        a.probe(lambda d: d["tasks"])
        titles = [t["title"] for t in a.last()["tasks"]]
        step(f"{lang}: 조합 중 다른 창에 다녀와 저장 → 마지막 글자까지 그대로", titles == ["한글"], titles)
        grab(a.main_window()["hwnd"]).save(Path(out) / f"{lang}-ime-saved.png")
        mt.ime_set_hangul(False)
    except mt.Abort as e:
        step(f"{lang}: 중단", False, str(e))
    finally:
        if helper:
            helper.destroy()
        mt.u32.SetCursorPos(cursor.x, cursor.y)
        a.send("quit")
        try:
            a.p.wait(5)
        except Exception:
            a.stop()


def main():
    exe, dest, out = sys.argv[1:4]
    end = time.time() + float(sys.argv[4] if len(sys.argv) > 4 else 600)
    while mt.idle_seconds() < mt.IDLE_NEED:
        if time.time() > end:
            sys.exit("사용자가 PC를 계속 써서 시작하지 않음")
        time.sleep(3)
    r = []

    def step(name, ok, detail=""):
        r.append({"name": name, "ok": bool(ok), "detail": detail})
        print("통과" if ok else "실패", name, detail, flush=True)

    for lang in sys.argv[5:] or NAMES:
        run(exe, lang, out, step)
        if not all(s["ok"] for s in r):
            break
    Path(dest).write_text(json.dumps(r, ensure_ascii=False, indent=1), encoding="utf-8")


if __name__ == "__main__":
    main()
