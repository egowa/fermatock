"""언어별 화면 그림: 같은 화면을 언어마다 찍어, 글자가 잘리거나 겹치지 않는지 견준다.
자기 창만 찍는다(PrintWindow). 임시 데이터 폴더의 지어낸 할 일만 나오고, 띄운 창만 끝낸다.

    py -3 tools/shots_lang.py <fermatock.exe> <출력 폴더> [언어 ...=ko en]

그림 이름은 <언어>-<화면>.png. narrow-는 창을 가장 좁게 줄인 것, tall-은 스크롤하는 화면을 다 보이게 늘린 것.
"""
import ctypes, sys, time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import keytest as kt  # noqa: E402
import winproc as sl  # noqa: E402
from motion import grab  # noqa: E402

DEMO = ["--demo", "--theme", "light"]
# 이름: (인자, 키, 크기 배율(가로, 세로) 또는 None)
SHOTS = {
    "tasks": (DEMO, (), None),
    "running": (DEMO, ("j", "Enter", "Space"), None),
    "confirm": (DEMO, ("Space", "r"), None),
    "short": (DEMO, ("l",), None),
    "dark": (["--demo", "--theme", "dark"], (), None),
    "records": (DEMO + ["--page", "1"], (), None),
    "settings": (DEMO + ["--page", "2"], (), None),
    "settings-end": (DEMO + ["--page", "2"], ("맨 아래",), None),
    "help": (DEMO + ["--help-screen"], (), None),
    "tall-about": (DEMO + ["--page", "3"], (), (1, 1.4)),
    "palette": (DEMO + ["--palette", ":"], (), None),
    "narrow-tasks": (DEMO, (), (0, 1)),
    "narrow-records": (DEMO + ["--page", "1"], (), (0, 1)),
    "narrow-settings": (DEMO + ["--page", "2"], (), (0, 2.0)),
    "narrow-settings-end": (DEMO + ["--page", "2"], ("맨 아래",), (0, 1)),
    "narrow-help": (DEMO + ["--help-screen"], (), (0, 2.0)),
    "narrow-about": (DEMO + ["--page", "3"], (), (0, 1.3)),
    "narrow-palette": (DEMO + ["--palette", ":"], (), (0, 1)),
}


def shot(exe, out, lang, name):
    args, keys, size = SHOTS[name]
    r = kt.Run(exe, [*args, "--lang", lang])
    try:
        if size:
            rc = kt.sl.wt.RECT()
            ctypes.windll.user32.GetWindowRect(r.hwnd, ctypes.byref(rc))
            w, h = rc.right - rc.left, rc.bottom - rc.top
            scale = ctypes.windll.user32.GetDpiForWindow(r.hwnd) / 96
            # 화면 밖으로 나간 자리는 그려지지 않으므로 위로 붙이고 작업 영역 높이까지만 늘린다. NOZORDER|NOACTIVATE
            area = kt.sl.wt.RECT()
            ctypes.windll.user32.SystemParametersInfoW(0x0030, 0, ctypes.byref(area), 0)
            wide = w if size[0] else int(340 * scale + w - 400 * scale)
            ctypes.windll.user32.SetWindowPos(r.hwnd, None, area.right - wide, area.top, wide, min(int(h * size[1]), area.bottom - area.top), 0x4 | 0x10)
            time.sleep(0.6)
        for k in keys:
            if k == "맨 아래":   # Tab 포커스를 따라 끝까지 스크롤된다
                while sl.APP_NAME not in r.key("Tab", wait=0.03)["focus"]:   # 마지막 단추 "<앱 이름> 정보"
                    pass
            else:
                r.key(k, wait=0.4)
        time.sleep(1.2)
        grab(r.hwnd).save(Path(out) / f"{lang}-{name}.png")
        return f"{lang}-{name}"
    finally:
        r.close()


def main():
    exe, out = sys.argv[1], sys.argv[2]
    Path(out).mkdir(parents=True, exist_ok=True)
    with ThreadPoolExecutor(4) as pool:
        for done in pool.map(lambda a: shot(exe, out, *a), [(l, n) for l in sys.argv[3:] or ("ko", "en") for n in SHOTS]):
            print(done)


if __name__ == "__main__":
    main()
