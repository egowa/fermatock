"""Screenshots: themes, key help, Settings, the keyboard cursor, a confirmation prompt. Captures only its own window (PrintWindow).

Starts the app with a temporary data folder; for shots that need keys, key messages are posted only to the app window
(the same method as test_keyboard.py). After capturing, it ends only the app it started.

    py -3 tools/shots_themes.py <fermatock.exe> <output folder>
"""
import sys, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import test_keyboard as kt  # noqa: E402

sl = kt.sl


def crop_frame(hwnd, path):
    """Crops off the invisible resize border (it is captured as black)."""
    import ctypes
    from ctypes import wintypes as wt
    from PIL import Image
    r, f = wt.RECT(), wt.RECT()
    ctypes.windll.user32.GetWindowRect(hwnd, ctypes.byref(r))
    if ctypes.windll.dwmapi.DwmGetWindowAttribute(hwnd, 9, ctypes.byref(f), ctypes.sizeof(f)) != 0:
        return
    img = Image.open(path)
    img.crop((f.left - r.left, f.top - r.top, f.right - r.left, f.bottom - r.top)).save(path)


def shot(exe, out, name, args, keys=(), wait=1.0):
    r = kt.Run(exe, args, vim=bool(keys))
    try:
        if keys:
            r.key(*keys, wait=0.4)
        time.sleep(wait)
        path = Path(out) / f"{name}.png"
        sl.capture(r.hwnd, path)
        crop_frame(r.hwnd, path)
        print(name, path)
        return r.state()
    finally:
        r.close()


def main():
    exe, out = sys.argv[1], sys.argv[2]
    Path(out).mkdir(parents=True, exist_ok=True)
    shot(exe, out, "main-light", ["--demo", "--theme", "light"])
    shot(exe, out, "main-dark", ["--demo", "--theme", "dark"])
    # Keyboard in use: j twice (outline on the cursor row), which looks different from the selected row (bar on the left)
    shot(exe, out, "keyboard-cursor", ["--demo", "--theme", "light"], keys=("j", "j"))
    shot(exe, out, "help", ["--demo", "--theme", "light", "--help-screen"])
    shot(exe, out, "help-dark", ["--demo", "--theme", "dark", "--help-screen"])
    shot(exe, out, "settings-light", ["--demo", "--theme", "light", "--page", "2"])
    shot(exe, out, "settings-dark", ["--demo", "--theme", "dark", "--page", "2"])
    # r → confirmation prompt with the keyboard focus on "Keep going" (the outline shows because a key was used)
    shot(exe, out, "confirm-keyboard", ["--demo", "--theme", "light"], keys=("Space", "r"))


if __name__ == "__main__":
    main()
