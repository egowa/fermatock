"""Screenshots: the mode-colored window in light and dark × the three modes, History, Settings, key help, the keyboard cursor,
a running session.
Captures only its own window (PrintWindow, grab in test_motion.py). Uses a temporary data folder and ends only the app it started.

    py -3 tools/shots_modes.py <fermatock.exe> <output folder>
"""
import sys, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import test_keyboard as kt  # noqa: E402
from test_motion import grab  # noqa: E402


def shot(exe, out, name, args, keys=(), wait=1.0):
    r = kt.Run(exe, args, vim=bool(keys))
    try:
        time.sleep(0.8)
        for k in keys:
            kt.post_key(r.hwnd, k)
            time.sleep(0.5)
        time.sleep(wait)
        grab(r.hwnd).save(Path(out) / f"{name}.png")
        print(name)
    finally:
        r.close()


def main():
    exe, out = sys.argv[1], sys.argv[2]
    Path(out).mkdir(parents=True, exist_ok=True)
    for th in ("light", "dark"):
        shot(exe, out, f"{th}-focus", ["--demo", "--theme", th])
        shot(exe, out, f"{th}-short", ["--demo", "--theme", th], keys=("2",))
        shot(exe, out, f"{th}-long", ["--demo", "--theme", th], keys=("3",))
        shot(exe, out, f"{th}-records", ["--demo", "--theme", th, "--page", "1"])
        shot(exe, out, f"{th}-settings", ["--demo", "--theme", th, "--page", "2"])
        shot(exe, out, f"{th}-help", ["--demo", "--theme", th, "--help-screen"])
    shot(exe, out, "light-running", ["--demo", "--theme", "light"], keys=("Space",), wait=1.5)
    shot(exe, out, "light-cursor", ["--demo", "--theme", "light"], keys=("j", "j"))
    shot(exe, out, "light-confirm", ["--demo", "--theme", "light"], keys=("Space", "r"))


if __name__ == "__main__":
    main()
