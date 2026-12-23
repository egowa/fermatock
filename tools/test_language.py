"""언어 바꾸기 시험: 시스템 언어로 시작하고, 설정에서 바꾸면 열린 창·안내·트레이 문구가 바로 바뀌고, 다시 켜도 남는지.
키 메시지만 보내고(입력 장치 안 씀) 임시 데이터 폴더를 쓴다. 띄운 창만 끝낸다.

    py -3 tools/test_language.py <fermatock.exe> <결과.json> <그림 폴더>
"""
import json, os, sys, time, winreg
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from test_floating import App  # noqa: E402
from test_motion import grab  # noqa: E402
import winproc as sl  # noqa: E402

os.environ.pop("TAKT_LANG", None)  # 실제처럼 시스템 언어로 시작한다


# 집중, 다음 언어 단추
# 언어마다: 화면에 나오는 말, 설정의 언어 줄 이름(키보드 포커스가 서는 자리)
WORDS = {
    "ko": ("집중", "언어, "),
    "en": ("ocus", "Language, "),
    "ja": ("集中", "言語, "),
    "zh-CN": ("专注", "语言, "),
    "zh-TW": ("專注", "語言, "),
}


def known(tag):
    """Windows의 언어 이름 → 앱의 언어. 앱(takt_core::lang)과 따로 적어 견준다."""
    p = tag.lower().split("-")
    if p[0] == "zh":
        return "zh-TW" if "hant" in p or ("hans" not in p and {"tw", "hk", "mo"} & set(p)) else "zh-CN"
    return p[0] if p[0] in ("ko", "en", "ja") else None


def expected():
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Control Panel\International\User Profile") as k:
        return next(filter(None, map(known, winreg.QueryValueEx(k, "Languages")[0])), "en")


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
    r = App(exe, extra=["--demo", "--theme", "light"])
    r2 = None
    try:
        s = r.state()
        check("시스템 언어로 시작", WORDS[sys_lang][0] in s["tray_tip"], f'{sys_lang}: {s["tray_tip"]}')
        r.key("Space")
        r.key(":")
        r.text("timer 5")
        r.key("Enter")                      # 안내 줄이 떠 있는 동안 언어를 바꾼다
        now, titles = sys_lang, [t["title"] for t in s["tasks"]]
        for to in (*sl.LANGS, "system", "ko", "en"):  # 시스템에서 시작해 한 바퀴 돌고 영어에서 멈춘다
            r.key(",", wait=0.6)
            tab_to(r, WORDS[now][1])
            now = sys_lang if to == "system" else to
            s = r.key("→", wait=0.5)   # 언어 줄에서 → : 다음 언어
            check(f"{to}: 트레이·안내·제목", all(WORDS[now][0] in s[k] for k in ("tray_tip", "notice", "title")), s["notice"])
            grab(r.hwnd).save(Path(out) / f"switched-{to}.png")
            s = r.key("Esc", wait=0.6)
        check("할 일 제목은 그대로", [t["title"] for t in s["tasks"]] == titles, titles)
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
        sl.close_window(r2.hwnd)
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


if __name__ == "__main__":
    main()
