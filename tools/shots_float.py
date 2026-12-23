"""Screenshots of the floating timer, the command palette and the color settings, in light and dark.
Captures only its own windows (PrintWindow, grab in test_motion.py). Uses a temporary data folder and ends only the app it started.

    py -3 tools/shots_float.py <fermatock.exe> <output folder>
"""
import sys, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import test_keyboard as kt  # noqa: E402
from test_floating import App  # noqa: E402
from test_motion import grab  # noqa: E402

KEY = r"Software\TaktTest-shots"  # read only (so that the Start with Windows row shows). Never turned on, so the key is not created.


def tab_to(r, prefix):
    for _ in range(70):
        s = r.key("Tab", wait=0.03)
        if s["focus"].startswith(prefix):
            return s
    raise RuntimeError(prefix)


def main():
    exe, out = sys.argv[1], Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)

    def save(h, name):
        img = grab(h)
        img.save(out / f"{name}.png")
        print(name, img.size)

    for th in ("light", "dark"):
        r = App(exe, extra=["--demo", "--theme", th], key=KEY)
        try:
            # Floating timer: the three modes
            r.key("f")
            s = r.until(lambda s: s["float"]["on"] and s["float"]["hwnd"])
            time.sleep(0.5)
            h = s["float"]["hwnd"]
            for i, m in enumerate(("focus", "short", "long")):
                if i:
                    r.key(str(i + 1), wait=0.6)   # 2 short break, 3 long break
                save(h, f"{th}-float-{m}")
            r.key("1", wait=0.6)
            save(r.hwnd, f"{th}-main-float-on")
            # Command palette
            r.key(":", wait=0.4)
            save(r.hwnd, f"{th}-palette")
            r.text("s")
            r.key("↓", wait=0.3)
            save(r.hwnd, f"{th}-palette-pick")
            r.key("Enter")
            r.key("Space")
            r.key(":")
            r.text("timer 300")
            r.key("Enter", wait=0.4)
            save(r.hwnd, f"{th}-palette-error")
            r.key("Esc")
            # Color settings
            r.key(",", wait=0.6)
            save(r.hwnd, f"{th}-settings-top")
            tab_to(r, "모든 색을")   # the view scrolls down following the keyboard focus
            time.sleep(0.5)
            save(r.hwnd, f"{th}-settings-color")
            tab_to(r, "색 견본")          # swatch row: choose with left/right, then Enter (blue is the third)
            r.key("→", "→", "Enter", wait=0.3)
            r.key("↓", wait=0.4)
            save(r.hwnd, f"{th}-settings-blue")
            r.key("Esc", wait=0.6)
            save(r.hwnd, f"{th}-main-blue")
            save(h, f"{th}-float-blue")
        finally:
            r.close()
        r = App(exe, extra=["--demo", "--theme", th], key=KEY)
        try:
            r.key("f")
            s = r.until(lambda s: s["float"]["on"] and s["float"]["hwnd"])
            r.key(":")
            r.text("timer 180")
            r.key("Enter", wait=0.6)
            save(s["float"]["hwnd"], f"{th}-float-3h")
        finally:
            r.close()
    r = App(exe, extra=["--demo", "--theme", "light", "--help-screen"])
    try:
        save(r.hwnd, "light-help")
    finally:
        r.close()


if __name__ == "__main__":
    main()
