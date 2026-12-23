"""Language switching test: the app starts in the system language, changing the language in Settings updates the text of
the open window, the notice and the tray at once, and the choice is still there after a restart.
Sends key messages only (no input devices) and uses a temporary data folder. Ends only the window it opened.

    py -3 tools/test_language.py <fermatock.exe> <results.json> <screenshot folder>
"""
import json, os, sys, time, winreg
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from test_floating import App  # noqa: E402
from test_motion import grab  # noqa: E402
import winproc as sl  # noqa: E402

os.environ.pop("TAKT_LANG", None)  # start in the system language, as in real use


# Focus, the next-language button
# Per language: a word that appears in the interface, and the name of the language row in Settings (where keyboard focus lands)
WORDS = {
    "ko": ("집중", "언어, "),
    "en": ("ocus", "Language, "),
    "ja": ("集中", "言語, "),
    "zh-CN": ("专注", "语言, "),
    "zh-TW": ("專注", "語言, "),
}


def known(tag):
    """Windows language tag → the app's language. Written separately from the app (takt_core::lang) to compare the two."""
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
    raise RuntimeError(f"could not move keyboard focus to: {name}")


def main():
    exe, dest, out = sys.argv[1:4]
    Path(out).mkdir(parents=True, exist_ok=True)
    results = []

    def check(name, ok, detail=""):
        results.append({"name": name, "ok": bool(ok), "detail": str(detail)})
        print("PASS" if ok else "FAIL", name, detail)

    sys_lang = expected()
    r = App(exe, extra=["--demo", "--theme", "light"])
    r2 = None
    try:
        s = r.state()
        check("starts in the system language", WORDS[sys_lang][0] in s["tray_tip"], f'{sys_lang}: {s["tray_tip"]}')
        r.key("Space")
        r.key(":")
        r.text("timer 5")
        r.key("Enter")                      # change the language while the notice is showing
        now, titles = sys_lang, [t["title"] for t in s["tasks"]]
        for to in (*sl.LANGS, "system", "ko", "en"):  # start from the system language, go round once, and stop at English
            r.key(",", wait=0.6)
            tab_to(r, WORDS[now][1])
            now = sys_lang if to == "system" else to
            s = r.key("→", wait=0.5)   # → on the language row: next language
            check(f"{to}: tray, notice, title", all(WORDS[now][0] in s[k] for k in ("tray_tip", "notice", "title")), s["notice"])
            grab(r.hwnd).save(Path(out) / f"switched-{to}.png")
            s = r.key("Esc", wait=0.6)
        check("task titles are unchanged", [t["title"] for t in s["tasks"]] == titles, titles)
        grab(r.hwnd).save(Path(out) / "switched-main.png")
        r.key("?", wait=0.6)
        grab(r.hwnd).save(Path(out) / "switched-help.png")
        r.key("Esc")
        data = r.data
        r.quit()
        r2 = App(exe, data)
        s = r2.state()
        check("still English after a restart", "Focus" in s["tray_tip"], s["tray_tip"])
        r2.key("Enter")
        sl.close_window(r2.hwnd)
        s = r2.until(lambda s: "tray" in s["notice"])
        check("first-close notice in English", s["notice"].startswith("Closing the window"), s["notice"])
        time.sleep(0.5)
        grab(r2.hwnd).save(Path(out) / "close-hint.png")
    finally:
        for a in (r, r2):
            if a and a.p.poll() is None:
                a.close()
        Path(dest).write_text(json.dumps(results, ensure_ascii=False, indent=1), encoding="utf-8")
        print(f"{sum(x['ok'] for x in results)}/{len(results)} passed")


if __name__ == "__main__":
    main()
