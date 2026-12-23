"""움직임 확인: 실제 fermatock.exe의 창을 0.1~0.4초 동안 잇달아 찍어 움직임이 도는지 본다.

test_keyboard.py와 같은 방법(앱 창에만 키 메시지, 입력 장치 안 씀, 임시 데이터 폴더, 띄운 앱만 끝냄).
장면마다 찍은 그림을 한 줄로 이어 붙여 <출력 폴더>/motion-<장면>.png로 쓰고, 숫자로도 확인한다.

    py -3 tools/test_motion.py <fermatock.exe> <출력 폴더> [<결과.json>]
"""
import ctypes, json, sys, time
from ctypes import wintypes as wt
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import test_keyboard as kt  # noqa: E402

u32, gdi32 = ctypes.windll.user32, ctypes.windll.gdi32


def grab(hwnd):
    """PrintWindow로 앱 창 하나만 찍어 PIL 그림으로(파일 없이). 보이지 않는 크기 조절 테두리는 잘라 낸다."""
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
    """키를 보내고 secs 동안 step마다 찍는다. (경과 초, 그림) 목록."""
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
    """앞 장과 눈에 띄게 다른 장 수(움직임이 여러 장에 걸쳐 있으면 3 이상)."""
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
        print("통과" if ok else "실패", name, f" ({detail})" if detail else "")

    r = kt.Run(exe, ["--demo", "--theme", "light"])
    try:
        time.sleep(1.2)
        W, H = grab(r.hwnd).size
        sx = W / 400  # 화면 배율(그림 px / 논리 px)
        px = (int(6 * sx), int(H * 0.995) - int(4 * sx))  # 창 바탕(아래 왼쪽 구석)

        # 1) 모드 바꾸기(2: 짧은 휴식): 바탕색이 0.2초 동안 섞이며 바뀐다
        fr = burst(r, ["2"], secs=0.5, step=0.02)
        cols = [im.getpixel(px) for _, im in fr]
        a, b = cols[0], cols[-1]
        mid = [c for c in cols if c != a and c != b]
        strip(fr, out / "motion-mode.png", pick=6)
        check("모드 바꾸기: 바탕색이 중간색을 거쳐 바뀜(0.2초)", a != b and len(mid) >= 2, f"{a} → {b}, 중간 {len(mid)}장 / {len(fr)}장")
        time.sleep(0.3)
        kt.post_key(r.hwnd, "1")
        time.sleep(0.6)

        # 2) Space: 시작 단추가 잠깐 눌린 모양(0.11초) 뒤 돌아옴
        box = (int(60 * sx), int(205 * sx), int(340 * sx), int(275 * sx))
        fr = burst(r, ["Space"], secs=0.35, step=0.015)
        sig = [sum(im.crop(box).convert("L").histogram()[200:]) for _, im in fr]
        strip(fr, out / "motion-press.png", pick=6, box=box, scale=0.8)
        changed = [s for s in sig if abs(s - sig[0]) > 50]
        check("Space: 시작 단추가 눌렸다 돌아옴", len(changed) >= 1 and abs(sig[-1] - sig[0]) < abs(max(sig, key=lambda s: abs(s - sig[0])) - sig[0]),
              f"달라진 장 {len(changed)}/{len(fr)}")
        kt.post_key(r.hwnd, "Space")
        time.sleep(0.5)

        # 3) 할 일 추가: 새 줄이 아래에서 올라오며 나타남
        r.key("o", wait=0.3)
        kt.post_text(r.hwnd, "new task")
        fr = burst(r, ["Enter"], secs=0.4, step=0.02)
        strip(fr, out / "motion-add.png", pick=6, box=(0, int(380 * sx), W, H))
        changes = moving_frames(fr, (0, int(560 * sx), W, int(640 * sx)))
        check("할 일 추가: 새 줄이 0.18초 동안 나타남(여러 장에 걸쳐 바뀜)", len(r.state()["tasks"]) == 5 and changes >= 3, f"줄 {len(r.state()['tasks'])}, 바뀐 장 {changes}")
        r.key("Esc", wait=0.4)

        # 4) 완료(j로 둘째 줄 → x): 체크가 튀고 줄이 접힘
        r.key("Home", "j", wait=0.4)
        fr = burst(r, ["x"], secs=0.6, step=0.02)
        strip(fr, out / "motion-done.png", pick=7, box=(0, int(380 * sx), W, H))
        s = r.state()
        check("완료: 줄이 접힌 뒤 목록에서 빠짐", len(s["tasks"]) == 4 and len(s["done_tasks"]) == 2, f"{len(s['tasks'])} / 완료 {len(s['done_tasks'])}")

        # 5) 설정(,): 오른쪽에서 밀려 들어옴, Esc로 나감
        fr = burst(r, [","], secs=0.4, step=0.02)
        strip(fr, out / "motion-settings.png", pick=6)
        xs = []
        for _, im in fr:
            row = im.crop((0, int(300 * sx), W, int(300 * sx) + 1)).convert("RGB")
            whites = [x for x in range(W) if sum(row.getpixel((x, 0))) > 740]
            xs.append(min(whites) if whites else W)
        check("설정: 카드가 오른쪽에서 밀려 들어옴", xs[0] >= W - 2 or len(set(xs)) >= 3, f"왼쪽 끝 {xs[0]}→{xs[-1]}, 위치 {len(set(xs))}가지")
        r.key("Esc", wait=0.5)
    finally:
        r.close()

    bad = [x for x in results if not x["ok"]]
    print(f"{len(results) - len(bad)}/{len(results)} 통과")
    if res_path:
        Path(res_path).write_text(json.dumps({"exe": exe, "when": time.strftime("%Y-%m-%d %H:%M:%S"), "results": results}, ensure_ascii=False, indent=1), encoding="utf-8")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
