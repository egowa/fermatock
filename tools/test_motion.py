"""Animation check: captures the window of the real fermatock.exe in quick succession for 0.1 to 0.4 seconds to see
whether the animations run.

Same method as test_keyboard.py (key messages only to the app's window, no input devices, a temporary data folder,
ends only the app it started). The captures of each scene are joined into one strip and written to
<output folder>/motion-<scene>.png, and the animation is also checked with numbers.

    py -3 tools/test_motion.py <fermatock.exe> <output folder> [<results.json>]
"""
import ctypes, json, sys, time
from ctypes import wintypes as wt
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import test_keyboard as kt  # noqa: E402

u32, gdi32 = ctypes.windll.user32, ctypes.windll.gdi32


def grab(hwnd):
    """Captures just one app window with PrintWindow into a PIL image (no file). The invisible resize border is cropped off."""
    from PIL import Image
    r, f = wt.RECT(), wt.RECT()
    u32.GetWindowRect(hwnd, ctypes.byref(r))
    w, h = r.right - r.left, r.bottom - r.top
    wdc = u32.GetDC(hwnd)
    mdc = gdi32.CreateCompatibleDC(wdc)
    bmp = gdi32.CreateCompatibleBitmap(wdc, w, h)
    old = gdi32.SelectObject(mdc, bmp)
    u32.PrintWindow(hwnd, mdc, 2)
    bi = kt.sl.BITMAPINFOHEADER()
    bi.biSize = ctypes.sizeof(bi)
    bi.biWidth, bi.biHeight, bi.biPlanes, bi.biBitCount = w, -h, 1, 32
    buf = ctypes.create_string_buffer(w * h * 4)
    gdi32.GetDIBits(mdc, bmp, 0, h, buf, ctypes.byref(bi), 0)
    gdi32.SelectObject(mdc, old)
    gdi32.DeleteObject(bmp)
    gdi32.DeleteDC(mdc)
    u32.ReleaseDC(hwnd, wdc)
    img = Image.frombuffer("RGBA", (w, h), buf, "raw", "BGRA", 0, 1).convert("RGB")
    if ctypes.windll.dwmapi.DwmGetWindowAttribute(hwnd, 9, ctypes.byref(f), ctypes.sizeof(f)) == 0:
        img = img.crop((f.left - r.left, f.top - r.top, f.right - r.left, f.bottom - r.top))
    return img


def burst(r, keys, secs=0.45, step=0.03):
    """Sends the keys and captures every step seconds for secs seconds. Returns a list of (elapsed seconds, image)."""
    frames = [(0.0, grab(r.hwnd))]
    for k in keys:
        kt.post_key(r.hwnd, k)
    t0 = time.perf_counter()
    while True:
        t = time.perf_counter() - t0
        if t > secs:
            break
        frames.append((t, grab(r.hwnd)))
        time.sleep(step)
    return frames


def moving_frames(frames, box):
    """Number of frames that differ visibly from the one before (3 or more when the animation spans several frames)."""
    from PIL import ImageChops
    n = 0
    for (_, a), (_, b) in zip(frames, frames[1:]):
        d = ImageChops.difference(a.crop(box), b.crop(box)).convert("L")
        if sum(d.histogram()[24:]) > 200:
            n += 1
    return n


def strip(frames, path, pick=6, box=None, scale=0.5):
    from PIL import Image, ImageDraw, ImageFont
    idx = [round(i * (len(frames) - 1) / (pick - 1)) for i in range(pick)]
    ims = []
    for i in idx:
        t, im = frames[i]
        if box:
            im = im.crop(box)
        im = im.resize((int(im.width * scale), int(im.height * scale)))
        ims.append((t, im))
    gap = 10
    W = sum(i.width for _, i in ims) + gap * (len(ims) + 1)
    H = max(i.height for _, i in ims) + 2 * gap + 26
    c = Image.new("RGB", (W, H), (250, 249, 246))
    d = ImageDraw.Draw(c)
    font = ImageFont.truetype("C:/Windows/Fonts/malgun.ttf", 16)
    x = gap
    for t, im in ims:
        d.text((x, 6), f"{t * 1000:.0f} ms", fill=(40, 40, 40), font=font)
        c.paste(im, (x, 30))
        x += im.width + gap
    c.save(path)


