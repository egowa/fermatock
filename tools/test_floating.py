"""6단계 시험(실제 fermatock.exe): 플로팅 타이머(6-1), 명령어 팔레트(6-2), 색(6-3), 자동 실행 설정과 두 번째 실행(6-4).

test_keyboard.py와 같은 방법: 앱 자신의 창에만 메시지를 보내고(사용자의 마우스·키보드를 쓰지 않음), 임시 데이터 폴더를 쓰고,
띄운 앱만 끝낸다. 자동 실행은 진짜 Run 키가 아니라 시험용 키(TAKT_AUTOSTART_KEY)에 쓰고 끝나면 지운다.

포커스 확인: 맨 앞 창(GetForegroundWindow)을 처음부터 끝까지 빠르게 지켜보며 플로팅 창이 한 번이라도 맨 앞이 되는지 본다.

    py -3 tools/test_floating.py <fermatock.exe> <결과.json>
"""
import ctypes, json, os, subprocess, sys, tempfile, threading, time, winreg
from ctypes import wintypes as wt
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import test_keyboard as kt  # noqa: E402

u32 = ctypes.windll.user32
u32.GetForegroundWindow.restype = wt.HWND
u32.SendMessageW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
u32.GetWindowLongPtrW.argtypes = [wt.HWND, ctypes.c_int]
u32.GetWindowLongPtrW.restype = ctypes.c_ssize_t
u32.GetDpiForWindow.argtypes = [wt.HWND]
WM_MOUSEMOVE, WM_LDOWN, WM_LUP = 0x200, 0x201, 0x202
WM_SYSCOMMAND, SC_MINIMIZE, SC_RESTORE, WM_CLOSE, WM_DISPLAYCHANGE = 0x112, 0xF020, 0xF120, 0x10, 0x7E
EX_NOACTIVATE, EX_TOOL, EX_TOP, EX_APP = 0x08000000, 0x80, 0x8, 0x40000


class Watch(threading.Thread):
    """맨 앞 창이 바뀔 때마다 적는다(2ms마다)."""
    def __init__(self):
        super().__init__(daemon=True)
        self.seen, self.stop = [], False
        self.start()

    def run(self):
        last = None
        while not self.stop:
            h = u32.GetForegroundWindow()
            if h != last:
                self.seen.append((time.perf_counter(), h))
                last = h
            time.sleep(0.002)


def mouse(h, msg, x, y, down=False):
    u32.PostMessageW(h, msg, 1 if down else 0, ((y & 0xFFFF) << 16) | (x & 0xFFFF))


