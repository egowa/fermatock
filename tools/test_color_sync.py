"""모드를 바꿀 때 제목 표시줄과 본문 색이 함께 바뀌는지, 화면에 실제로 나간 장면마다 잰다.

PrintWindow는 두 곳을 따로 그려 줄 수 있어 이 확인에는 맞지 않는다. 여기서는 데스크톱 복제(DXGI Desktop Duplication)로
합성이 끝난 장면을 하나도 빠짐없이 받아, 같은 장면 안에서 제목 표시줄·본문 위쪽·본문 아래쪽의 색을 견준다.

- 창을 잠깐 맨 위에 둔다(화면에 보이는 것을 찍으므로). 포커스는 가져오지 않고, 앱 창에만 키 메시지를 보낸다.
- 저장하는 그림은 앱 창 자리뿐이다. 시험용 임시 데이터 폴더를 쓰고, 띄운 앱만 끝낸다.
- 차이는 CIE76 색차(ΔE)로 적는다. 나란히 놓인 두 색은 약 2.3부터 구별된다고 본다.

    py -3 tools/test_color_sync.py <fermatock.exe> <결과.json> [--n 20] [--load] [--again] [--float] [--theme dark] [--shots <폴더>]
"""
import argparse, ctypes, json, multiprocessing as mp, sys, threading, time
from ctypes import POINTER, byref, c_int, c_long, c_longlong, c_uint, c_void_p, wintypes as wt
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import test_keyboard as kt  # noqa: E402

u32 = ctypes.windll.user32
SEEN = 2.3  # 이보다 큰 색차가 난 장면을 "어긋난 장면"으로 센다


def guid(s):
    import uuid
    return (ctypes.c_ubyte * 16).from_buffer_copy(uuid.UUID(s).bytes_le)


def call(obj, idx, *args, types=()):
    vt = ctypes.cast(obj, POINTER(POINTER(c_void_p))).contents
    fn = ctypes.WINFUNCTYPE(c_long, c_void_p, *types)(vt[idx])
    return fn(obj, *args) & 0xFFFFFFFF


def ok(hr, what):
    if hr:
        raise OSError(f"{what}: 0x{hr:08x}")


def release(obj):
    if obj:
        call(obj, 2)


class OUTPUT_DESC(ctypes.Structure):
    _fields_ = [("name", ctypes.c_wchar * 32), ("rect", wt.RECT), ("attached", wt.BOOL), ("rot", c_int), ("mon", c_void_p)]


class FRAME_INFO(ctypes.Structure):
    _fields_ = [("present", c_longlong), ("mouse", c_longlong), ("accum", c_uint), ("coalesced", wt.BOOL), ("masked", wt.BOOL),
                ("px", c_long), ("py", c_long), ("pvis", wt.BOOL), ("meta", c_uint), ("shape", c_uint)]


class TEX_DESC(ctypes.Structure):
    _fields_ = [(n, c_uint) for n in ("w", "h", "mips", "arr", "fmt", "sc", "sq", "usage", "bind", "cpu", "misc")]


class MAPPED(ctypes.Structure):
    _fields_ = [("data", c_void_p), ("row", c_uint), ("depth", c_uint)]


class BOX(ctypes.Structure):
    _fields_ = [(n, c_uint) for n in ("left", "top", "front", "right", "bottom", "back")]


