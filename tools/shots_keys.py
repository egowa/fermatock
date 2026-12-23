"""Screenshots for keyboard-only use (docs/keyboard.md): captures, in light and dark and in the three mode colors,
whether it is visible where the cursor and the keyboard focus are.

The cursor on a record row, choosing a task to assign, the two buttons of a confirmation prompt, the cursor on Settings rows
(number, on/off, color swatch, color code), key help.
Starts the app with a temporary data folder and posts key messages only to the app window (the same method as test_keyboard.py).
Captures only its own window.

    py -3 tools/shots_keys.py <fermatock.exe> <output folder>
    py -3 tools/hidden.py tools/shots_keys.py <fermatock.exe> <output folder>    # without showing the window on screen
"""
import sys, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import test_keyboard as kt  # noqa: E402
from shots_themes import crop_frame  # noqa: E402

sl = kt.sl

# name: (keys that choose the mode, keys to press after that)
SCENES = {
    "tasks-cursor": ((), ("j", "j")),
    "tasks-done-button": ((), ("j", "x", "End", "j")),
    "records-cursor": ((), ("l", "j")),
    "records-assign": ((), ("l", "j", "Enter", "j")),
    "records-all": ((), ("l", "l", "j", "j")),
    "confirm-keep": ((), ("Space", "r")),
    "confirm-discard": ((), ("Space", "r", "→")),
    "settings-number": ((), (",", "j")),
    "settings-check": ((), (",", "j", "j", "j", "j")),
    "settings-theme": ((), (",", "j", "j", "j", "j", "j", "j")),
    "settings-color-swatch": ((), (",", "End", "k", "k", "k", "l", "l")),
    "settings-color-value": ((), (",", "End", "k", "k", "l")),
    "settings-about": ((), (",", "End")),
    "help-top": ((), ("?",)),
    "help-bottom": ((), ("?", "End")),
}


def shot(exe, out, name, theme, mode, keys):
    r = kt.Run(exe, ["--demo", "--theme", theme])
    try:
        r.key(*mode, *keys, wait=0.5)
        time.sleep(0.6)
        path = Path(out) / f"{name}.png"
        sl.capture(r.hwnd, path)
        crop_frame(r.hwnd, path)
        print(name)
    finally:
        r.close()


def main():
    exe, out = sys.argv[1], sys.argv[2]
    only = sys.argv[3:]
    Path(out).mkdir(parents=True, exist_ok=True)
    for scene, (mode, keys) in SCENES.items():
        if only and scene not in only:
            continue
        for theme in ("light", "dark"):
            shot(exe, out, f"{theme}-{scene}", theme, mode, keys)
    # Whether they are visible on the mode colors too: short break (2), long break (3)
    for mode, key in (("short", "2"), ("long", "3")):
        for scene in ("records-cursor", "confirm-discard", "tasks-done-button"):
            if only and scene not in only:
                continue
            keys = SCENES[scene][1]
            if scene == "confirm-discard":
                # Discarding a break asks nothing: capture the prompt shown on switching to that mode after starting a focus session
                keys = ("Space", key, "→")
                shot(exe, out, f"light-{scene}-to-{mode}", "light", (), keys)
                continue
            for theme in ("light", "dark"):
                shot(exe, out, f"{theme}-{scene}-{mode}", theme, (key,), keys)


if __name__ == "__main__":
    main()