def drag(h, dx, dy, steps=1):
    """플로팅 창을 끈다. 창이 마우스를 따라오므로 실제 Windows처럼 매번 누른 점으로 돌아온 이동도 보낸다."""
    mouse(h, WM_MOUSEMOVE, 40, 40)
    mouse(h, WM_LDOWN, 40, 40, True)
    time.sleep(0.05)
    for _ in range(steps):
        mouse(h, WM_MOUSEMOVE, 40 + dx // steps, 40 + dy // steps, True)
        time.sleep(0.03)
        mouse(h, WM_MOUSEMOVE, 40, 40, True)
        time.sleep(0.03)


def drop(h):
    mouse(h, WM_LUP, 40, 40)
    time.sleep(0.4)


class App(kt.Run):
    """데이터 폴더를 이어 쓸 수 있는 Run."""
    def __init__(self, exe, data=None, extra=(), key=None):
        self.exe = exe
        self.data = Path(data or tempfile.mkdtemp(prefix="takt-float-"))
        self.probe = self.data / "probe.json"
        self.probe.unlink(missing_ok=True)
        self.env = dict(os.environ, TAKT_PROBE=str(self.probe), TAKT_PROBE_POLL="1", TAKT_SILENT="1")
        self.env.pop("TAKT_AUTOSTART_KEY", None)
        if key:
            self.env["TAKT_AUTOSTART_KEY"] = key
        self.p = subprocess.Popen([exe, "--data", str(self.data), *extra], env=self.env)
        self.hwnd = None
        t0 = time.time()
        while time.time() - t0 < 15 and not self.probe.exists():
            time.sleep(0.05)
        while "--tray" not in extra and time.time() - t0 < 15:
            ws = [w for w in kt.sl.windows([self.p.pid]) if kt.sl.APP_NAME in w["title"]]
            if ws:
                self.hwnd = ws[0]["hwnd"]
                kt.sl.park(self.hwnd)
                break
            time.sleep(0.05)
        time.sleep(0.8)

    def cmd(self, c, wait=0.5):
        subprocess.run([self.exe, "--data", str(self.data), "--cmd", c], env=self.env, check=True)
        time.sleep(wait)
        return self.state()

    def quit(self):
        self.cmd("quit", 0)
        try:
            self.p.wait(8)
        except subprocess.TimeoutExpired:
            self.close()
            raise

    def until(self, f, secs=3.0):
        t0 = time.time()
        while True:
            s = self.state()
            if f(s) or time.time() - t0 > secs:
                return s
            time.sleep(0.05)

    def float_windows(self):
        return [w for w in kt.sl.windows([self.p.pid]) if w["title"] == "플로팅 타이머"]


def delete_tree(key):
    ctypes.windll.advapi32.RegDeleteTreeW(ctypes.c_void_p(0x80000001), key)


def main():
    exe, out = sys.argv[1], sys.argv[2]
    results = []

    def check(name, ok, detail=""):
        results.append({"step": name, "ok": bool(ok), "detail": str(detail)})
        print(("통과 " if ok else "실패 ") + name + (f"  ({detail})" if detail != "" else ""))

    watch = Watch()
    floats = set()
    fg0 = u32.GetForegroundWindow()
    testkey = rf"Software\TaktTest-float-{os.getpid()}"

    # ---------- 6-1 ----------
    r = App(exe)
    try:
        s = r.state()
        check("기본은 꺼짐, 창도 만들지 않음", not s["float"]["on"] and s["float"]["hwnd"] == 0)
        s = r.key("f", wait=0.1)
        s = r.until(lambda s: s["float"]["on"] and s["float"]["hwnd"])
        time.sleep(0.4)
        s = r.state()
        h = s["float"]["hwnd"]
        floats.add(h)
        ws = r.float_windows()
        check("f → 플로팅 창이 뜸", len(ws) == 1 and ws[0]["hwnd"] == h, ws and ws[0]["rect"])
        ex = u32.GetWindowLongPtrW(h, -20)
        check("항상 위", ex & EX_TOP)
        check("작업 표시줄·Alt+Tab에 안 나옴(도구 창, 앱 창 아님)", ex & EX_TOOL and not ex & EX_APP, hex(ex & 0xFFFFFFFF))
        check("활성화하지 않는 창", ex & EX_NOACTIVATE)
        dpi = u32.GetDpiForWindow(h)
        l, t, rr, b = s["float"]["rect"]
        check("크기 = 128×48 × 배율(04 문서의 200% 함정)", (rr - l, b - t) == (128 * dpi // 96, 48 * dpi // 96), f"{rr-l}×{b-t}, {dpi} dpi")
        work = wt.RECT()
        u32.SystemParametersInfoW(0x30, 0, ctypes.byref(work), 0)
        check("처음 자리: 작업 영역 오른쪽 아래 안쪽", l > work.right // 2 and rr <= work.right and b <= work.bottom, s["float"]["rect"])
        check("시간이 메인 화면과 같음", s["float"]["time"] == s["time"] == "25:00", s["float"]["time"])
        s = r.key("Space", wait=1.4)
        check("진행하면 플로팅도 초마다 바뀜", s["status"] == "running" and s["float"]["time"] == s["time"] != "25:00", s["float"]["time"])

        drag(h, -500, -300, 10)
        drop(h)
        s = r.state()
        moved = (s["float"]["rect"][0] - l, s["float"]["rect"][1] - t)
        check("끌어서 옮기기", moved == (-500, -300), moved)
        check("끌어도 메인 창·세션은 그대로", s["status"] == "running" and s["visible"])
        # 실제 커서가 끌고 갈 길(가로줄)에 있으면 창이 그 밑을 지날 때 Windows가 진짜 WM_MOUSEMOVE를 섞어 보낸다. 줄을 비켜 간다.
        cur = wt.POINT()
        u32.GetCursorPos(ctypes.byref(cur))
        if s["float"]["rect"][1] - 40 < cur.y < s["float"]["rect"][3] + 40:
            drag(h, 0, -300)
            drop(h)
            s = r.state()
        spot = s["float"]["rect"]
        # 화면 밖으로 끌면 놓을 때 안으로
        drag(h, -spot[0] - 100, 0, 4)
        time.sleep(0.25)
        away = r.state()["float"]["rect"]
        drop(h)
        s = r.state()
        check("화면 밖에서 놓으면 안으로 들어옴", away[0] < 0 and s["float"]["rect"][0] == 0, f"{away[0]} → {s['float']['rect'][0]}")
        # 다시 원래 자리로
        drag(h, spot[0], 0, 4)
        drop(h)
        s = r.state()
        spot = s["float"]["rect"]
        # 껐다 켜기, 여러 번(두 번째부터 활성화하던 winit의 함정)
        for _ in range(4):
            r.key("f", wait=0.15)
        s = r.until(lambda s: s["float"]["on"])
        ex = u32.GetWindowLongPtrW(h, -20)
        check("여러 번 껐다 켜도 자리·성질 유지", s["float"]["rect"] == spot and ex & EX_NOACTIVATE and ex & EX_TOOL and ex & EX_TOP, s["float"]["rect"])
        # 모드 색
        page = s["colors"]["page"]
        s = r.key("Space", wait=0.2)
        s = r.key("2", wait=0.2)  # 진행 중 집중이라 묻는다
        for _ in range(30):
            if s["focus"].startswith("버리기"):
                break
            s = r.key("Tab", wait=0.05)
        s = r.key("Enter", wait=0.6)
        check("모드를 바꾸면 색도 바뀜", s["mode"] != "focus" and s["colors"]["page"] != page, f"{page} → {s['colors']['page']}")
        from test_motion import grab
        img = grab(h)
        px = img.getpixel((img.width // 2, 6))
        want = tuple(int(s["colors"]["page"][i:i + 2], 16) for i in (1, 3, 5))
        check("플로팅 바탕 = 지금 모드 색(찍은 그림)", max(abs(a - b) for a, b in zip(px, want)) <= 2, f"{px} / {want}")
        # 두 번 누르면 메인 창
        r.cmd("hide")
        mouse(h, WM_LDOWN, 40, 40, True); mouse(h, WM_LUP, 40, 40)
        mouse(h, WM_LDOWN, 40, 40, True); mouse(h, WM_LUP, 40, 40)
        s = r.until(lambda s: s["visible"])
        check("플로팅을 두 번 누르면 메인 창이 열림", s["visible"])
        check("직접 켠 것은 메인 창을 열어도 남음", s["float"]["on"])
        r.quit()
        check("종료 뒤 창이 남지 않음", r.p.poll() is not None)
    finally:
        if r.p.poll() is None:
            r.close()

    # 다시 실행: 켜 둔 것과 자리를 기억
    r2 = App(exe, r.data)
    try:
        s = r2.until(lambda s: s["float"]["on"] and s["float"]["hwnd"])
        floats.add(s["float"]["hwnd"])
        check("다시 실행해도 켜져 있고 같은 자리", s["float"]["on"] and s["float"]["rect"] == spot, f"{s['float']['rect']} / {spot}")
        # 저장된 자리가 사라진 모니터면 안으로: 화면 변경 통지로 다시 놓기
        r2.quit()
    finally:
        if r2.p.poll() is None:
            r2.close()
    import sqlite3
    db = sqlite3.connect(r.data / "takt.db")
    db.execute("UPDATE settings SET value='6000,3000,3840,0,7680,4320' WHERE key='float.place'")
    db.commit(); db.close()
    r3 = App(exe, r.data)
    try:
        s = r3.until(lambda s: s["float"]["on"] and s["float"]["hwnd"])
        time.sleep(0.3)
        s = r3.state()
        floats.add(s["float"]["hwnd"])
        l, t, rr, b = s["float"]["rect"]
        W, H = u32.GetSystemMetrics(0), u32.GetSystemMetrics(1)
        check("없는 모니터에 저장된 자리 → 지금 화면 안으로", 0 <= l and rr <= W and 0 <= t and b <= H, s["float"]["rect"])
        # 화면이 바뀌었다는 통지(앱의 감시 창에만)에도 안에 있음
        kt.sl.u32.SetWindowPos(s["float"]["hwnd"], None, W - 20, 100, 0, 0, 0x1 | 0x4 | 0x10)
        for w in kt.sl.windows([r3.p.pid], visible_only=False):
            if w["class"] == "TaktPlatformWatcher":
                u32.PostMessageW(w["hwnd"], WM_DISPLAYCHANGE, 32, 0)
        time.sleep(1.0)
        s = r3.state()
        check("화면 변경 통지 → 화면 안으로 다시 놓음", s["float"]["rect"][2] <= W, s["float"]["rect"])
    finally:
        r3.close()

    # 자동 띄우기
    r = App(exe)
    try:
        u32.PostMessageW(r.hwnd, WM_SYSCOMMAND, SC_MINIMIZE, 0)
        time.sleep(0.8)
        s = r.state()
        check("자동 띄우기를 켜지 않으면 최소화해도 안 뜸", s["float"]["away"] and not s["float"]["on"])
        u32.PostMessageW(r.hwnd, WM_SYSCOMMAND, SC_RESTORE, 0)
        time.sleep(0.8)
        r.quit()
        db = sqlite3.connect(r.data / "takt.db")
        db.execute("UPDATE settings SET value='1' WHERE key='float.auto'")
        if not db.execute("SELECT 1 FROM settings WHERE key='float.auto'").fetchone():
            db.execute("INSERT INTO settings VALUES('float.auto','1')")
        db.execute("INSERT OR REPLACE INTO settings VALUES('ui.close_hint_shown','1')")
        db.commit(); db.close()
        r = App(exe, r.data)
        s = r.state()
        check("자동 띄우기 켬: 창이 있을 때는 안 뜸", s["float"]["auto"] and not s["float"]["on"])
        r.key("Space")
        for how, go, back in [("최소화", (WM_SYSCOMMAND, SC_MINIMIZE), lambda: u32.PostMessageW(r.hwnd, WM_SYSCOMMAND, SC_RESTORE, 0)),
                              ("닫기", (WM_CLOSE, 0), lambda: r.cmd("show"))]:
            u32.PostMessageW(r.hwnd, go[0], go[1], 0)
            s = r.until(lambda s: s["float"]["on"] and s["float"]["hwnd"])
            time.sleep(0.5)
            s = r.state()
            floats.add(s["float"]["hwnd"])
            check(f"{how} → 저절로 뜸", s["float"]["on"] and r.float_windows(), s["float"]["rect"])
            a = s["float"]["time"]
            time.sleep(1.3)
            s = r.state()
            check(f"{how}한 동안 초마다 줄어듦", s["float"]["time"] < a, f"{a} → {s['float']['time']}")
            back()
            s = r.until(lambda s: not s["float"]["on"])
            time.sleep(0.2)
            check(f"{how} 뒤 메인 창을 다시 열면 사라짐", not s["float"]["on"] and not r.float_windows())
        r.cmd("hide")
        s = r.until(lambda s: s["float"]["on"])
        s = r.cmd("float")
        check("저절로 뜬 것을 끄면(트레이) 꺼진 채로", not s["float"]["on"] and s["float"]["auto"])
        r.cmd("show")
        r.cmd("hide")
        s = r.until(lambda s: s["float"]["on"])
        check("다음에 닫으면 다시 뜸", s["float"]["on"])
        r.quit()
        r = App(exe, r.data, ["--tray"])
        check("트레이로 시작하면 저절로 뜨지 않음", not r.state()["float"]["on"])
        # 6-4: 이미 떠 있을 때 자동 실행이 또 불러도 창을 띄우지 않는다
        subprocess.run([exe, "--data", str(r.data), "--tray"], env=r.env, timeout=10)
        time.sleep(0.6)
        check("--tray로 두 번 실행해도 창이 뜨지 않음", not r.state()["visible"])
        subprocess.run([exe, "--data", str(r.data)], env=r.env, timeout=10)
        s = r.until(lambda s: s["visible"])
        check("그냥 두 번 실행하면 창이 앞으로(P-13)", s["visible"])
    finally:
        if r.p.poll() is None:
            r.close()

    # ---------- 6-2 ----------
    r = App(exe)
    try:
        s = r.key(":")
        check("': → 팔레트, 입력 칸에 포커스", s["palette"] and s["typing"] and "명령어" in s["focus"], s["focus"])
        check("명령 7개가 보임", len(s["palette"]["rows"]) == 7, [x["usage"] for x in s["palette"]["rows"]])
        s = r.text("t")
        check("치면 목록이 줄어듦", [x["usage"] for x in s["palette"]["rows"]] == [":timer 분"])
        s = r.key("Tab")
        check("Tab → 채우기", s["palette"]["input"] == ":timer ", s["palette"]["input"])
        s = r.text("5")
        s = r.key("Enter")
        check(":timer 5 → 이번 집중만 5분, 팔레트 닫힘(AC-22)", s["palette"] is None and s["time"] == "05:00" and not s["typing"], s["note"])
        check("닫으면 포커스가 기본 자리로", s["focus"].startswith("시작"), s["focus"])
        def run(line):
            r.key(":")
            r.text(line)
            return r.key("Enter")
        s = run("start")
        check(":start → 진행", s["status"] == "running")
        s = run("timer 10")
        check("진행 중 :timer 10 → 다음 집중부터", s["time"].startswith("0") and s["note"].startswith("다음 집중만 10분"), s["note"])
        s = run("stop")
        check(":stop → 일시정지(버리지 않음)", s["status"] == "paused" and s["time"] != "05:00", s["time"])
        s = run("reset")
        check(":reset → 확인 질문, 포커스는 계속하기(P-03)", s["confirm"] and s["focus"].startswith("계속하기"), s["focus"])
        s = r.key("Enter")
        check("Enter → 버리지 않음", s["confirm"] == "" and s["status"] == "paused")
        s = run("add report")
        check(":add → 할 일", [t["title"] for t in s["tasks"]] == ["report"])
        s = run("nope")
        check("모르는 명령 → 팔레트 안에 까닭", s["palette"] and "모르는 명령" in s["palette"]["error"], s["palette"] and s["palette"]["error"])
        s = r.key("Esc")
        check("Esc → 닫기", s["palette"] is None and not s["typing"], s["focus"])
        s = r.key(":")
        s = r.key("↑", "Enter", wait=0.2)
        r.p.wait(8)
        check("↑로 고른 :quit → 종료, 일시정지로 저장", r.p.returncode == 0)
        db = sqlite3.connect(r.data / "takt.db")
        check("저장된 상태", db.execute("SELECT status FROM timer_state").fetchone()[0] == "paused")
        db.close()
    finally:
        if r.p.poll() is None:
            r.close()

    # ---------- 6-3, 6-4: 설정 화면을 키로만 ----------
    r = App(exe, key=testkey)
    try:
        s = r.key(",")
        check("설정: 자동 실행 기본 꺼짐", s["autostart"] is False, s["autostart"])

        def tab_to(prefix, n=60):
            for _ in range(n):
                s = r.key("Tab", wait=0.04)
                if s["focus"].startswith(prefix):
                    return s
            raise RuntimeError("포커스를 못 찾음: " + prefix)
        tab_to("Windows에 로그인하면")
        s = r.key("Enter")
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, testkey + r"\Run") as k:
                v = winreg.QueryValueEx(k, kt.sl.APP_ID)[0]
        except OSError:
            v = ""
        check("켜면 (시험용) Run 키에 한 줄", s["autostart"] and v.lower() == f'"{os.path.abspath(exe)}" --tray'.lower(), v)
        s = r.key("Enter")
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, testkey + r"\Run") as k:
            left = winreg.QueryInfoKey(k)[1]
        check("끄면 지워짐", s["autostart"] is False and left == 0, left)
        page0 = s["colors"]["page"]
        tab_to("색 견본")          # 견본 줄: 좌우로 고르고 Enter(파랑은 셋째)
        s = r.key("→", "→", "Enter")
        check("색 견본 → 집중 배경이 바로 바뀜", s["colors"]["page"] == "#2f5f96" and s["colors"]["custom"][0] == "#2f5f96", s["colors"])
        tab_to("입력 칸: 집중 색 값")
        for _ in range(7):
            kt.post_key(r.hwnd, "End")
            u32.PostMessageW(r.hwnd, 0x100, 0x08, 1 | (14 << 16))
            u32.PostMessageW(r.hwnd, 0x102, 0x08, 1 | (14 << 16))
            u32.PostMessageW(r.hwnd, 0x101, 0x08, (1 | (14 << 16) | (3 << 30)) & 0xFFFFFFFF)
            time.sleep(0.03)
        s = r.text("ffff00")
        s = r.key("Enter")
        check("아주 밝은 색 → 값은 그대로 저장, 어둡게 그림", s["colors"]["custom"][0] == "#ffff00" and s["colors"]["page"] not in ("#ffff00", page0), s["colors"]["page"])
        s = r.key("Esc")
        check("색 값 칸에서 Esc → 나가기만(할 일이 생기지 않음)", not s["typing"] and s["page"] == 2 and not s["tasks"], s["focus"])
        tab_to("모든 색을 기본으로")
        s = r.key("Enter")
        check("모든 색을 기본으로", s["colors"]["page"] == page0 and not any(s["colors"]["custom"]), s["colors"]["page"])
        r.quit()
    finally:
        if r.p.poll() is None:
            r.close()
        delete_tree(testkey)

    watch.stop = True
    time.sleep(0.05)
    stole = [h for _, h in watch.seen if h in floats]
    check("플로팅 창이 한 번도 맨 앞(포커스)이 되지 않음", floats and not stole, f"플로팅 창 {len(floats)}개, 맨 앞 창 변화 {len(watch.seen)}번")
    try:
        winreg.OpenKey(winreg.HKEY_CURRENT_USER, testkey)
        gone = False
    except OSError:
        gone = True
    check("시험용 레지스트리 키 지움", gone)
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Run") as k:
        names = [winreg.EnumValue(k, i)[0] for i in range(winreg.QueryInfoKey(k)[1])]
    check("진짜 자동 실행 목록에 앱이 없음", kt.sl.APP_ID not in names)

    Path(out).parent.mkdir(parents=True, exist_ok=True)
    Path(out).write_text(json.dumps({"exe": exe, "when": time.strftime("%Y-%m-%d %H:%M:%S"), "results": results}, ensure_ascii=False, indent=1), encoding="utf-8")
    bad = [x for x in results if not x["ok"]]
    print(f"{len(results) - len(bad)}/{len(results)} 통과")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