class Screen:
    """rect(화면 좌표)가 있는 모니터의 합성 결과를 장면마다 받는다."""

    def __init__(self, rect):
        self.rect = rect
        fac = c_void_p()
        ok(ctypes.windll.dxgi.CreateDXGIFactory1(byref(guid("770aae78-f26f-4dba-a829-253c83d1b387")), byref(fac)) & 0xFFFFFFFF, "factory")
        found = None
        for ai in range(8):
            ad = c_void_p()
            if call(fac, 12, ai, byref(ad), types=(c_uint, c_void_p)):
                break
            for oi in range(8):
                out = c_void_p()
                if call(ad, 7, oi, byref(out), types=(c_uint, c_void_p)):
                    break
                d = OUTPUT_DESC()
                call(out, 7, byref(d), types=(c_void_p,))
                r = d.rect
                if d.attached and r.left <= rect[0] and r.top <= rect[1] and r.right >= rect[2] and r.bottom >= rect[3]:
                    found = (ad, out, r)
                    break
            if found:
                break
        if not found:
            raise RuntimeError("창이 한 모니터 안에 다 들어 있지 않음")
        ad, out, r = found
        self.dev, self.ctx = c_void_p(), c_void_p()
        ok(ctypes.windll.d3d11.D3D11CreateDevice(ad, 0, None, 0, None, 0, 7, byref(self.dev), None, byref(self.ctx)) & 0xFFFFFFFF, "device")
        out1 = c_void_p()
        ok(call(out, 0, byref(guid("00cddea8-939b-4b83-a340-a685226666cc")), byref(out1), types=(c_void_p, c_void_p)), "output1")
        self.dup = c_void_p()
        ok(call(out1, 22, self.dev, byref(self.dup), types=(c_void_p, c_void_p)), "DuplicateOutput")
        self.box = BOX(rect[0] - r.left, rect[1] - r.top, 0, rect[2] - r.left, rect[3] - r.top, 1)
        self.w, self.h = rect[2] - rect[0], rect[3] - rect[1]
        td = TEX_DESC(self.w, self.h, 1, 1, 87, 1, 0, 3, 0, 0x20000, 0)  # B8G8R8A8, STAGING, CPU_READ
        self.stage = c_void_p()
        ok(call(self.dev, 5, byref(td), None, byref(self.stage), types=(c_void_p, c_void_p, c_void_p)), "staging")

    def next(self, timeout_ms):
        """다음 장면: (합성 시각[초], 앞 장면부터 쌓인 수, 그림 배열 BGRA). 바뀐 것이 없으면 None."""
        info, res = FRAME_INFO(), c_void_p()
        hr = call(self.dup, 8, timeout_ms, byref(info), byref(res), types=(c_uint, c_void_p, c_void_p))
        if hr == 0x887A0027:  # DXGI_ERROR_WAIT_TIMEOUT
            return None
        ok(hr, "AcquireNextFrame")
        try:
            if not info.present:  # 마우스 모양만 움직임
                return None
            tex = c_void_p()
            ok(call(res, 0, byref(guid("6f15aaf2-d208-4e89-9ab4-489535d34f9c")), byref(tex), types=(c_void_p, c_void_p)), "texture")
            call(self.ctx, 46, self.stage, 0, 0, 0, 0, tex, 0, byref(self.box),
                 types=(c_void_p, c_uint, c_uint, c_uint, c_uint, c_void_p, c_uint, c_void_p))
            release(tex)
            m = MAPPED()
            ok(call(self.ctx, 14, self.stage, 0, 1, 0, byref(m), types=(c_void_p, c_uint, c_int, c_uint, c_void_p)), "Map")
            raw = np.ctypeslib.as_array(ctypes.cast(m.data, POINTER(ctypes.c_ubyte)), (self.h, m.row))
            img = raw[:, : self.w * 4].reshape(self.h, self.w, 4).copy()
            call(self.ctx, 15, self.stage, 0, types=(c_void_p, c_uint))
        finally:
            release(res)
            call(self.dup, 14)
        return info.present / QPF, info.accum, img

    def close(self):
        for o in (self.dup, self.stage, self.ctx, self.dev):
            release(o)


_q = c_longlong()
ctypes.windll.kernel32.QueryPerformanceFrequency(byref(_q))
QPF = _q.value


def lab(rgb):
    c = np.asarray(rgb, float) / 255
    c = np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)
    x, y, z = np.array([[0.4124, 0.3576, 0.1805], [0.2126, 0.7152, 0.0722], [0.0193, 0.1192, 0.9505]]) @ c / np.array([0.9505, 1, 1.089])
    f = [t ** (1 / 3) if t > 0.008856 else 7.787 * t + 16 / 116 for t in (x, y, z)]
    return np.array([116 * f[1] - 16, 500 * (f[0] - f[1]), 200 * (f[1] - f[2])])


def de(a, b):
    return float(np.linalg.norm(lab(a) - lab(b)))


