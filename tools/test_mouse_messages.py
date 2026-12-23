"""Runs the "one full pass with the mouse only" scenario of test_mouse.py without the real mouse.

Mouse messages (WM_MOUSEMOVE, WM_LBUTTONDOWN/UP) and close (WM_CLOSE) are posted to the app's own windows only.
The user's cursor, keyboard and foreground window are not touched, so the test can run to the end even while the
user is working on the PC. Only the task titles are entered as character messages.
What differs from a real hand on the mouse (window activation, cursor shape) is not covered by this test.

    py -3 tools/test_mouse_messages.py <fermatock.exe> <results.json> <screenshot folder>
"""
import json, sys, time
from ctypes import wintypes as wt
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import test_mouse as ut  # noqa: E402

u32, sl = ut.u32, ut.sl


class Msg(ut.Session):
    def check_user(self):
        pass

    def activate(self):
        self.hwnd = self.find_main()
        sl.park(self.hwnd, 0)

    def guard_point(self, x, y):
        pass

    def target(self, x, y):
        """The app window that contains the point. If there is a popup, that one (the smallest window)."""
        hit = []
        for w in sl.windows([self.proc.pid]):
            r = wt.RECT()
            u32.GetWindowRect(w["hwnd"], ut.ctypes.byref(r))
            if r.left <= x < r.right and r.top <= y < r.bottom:
                hit.append(((r.right - r.left) * (r.bottom - r.top), w["hwnd"]))
        if not hit:
            raise ut.Abort("no app window at the point to click")
        return min(hit)[1]

    def post(self, x, y, *msgs):
        h = self.target(x, y)
        p = wt.POINT(int(x), int(y))
        u32.ScreenToClient(h, ut.ctypes.byref(p))
        for m, wp in msgs:
            u32.PostMessageW(h, m, wp, ((p.y & 0xFFFF) << 16) | (p.x & 0xFFFF))

    def move(self, x, y):
        self.post(x, y, (0x200, 0))

    def hover(self, e):
        """With messages the hovered state does not last (the real cursor is elsewhere, so Windows reports
        "leave" right away). The row buttons are also shown on the selected row, so click the row to select it."""
        self.click_xy(e["x"] + e["w"] / 2, e["y"] + e["h"] / 2)

    def click_xy(self, x, y, after=0.35):
        self.post(x, y, (0x200, 0), (0x201, 1), (0x202, 0))
        time.sleep(after)

    def type_text(self, text):
        for ch in text:
            u32.PostMessageW(self.hwnd, 0x100, 0xE7, 1)  # VK_PACKET (the same path as characters from an input method)
            u32.PostMessageW(self.hwnd, 0x102, ord(ch), 1)
            u32.PostMessageW(self.hwnd, 0x101, 0xE7, 0xC0000001)
            time.sleep(0.03)
        time.sleep(0.3)

    def click_close_button(self):
        u32.PostMessageW(self.hwnd, 0x112, 0xF060, 0)  # SC_CLOSE, which Windows sends when Close (X) is clicked
        time.sleep(0.6)

    def finish(self):
        if self.proc and self.proc.poll() is None:
            self.second("--cmd", "quit")
            try:
                self.proc.wait(timeout=10)
            except Exception:
                self.proc.kill()


def main():
    exe, dest, shots = sys.argv[1:4]
    Path(shots).mkdir(parents=True, exist_ok=True)
    r = {"exe": exe, "started": time.strftime("%Y-%m-%d %H:%M:%S"), "input": "window messages"}
    s = Msg(exe, shots)
    try:
        ut.scenario(s)
        r["result"] = "pass"
    except Exception as e:
        r["result"], r["reason"] = "aborted", repr(e)
        print("Aborted:", e)
    finally:
        s.finish()
    r["steps"] = s.steps
    Path(dest).write_text(json.dumps(r, ensure_ascii=False, indent=1), encoding="utf-8")
    print("Overall:", r["result"], len(s.steps))


if __name__ == "__main__":
    main()
