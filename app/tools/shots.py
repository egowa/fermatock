"""4단계 화면 그림: fermatock.exe를 임시 데이터 폴더로 띄워 자기 창만 찍는다(PrintWindow).

다른 프로그램 창은 건드리지 않는다. 띄운 창은 화면 오른쪽 아래로 옮기고(포커스·순서 그대로),
찍은 뒤 자기 프로세스만 끝낸다.

    py -3 tools/shots.py <exe> <출력 폴더> [이름=인자,...]
"""
import json, os, subprocess, sys, tempfile, time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import winproc as sl  # noqa: E402

DEFAULT = {
    "A-light": ["--demo"],
    "A-dark": ["--demo", "--dark"],
    "B-light": ["--demo", "--wide"],
    "B-dark": ["--demo", "--wide", "--dark"],
}


def crop_frame(hwnd, path):
    """보이지 않는 크기 조절 테두리(검게 찍힌다)를 잘라 낸다."""
    import ctypes
    from ctypes import wintypes as wt
    from PIL import Image
    r, f = wt.RECT(), wt.RECT()
    ctypes.windll.user32.GetWindowRect(hwnd, ctypes.byref(r))
    if ctypes.windll.dwmapi.DwmGetWindowAttribute(hwnd, 9, ctypes.byref(f), ctypes.sizeof(f)) != 0:
        return
    img = Image.open(path)
    img.crop((f.left - r.left, f.top - r.top, f.right - r.left, f.bottom - r.top)).save(path)


def shoot(exe, out_dir, name, args, wait=2.5):
    data = Path(tempfile.mkdtemp(prefix="takt-shot-"))
    probe = data / "probe.json"
    env = dict(os.environ, TAKT_PROBE=str(probe))
    p = subprocess.Popen([exe, "--data", str(data), *args], env=env)
    try:
        t0 = time.time()
        hwnd = None
        while time.time() - t0 < 10:
            ws = [w for w in sl.windows([p.pid]) if w["title"]]
            if ws and probe.exists():
                hwnd = ws[0]["hwnd"]
                break
            time.sleep(0.1)
        if not hwnd:
            print(name, "창을 찾지 못함")
            return None
        sl.park(hwnd)
        time.sleep(wait)
        path = Path(out_dir) / f"{name}.png"
        ok = sl.capture(hwnd, path)
        crop_frame(hwnd, path)
        print(name, path, ok)
        return path
    finally:
        p.kill()
        p.wait()


if __name__ == "__main__":
    exe, out = sys.argv[1], sys.argv[2]
    Path(out).mkdir(parents=True, exist_ok=True)
    items = DEFAULT
    if len(sys.argv) > 3:
        items = {}
        for spec in sys.argv[3:]:
            n, a = spec.split("=", 1)
            items[n] = [x for x in a.split(",") if x]
    for n, a in items.items():
        shoot(exe, out, n, a)