def frame_rect(hwnd):
    r = wt.RECT()
    ctypes.windll.dwmapi.DwmGetWindowAttribute(wt.HWND(hwnd), 9, byref(r), ctypes.sizeof(r))
    return r.left, r.top, r.right, r.bottom


def busy(stop):
    ctypes.windll.kernel32.SetPriorityClass(wt.HANDLE(-1), 0x20)  # NORMAL: 보통 프로그램이 바쁜 상황
    x = 1
    while not stop.is_set():
        for _ in range(200000):
            x = x * 1103515245 + 12345 & 0x7FFFFFFF


def patch(img, x, y):
    p = img[y - 1: y + 2, x - 1: x + 2, 2::-1].reshape(-1, 3)
    return tuple(int(v) for v in np.median(p, axis=0))


def switch(scr, hwnd, keys, points, secs=0.6, keep=False, gap=0.09):
    """키를 보내고(여럿이면 gap초 간격: 섞이는 도중에 다시 바꾸기) secs 동안 나온 장면마다 자리별 색을 적는다."""
    while scr.next(0):
        pass
    kt.post_key(hwnd, keys[0])
    for i, k in enumerate(keys[1:], 1):
        threading.Timer(gap * i, kt.post_key, (hwnd, k)).start()
    t0 = time.perf_counter()
    rows, pics = [], []
    while (left := t0 + secs - time.perf_counter()) > 0:
        f = scr.next(max(1, int(left * 1000)))
        if not f:
            continue
        t, accum, img = f
        rows.append({"ms": round((t - t0) * 1000, 1), "at": t, "accum": accum, **{k: patch(img, *p) for k, p in points.items()}})
        if keep:
            pics.append(img)
    return rows, pics


def covered(rows, before):
    """다른 창이 재는 자리를 덮었는지: 처음 색과 마지막 색을 잇는 선에서 벗어난 색이 있으면 그 전환은 버린다."""
    a, b = np.array(before["cap"], float), np.array(rows[-1]["cap"], float)
    d = b - a
    n = float(d @ d) or 1.0
    for f in rows:
        for k in before:
            v = np.array(f[k], float) - a
            if np.linalg.norm(v - d * min(1, max(0, float(v @ d) / n))) > 8:
                return True
    return False


