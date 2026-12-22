"""언어 바꾸기 시험: 시스템 언어로 시작하고, 설정에서 바꾸면 열린 창·안내·트레이 문구가 바로 바뀌고, 다시 켜도 남는지.
키 메시지만 보내고(입력 장치 안 씀) 임시 데이터 폴더를 쓴다. 띄운 창만 끝낸다.

    py -3 tools/langtest.py <fermatock.exe> <결과.json> <그림 폴더>
"""
import json, os, sys, time, winreg
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from floattest import App  # noqa: E402
from motion import grab  # noqa: E402

os.environ.pop("TAKT_LANG", None)  # 실제처럼 시스템 언어로 시작한다


def expected():
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Control Panel\International\User Profile") as k:
        tags = [t.split("-")[0].lower() for t in winreg.QueryValueEx(k, "Languages")[0]]
    return next((t for t in tags if t in ("ko", "en")), "en")


def tab_to(r, name):
    for _ in range(80):
        if r.key("Tab", wait=0.03)["focus"].startswith(name):
            return
    raise RuntimeError(f"포커스를 옮기지 못함: {name}")


def main():
    exe, dest, out = sys.argv[1:4]
    Path(out).mkdir(parents=True, exist_ok=True)
    results = []

    def check(name, ok, detail=""):
        results.append({"name": name, "ok": bool(ok), "detail": str(detail)})
        print("통과" if ok else "실패", name, detail)

    sys_lang = expected()
    word = {"ko": ("집중", "언어: 다음 언어"), "en": ("Focus", "Language: next language")}
    r = App(exe, extra=["--demo", "--theme", "light"])
    r2 = None
    try:
        s = r.state()
        check("시스템 언어로 시작", word[sys_lang][0] in s["tray_tip"], f'{sys_lang}: {s["tray_tip"]}')
        r.key("Space")
        r.key(":")
        r.text("timer 5")
        r.key("Enter")                      # 안내 줄이 떠 있는 동안 언어를 바꾼다
        r.key(",", wait=0.6)
        tab_to(r, word[sys_lang][1])       # 시스템 → 한국어
        s = r.key("Enter", wait=0.5)
        check("한국어로: 트레이·안내·제목", all("집중" in s[k] for k in ("tray_tip", "notice", "title")), s["notice"])
        r.key("Esc", ",", wait=0.4)
        tab_to(r, word["ko"][1])            # 한국어 → English
        s = r.key("Enter", wait=0.5)
        check("영어로: 트레이·안내·제목", all("ocus" in s[k] for k in ("tray_tip", "notice", "title")), s["notice"])
        grab(r.hwnd).save(Path(out) / "switched-settings.png")
        s = r.key("Esc", wait=0.6)
        check("할 일 제목은 그대로", all(t["title"] in Path(__file__).with_name("..").joinpath("crates/app/src/main.rs").read_text(encoding="utf-8") for t in s["tasks"]))
        grab(r.hwnd).save(Path(out) / "switched-main.png")
        r.key("?", wait=0.6)
        grab(r.hwnd).save(Path(out) / "switched-help.png")
        r.key("Esc")
        data = r.data
        r.quit()
        r2 = App(exe, data)
        s = r2.state()
        check("다시 켜도 영어", "Focus" in s["tray_tip"], s["tray_tip"])
        r2.key("Enter")
        kt_close(r2)
        s = r2.until(lambda s: "tray" in s["notice"])
        check("영어 첫 닫기 안내", s["notice"].startswith("Closing the window"), s["notice"])
        time.sleep(0.5)
        grab(r2.hwnd).save(Path(out) / "close-hint.png")
    finally:
        for a in (r, r2):
            if a and a.p.poll() is None:
                a.close()
        Path(dest).write_text(json.dumps(results, ensure_ascii=False, indent=1), encoding="utf-8")
        print(f"{sum(x['ok'] for x in results)}/{len(results)} 통과")


def kt_close(a):
    import winproc as sl
    sl.close_window(a.hwnd)


if __name__ == "__main__":
    main()
