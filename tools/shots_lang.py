"""언어별 화면 그림: 같은 화면을 언어마다 찍어, 글자가 잘리거나 겹치지 않는지 견준다.
자기 창만 찍는다(PrintWindow). 임시 데이터 폴더의 지어낸 할 일만 나오고, 띄운 창만 끝낸다.

    py -3 tools/shots_lang.py <fermatock.exe> <출력 폴더> [언어 ...=모든 언어] [--only 그림 이름,...] [--scale 1.5] [--width 600] [--at 15:20]

--scale은 화면 배율을 Windows 설정과 상관없이 정한다(100%는 1). mixed는 여러 언어의 할 일 이름을 섞은 것(글꼴 확인).
--width는 그 너비로 줄이고 256색으로 저장한다(소개 글 그림. docs/11-languages.md).
--at은 예시 기록의 가장 최근 시각을 오늘 그 시각으로 옮긴다(언제 찍어도 같은 시각. 기록 화면에만).
그림 이름은 <언어>-<화면>.png(배율을 주면 끝에 @배율). narrow-는 창을 가장 좁게 줄인 것, tall-은 스크롤하는 화면을 다 보이게 늘린 것.
"""
import ctypes, os, sqlite3, sys, time
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import test_keyboard as kt  # noqa: E402
import winproc as sl  # noqa: E402
from test_floating import App  # noqa: E402
from test_motion import grab  # noqa: E402

DEMO = ["--demo", "--theme", "light"]
# 이름: (인자, 키, 크기 배율(가로, 세로) 또는 None)
SHOTS = {
    "tasks": (DEMO, (), None),
    "running": (DEMO, ("j", "Enter", "Space"), None),
    "confirm": (DEMO, ("Space", "r"), None),
    "short": (DEMO, ("2",), None),
    "discard-dark": (["--demo", "--theme", "dark"], ("Space", "r"), None),
    "undo": (DEMO, ("j", "d", "d"), None),
    "edit": (DEMO, ("j", "i"), None),
    "close-hint": (DEMO, ("창 닫기",), None),
    "narrow-close-hint": (DEMO, ("창 닫기",), (0, 1)),
    "empty": (["--theme", "light"], (), None),
    "dark-settings": (["--demo", "--theme", "dark", "--page", "2"], (), None),
    "dark-help": (["--demo", "--theme", "dark", "--help-screen"], (), None),
    "mixed": (["--theme", "light"], (), None),
    "narrow-mixed": (["--theme", "light"], (), (0, 1)),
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


# 같은 한자라도 나라마다 모양이 다른 글자(直 骨 角 誤 海)와 한 줄에 섞인 글자
MIXED = ["直角の海図を誤りなく描く", "直角 海图 骨头 误差：对比", "直角 海圖 骨頭 誤差：對比", "한글 直角 かな 简体 繁體 ABC 123", "보고서 レポート 报告 報告", "🍅 とても長いタスク名は最後まで見えずに途中で省略されます很长的任务名称긴 할 일 이름"]


def mixed_data(exe):
    """여러 언어의 할 일을 넣은 데이터 폴더(앱이 만든 빈 저장 파일에 줄만 더한다)."""
    r = kt.Run(exe)
    subprocess_quit(exe, r)
    with sqlite3.connect(r.data / "takt.db") as db:
        for i, t in enumerate(MIXED):
            db.execute("INSERT INTO tasks(title, done, position, estimate, created_at_utc) VALUES(?, 0, ?, 4, 0)", (t, i + 1))
    db.close()
    return r.data


def records_data(exe, args, at):
    """예시 기록을 통째로 옮겨 가장 최근 것이 오늘 at(시:분)에 끝난 데이터 폴더."""
    r = kt.Run(exe, args, vim=False)
    subprocess_quit(exe, r)
    hour, minute = map(int, at.split(":"))
    newest = int(datetime.now().replace(hour=hour, minute=minute, second=0, microsecond=0).timestamp() * 1000)
    with sqlite3.connect(r.data / "takt.db") as db:
        db.execute("UPDATE focus_records SET completed_at_utc = completed_at_utc + ? - (SELECT MAX(completed_at_utc) FROM focus_records)", (newest,))
    db.close()
    return r.data


def subprocess_quit(exe, r):
    import subprocess
    subprocess.run([exe, "--data", str(r.data), "--cmd", "quit"], check=True)
    r.p.wait(10)


def save(img, path, width=None):
    if width:
        from PIL import Image
        # 기본 방식(MEDIANCUT)은 넓은 색부터 챙겨, 지우기 ×의 빨강과 아이콘의 주황처럼 작은 색이 회색이 된다.
        img = img.resize((width, round(img.height * width / img.width)), Image.Resampling.LANCZOS).quantize(256, Image.Quantize.MAXCOVERAGE)
    img.save(path, optimize=True)


def shot(exe, out, lang, name, tag="", width=None, at=None):
    args, keys, size = SHOTS[name]
    extra = [*args, "--lang", lang]
    if "mixed" in name or (at and "records" in name):
        r = App(exe, mixed_data(exe) if "mixed" in name else records_data(exe, extra, at), extra)
    else:
        r = kt.Run(exe, extra, vim=bool(keys))
    try:
        if size:
            rc = kt.sl.wt.RECT()
            ctypes.windll.user32.GetWindowRect(r.hwnd, ctypes.byref(rc))
            w, h = rc.right - rc.left, rc.bottom - rc.top
            scale = float(os.environ.get("SLINT_SCALE_FACTOR") or ctypes.windll.user32.GetDpiForWindow(r.hwnd) / 96)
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
            elif k == "창 닫기":   # 처음 닫으면 안내만 나온다
                sl.close_window(r.hwnd)
                time.sleep(0.6)
            else:
                r.key(k, wait=0.4)
        time.sleep(1.2)
        save(grab(r.hwnd), Path(out) / f"{lang}-{name}{tag}.png", width)
        return f"{lang}-{name}{tag}"
    finally:
        r.close()


def main():
    args = sys.argv[1:]
    opt = lambda name: args.pop(args.index(name) + 1) if name in args else None
    only, scale, width, at = (opt(o) for o in ("--only", "--scale", "--width", "--at"))
    exe, out, *langs = [a for a in args if not a.startswith("--")]
    if scale:
        os.environ["SLINT_SCALE_FACTOR"] = scale
    tag = f"@{scale}" if scale else ""
    Path(out).mkdir(parents=True, exist_ok=True)
    with ThreadPoolExecutor(4) as pool:
        for done in pool.map(lambda a: shot(exe, out, *a, tag, int(width) if width else None, at), [(l, n) for l in langs or sl.LANGS for n in (only.split(",") if only else SHOTS)]):
            print(done)


if __name__ == "__main__":
    main()