def judge(rows, before):
    """한 번의 전환: 어긋난 장면 수, 가장 큰 색차, 어긋나 보인 시간, 전환 길이."""
    prev = {"ms": 0.0, "accum": 1, **before}
    seq = [prev] + rows
    end = rows[-1] if rows else prev
    out = []
    for i, f in enumerate(seq):
        nxt = seq[i + 1]["ms"] if i + 1 < len(seq) else f["ms"]
        out.append((max(de(f["cap"], f[k]) for k in before if k != "cap"), nxt - f["ms"]))
    moving = [f["ms"] for a, f in zip(seq, seq[1:]) if any(a[k] != f[k] for k in before)]
    return {
        "max_de": round(max(d for d, _ in out), 1),
        "off_frames": sum(d > SEEN for d, _ in out),
        "off_ms": round(sum(t for d, t in out if d > SEEN), 1),
        "steps": len(moving),
        "span_ms": round(moving[-1] - moving[0], 1) if moving else 0,
        "start_ms": moving[0] if moving else None,
        "missed": sum(max(0, f["accum"] - 1) for f in rows),
        "end_equal": all(end[k] == end["cap"] for k in before),
        "end": end["cap"],
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("exe")
    ap.add_argument("out")
    ap.add_argument("--n", type=int, default=20, help="모드를 바꾸는 횟수")
    ap.add_argument("--load", action="store_true", help="모든 CPU 코어를 바쁘게 해 놓고 잰다")
    ap.add_argument("--again", action="store_true", help="섞이는 도중에 두 번 더 바꾼다")
    ap.add_argument("--float", action="store_true", help="플로팅 창도 켜고 함께 견준다")
    ap.add_argument("--shots", help="첫 전환의 장면 그림을 넣을 폴더")
    ap.add_argument("--theme", default="light")
    a = ap.parse_args()

    ctypes.windll.kernel32.SetPriorityClass(wt.HANDLE(-1), 0x80)  # HIGH: CPU가 바빠도 장면을 놓치지 않게(재는 쪽만)
    r = kt.Run(a.exe, ["--demo", "--theme", a.theme])
    stop, hogs = mp.Event(), []
    try:
        u32.SetWindowPos(wt.HWND(r.hwnd), wt.HWND(-1), 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010)  # 맨 위, 활성화하지 않음
        rect = main_rect = frame_rect(r.hwnd)
        flt = None
        if a.float:
            r.key("f", wait=0.8)
            flt = frame_rect(r.state()["float"]["hwnd"])
            rect = tuple(f(p, q) for f, p, q in zip((min, min, max, max), rect, flt))
        scr = Screen(rect)
        time.sleep(0.4)
        W, H = main_rect[2] - main_rect[0], main_rect[3] - main_rect[1]
        k = W / 400
        points = {"cap": (int(W * 0.5), int(16 * k)), "top": (int(3 * k), int(40 * k)), "bot": (int(6 * k), H - int(8 * k))}
        points = {n: (x + main_rect[0] - rect[0], y + main_rect[1] - rect[1]) for n, (x, y) in points.items()}
        if flt:
            points["flt"] = (flt[0] - rect[0] + int(6 * k), (flt[1] + flt[3]) // 2 - rect[1])
        if a.load:
            hogs = [mp.Process(target=busy, args=(stop,), daemon=True) for _ in range(mp.cpu_count())]
            for h in hogs:
                h.start()
            time.sleep(1.5)
        trials, first, hidden = [], None, 0
        before = None
        for i in range(a.n + 1):
            go, back = ("2", "1") if i % 2 else ("1", "2")   # 집중 ↔ 짧은 휴식
            rows, pics = switch(scr, r.hwnd, [go, back, go] if a.again else [go], points, keep=bool(a.shots) and i == 1)
            if i and before and rows and covered(rows, before):
                hidden += 1
            elif i and before:
                j = judge(rows, before)
                j["rows"] = rows
                trials.append(j)
                if pics:
                    first = (rows, pics)
            if rows:
                before = {k: rows[-1][k] for k in points}
            elif before is None:  # 이미 그 모드라 바뀐 것이 없다: 지금 색을 한 번 읽는다
                u32.RedrawWindow(wt.HWND(r.hwnd), None, None, 0x0001 | 0x0100)
                f = scr.next(300)
                before = {k: patch(f[2], *p) for k, p in points.items()} if f else None
        scr.close()
        mode = r.state()["mode"]
        if first:
            from PIL import Image
            d = Path(a.shots)
            d.mkdir(parents=True, exist_ok=True)
            for row, img in zip(*first):
                Image.fromarray(img[:, :, 2::-1]).save(d / f"{row['ms']:06.1f}.png")
    finally:
        stop.set()
        for h in hogs:
            h.join(3)
            if h.is_alive():
                h.terminate()
        r.close()

    if not trials:
        sys.exit(f"장면을 받지 못함(화면이 꺼졌거나 창이 가려짐). 가려진 전환 {hidden}, 앱의 모드 {mode}")
    med = lambda k: round(float(np.median([t[k] for t in trials])), 1)  # noqa: E731
    s = {"n": len(trials), "covered": hidden, "max_de_median": med("max_de"), "max_de_worst": max(t["max_de"] for t in trials),
         "off_frames_median": med("off_frames"), "off_frames_worst": max(t["off_frames"] for t in trials),
         "off_ms_median": med("off_ms"), "off_ms_worst": max(t["off_ms"] for t in trials),
         "clean": sum(t["off_frames"] == 0 for t in trials), "steps_median": med("steps"), "span_ms_median": med("span_ms"),
         "missed": sum(t["missed"] for t in trials), "end_equal": all(t["end_equal"] for t in trials)}
    print(json.dumps(s, ensure_ascii=False))
    Path(a.out).parent.mkdir(parents=True, exist_ok=True)
    Path(a.out).write_text(json.dumps({"exe": a.exe, "load": a.load, "again": a.again, "float": a.float, "theme": a.theme, "when": time.strftime("%Y-%m-%d %H:%M:%S"),
                                       "summary": s, "trials": trials}, ensure_ascii=False), encoding="utf-8")


if __name__ == "__main__":
    main()
