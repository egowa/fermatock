"""Screenshots per language: captures the same screens in each language to compare whether any text is clipped or overlaps.
Captures only its own window (PrintWindow). Only made-up tasks from a temporary data folder appear, and only the windows it
opened are closed.

    py -3 tools/shots_lang.py <fermatock.exe> <output folder> [language ...=all languages]
                              [--only shot name,...] [--scale 1.5] [--width 600] [--at 15:20]

--scale sets the display scaling regardless of the Windows setting (100% is 1). mixed has task titles in several languages (a font check).
--width shrinks the image to that width and saves it in 256 colors (the README images; see docs/translating.md).
--at moves the newest sample record to that time today (the same time whenever the shot is taken; History screen only).
Files are named <language>-<screen>.png (with @scale at the end when a scale is given). narrow- is the window at its narrowest,
tall- is a scrolling screen stretched until all of it shows.
"""
import ctypes, os, sqlite3, sys, tempfile, time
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
# name: (arguments, keys, size factors (width, height) or None)
SHOTS = {
    "tasks": (DEMO, (), None),
    "running": (DEMO, ("j", "Enter", "Space"), None),
    "confirm": (DEMO, ("Space", "r"), None),
    "short": (DEMO, ("2",), None),
    "discard-dark": (["--demo", "--theme", "dark"], ("Space", "r"), None),
    "undo": (DEMO, ("j", "d", "d"), None),
    "edit": (DEMO, ("j", "i"), None),
    "close-hint": (DEMO, ("close window",), None),
    "narrow-close-hint": (DEMO, ("close window",), (0, 1)),
    "empty": (["--theme", "light"], (), None),
    "dark-settings": (["--demo", "--theme", "dark", "--page", "2"], (), None),
    "dark-help": (["--demo", "--theme", "dark", "--help-screen"], (), None),
    "mixed": (["--theme", "light"], (), None),
    "narrow-mixed": (["--theme", "light"], (), (0, 1)),
    "dark": (["--demo", "--theme", "dark"], (), None),
    "records": (DEMO + ["--page", "1"], (), None),
    "settings": (DEMO + ["--page", "2"], (), None),
    "settings-end": (DEMO + ["--page", "2"], ("to the end",), None),
    "help": (DEMO + ["--help-screen"], (), None),
    "tall-about": (DEMO + ["--page", "3"], (), (1, 1.4)),
    "palette": (DEMO + ["--palette", ":"], (), None),
    "narrow-tasks": (DEMO, (), (0, 1)),
    "narrow-records": (DEMO + ["--page", "1"], (), (0, 1)),
    "narrow-settings": (DEMO + ["--page", "2"], (), (0, 2.0)),
    "narrow-settings-end": (DEMO + ["--page", "2"], ("to the end",), (0, 1)),
    "narrow-help": (DEMO + ["--help-screen"], (), (0, 2.0)),
    "narrow-about": (DEMO + ["--page", "3"], (), (0, 1.3)),
    "narrow-palette": (DEMO + ["--palette", ":"], (), (0, 1)),
}


# Characters whose shape differs by region although the Han character is the same (直 骨 角 誤 海), and scripts mixed in one line
MIXED = ["直角の海図を誤りなく描く", "直角 海图 骨头 误差：对比", "直角 海圖 骨頭 誤差：對比", "한글 直角 かな 简体 繁體 ABC 123", "보고서 レポート 报告 報告", "🍅 とても長いタスク名は最後まで見えずに途中で省略されます很长的任务名称긴 할 일 이름"]


def mixed_data(exe):
    """A data folder with tasks in several languages (only rows are added to the empty database file the app created)."""
    r = kt.Run(exe)
    subprocess_quit(exe, r)
    with sqlite3.connect(r.data / "takt.db") as db:
        for i, t in enumerate(MIXED):
            db.execute("INSERT INTO tasks(title, done, position, estimate, created_at_utc) VALUES(?, 0, ?, 4, 0)", (t, i + 1))
    db.close()
    return r.data


def records_data(exe, args, at):
    """A data folder whose sample records are all shifted so that the newest one ended today at `at` (hour:minute)."""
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
        # The default method (MEDIANCUT) serves large color areas first, so small ones such as the red of the delete ×
        # and the orange of the icon turn gray.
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
            # Parts outside the screen are not drawn, so move the window to the top and stretch it only up to the work area height.
            # NOZORDER|NOACTIVATE
            area = kt.sl.wt.RECT()
            ctypes.windll.user32.SystemParametersInfoW(0x0030, 0, ctypes.byref(area), 0)
            wide = w if size[0] else int(340 * scale + w - 400 * scale)
            ctypes.windll.user32.SetWindowPos(r.hwnd, None, area.right - wide, area.top, wide, min(int(h * size[1]), area.bottom - area.top), 0x4 | 0x10)
            time.sleep(0.6)
        for k in keys:
            if k == "to the end":   # the view scrolls to the end following the Tab focus
                while sl.APP_NAME not in r.key("Tab", wait=0.03)["focus"]:   # the last button, "About <app name>"
                    pass
            elif k == "close window":   # the first close only shows a notice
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
    # So that Settings has every row a user sees. A file stands in for the real Do not disturb.
    quiet = Path(tempfile.mkdtemp(prefix="takt-shots-")) / "dnd.txt"
    quiet.write_text("Microsoft.QuietHoursProfile.Unrestricted")
    os.environ["TAKT_DND"] = str(quiet)
    with ThreadPoolExecutor(4) as pool:
        for done in pool.map(lambda a: shot(exe, out, *a, tag, int(width) if width else None, at), [(l, n) for l in langs or sl.LANGS for n in (only.split(",") if only else SHOTS)]):
            print(done)


if __name__ == "__main__":
    main()
