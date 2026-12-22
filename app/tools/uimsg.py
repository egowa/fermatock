"""AC-14: uitest.py의 "마우스만으로 한 바퀴" 시나리오를 실제 마우스 없이 돌린다(7단계).

Takt 자신의 창에만 마우스 메시지(WM_MOUSEMOVE, WM_LBUTTONDOWN/UP)와 닫기(WM_CLOSE)를 넣는다. 사용자의 커서·키보드·맨 앞 창을
건드리지 않으므로 사용자가 PC를 쓰는 중에도 끝까지 돌릴 수 있다. 할 일 제목만 글자 메시지로 넣는다.
실제 손으로 누를 때와 다른 점(창 활성화, 커서 모양)은 이 시험이 보지 않는다.

    py -3 tools/uimsg.py <takt.exe> <결과.json> <그림 폴더>
"""
import json, sys, time
from ctypes import wintypes as wt
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import uitest as ut  # noqa: E402

u32, sl = ut.u32, ut.sl
# 4단계 뒤에 화면 낭독기용 이름이 바뀐 단추: (옛 이름, 역할) → (새 이름의 앞부분, 역할)
RENAMED = {**{(x, "Button"): x + " (" for x in ("시작", "일시정지", "재개", "초기화", "계속하기", "실행 취소")},
           **{(x, "Button"): x + ": " for x in ("위로", "아래로", "수정", "삭제", "할당", "기록 삭제")},
           ("완료", "CheckBox"): "완료: ", ("변경", "Button"): "할당 변경: ",
           ("기록", "Button"): "기록 화면", ("설정", "Button"): "설정 화면", ("할 일", "Button"): "할 일 화면으로"}


class Msg(ut.Session):
    def check_user(self):
        pass

    def activate(self):
        self.hwnd = self.find_main()
        sl.park(self.hwnd, 0)

    def guard_point(self, x, y):
        pass

    def target(self, x, y):
        """점을 품은 Takt 창. 팝업이 있으면 그것(가장 작은 창)."""
        hit = []
        for w in sl.windows([self.proc.pid]):
            r = wt.RECT()
            u32.GetWindowRect(w["hwnd"], ut.ctypes.byref(r))
            if r.left <= x < r.right and r.top <= y < r.bottom:
                hit.append(((r.right - r.left) * (r.bottom - r.top), w["hwnd"]))
        if not hit:
            raise ut.Abort("누를 자리에 Takt 창이 없음")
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
        """메시지로는 마우스를 올린 상태가 남지 않는다(진짜 커서가 다른 곳에 있어 Windows가 바로 '나감'을 알린다).
        줄 단추는 고른 줄에도 보이므로 줄을 눌러 고른다."""
        self.click_xy(e["x"] + e["w"] / 2, e["y"] + e["h"] / 2)

    def click_xy(self, x, y, after=0.35):
        self.post(x, y, (0x200, 0), (0x201, 1), (0x202, 0))
        time.sleep(after)

    def find(self, name, typ=None, prefix=False, within=None, nth=0):
        if (name, typ) in RENAMED:
            name, prefix = RENAMED[(name, typ)], True
        elif typ == "TabItem":
            prefix = True  # 고른 탭은 이름 뒤에 ", 선택됨"이 붙는다
        return super().find(name, typ, prefix, within, nth)

    def type_text(self, text):
        for ch in text:
            u32.PostMessageW(self.hwnd, 0x100, 0xE7, 1)  # VK_PACKET(입력기가 넣는 글자와 같은 길)
            u32.PostMessageW(self.hwnd, 0x102, ord(ch), 1)
            u32.PostMessageW(self.hwnd, 0x101, 0xE7, 0xC0000001)
            time.sleep(0.03)
        time.sleep(0.3)

    def click_close_button(self):
        u32.PostMessageW(self.hwnd, 0x112, 0xF060, 0)  # 닫기(X)를 눌렀을 때 Windows가 보내는 SC_CLOSE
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
    r = {"exe": exe, "started": time.strftime("%Y-%m-%d %H:%M:%S"), "input": "창 메시지"}
    s = Msg(exe, shots)
    try:
        ut.scenario(s)
        r["result"] = "pass"
    except Exception as e:
        r["result"], r["reason"] = "aborted", repr(e)
        print("중단:", e)
    finally:
        s.finish()
    r["steps"] = s.steps
    Path(dest).write_text(json.dumps(r, ensure_ascii=False, indent=1), encoding="utf-8")
    print("전체:", r["result"], len(s.steps))


if __name__ == "__main__":
    main()