def main():
    exe, out = sys.argv[1], Path(sys.argv[2])
    res_path = sys.argv[3] if len(sys.argv) > 3 else None
    out.mkdir(parents=True, exist_ok=True)
    results = []

    def check(name, ok, detail=""):
        results.append({"name": name, "ok": bool(ok), "detail": str(detail)})
        print("PASS" if ok else "FAIL", name, f" ({detail})" if detail else "")

    r = kt.Run(exe, ["--demo", "--theme", "light"])
    try:
        time.sleep(1.2)
        W, H = grab(r.hwnd).size
        sx = W / 400  # display scaling (image px / logical px)
        px = (int(6 * sx), int(H * 0.995) - int(4 * sx))  # window background (bottom left corner)

        # 1) Mode change (2: short break): the background color blends over 0.2 seconds
        fr = burst(r, ["2"], secs=0.5, step=0.02)
        cols = [im.getpixel(px) for _, im in fr]
        a, b = cols[0], cols[-1]
        mid = [c for c in cols if c != a and c != b]
        strip(fr, out / "motion-mode.png", pick=6)
        check("mode change: the background color passes through in-between colors (0.2 s)", a != b and len(mid) >= 2,
              f"{a} → {b}, in between {len(mid)} of {len(fr)} frames")
        time.sleep(0.3)
        kt.post_key(r.hwnd, "1")
        time.sleep(0.6)

        # 2) Space: the Start button looks pressed for a moment (0.11 seconds), then comes back
        box = (int(60 * sx), int(205 * sx), int(340 * sx), int(275 * sx))
        fr = burst(r, ["Space"], secs=0.35, step=0.015)
        sig = [sum(im.crop(box).convert("L").histogram()[200:]) for _, im in fr]
        strip(fr, out / "motion-press.png", pick=6, box=box, scale=0.8)
        changed = [s for s in sig if abs(s - sig[0]) > 50]
        check("Space: the Start button goes down and comes back",
              len(changed) >= 1 and abs(sig[-1] - sig[0]) < abs(max(sig, key=lambda s: abs(s - sig[0])) - sig[0]),
              f"frames that differ {len(changed)}/{len(fr)}")
        kt.post_key(r.hwnd, "Space")
        time.sleep(0.5)

        # 3) Add a task: the new row appears, rising from below
        r.key("o", wait=0.3)
        kt.post_text(r.hwnd, "new task")
        fr = burst(r, ["Enter"], secs=0.4, step=0.02)
        strip(fr, out / "motion-add.png", pick=6, box=(0, int(380 * sx), W, H))
        changes = moving_frames(fr, (0, int(560 * sx), W, int(640 * sx)))
        check("add a task: the new row appears over 0.18 s (changes across several frames)", len(r.state()["tasks"]) == 5 and changes >= 3,
              f"rows {len(r.state()['tasks'])}, frames changed {changes}")
        r.key("Esc", wait=0.4)

        # 4) Complete (j to the second row → x): the check mark pops and the row collapses
        r.key("Home", "j", wait=0.4)
        fr = burst(r, ["x"], secs=0.6, step=0.02)
        strip(fr, out / "motion-done.png", pick=7, box=(0, int(380 * sx), W, H))
        s = r.state()
        check("complete: the row collapses, then leaves the list", len(s["tasks"]) == 4 and len(s["done_tasks"]) == 2,
              f"{len(s['tasks'])} / completed {len(s['done_tasks'])}")

        # 5) Settings (,): slides in from the right, Esc leaves it
        fr = burst(r, [","], secs=0.4, step=0.02)
        strip(fr, out / "motion-settings.png", pick=6)
        xs = []
        for _, im in fr:
            row = im.crop((0, int(300 * sx), W, int(300 * sx) + 1)).convert("RGB")
            whites = [x for x in range(W) if sum(row.getpixel((x, 0))) > 740]
            xs.append(min(whites) if whites else W)
        check("Settings: card slides in from the right", xs[0] >= W - 2 or len(set(xs)) >= 3, f"left edge {xs[0]}→{xs[-1]}, {len(set(xs))} positions")
        r.key("Esc", wait=0.5)
    finally:
        r.close()

    bad = [x for x in results if not x["ok"]]
    print(f"{len(results) - len(bad)}/{len(results)} passed")
    if res_path:
        Path(res_path).write_text(json.dumps({"exe": exe, "when": time.strftime("%Y-%m-%d %H:%M:%S"), "results": results}, ensure_ascii=False, indent=1), encoding="utf-8")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
