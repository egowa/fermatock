"""7단계 실제 앱 시험: 앱 정보 화면과 포커스, 설치·제거 프로그램이 부르는 인자, 추가 단추 색, 강제 종료 뒤 복원.
test_keyboard.py·test_floating.py와 같은 방법(앱 창에만 메시지, 임시 데이터 폴더, 시험용 레지스트리 키, 띄운 앱만 끝냄).

    py -3 tools/test_about_recovery.py <fermatock.exe> <결과.json>
"""
import json, os, sqlite3, subprocess, sys, time, winreg
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from test_floating import App, delete_tree  # noqa: E402
from test_motion import grab  # noqa: E402
import test_mouse as ut  # noqa: E402
from winproc import APP_ID, APP_NAME  # noqa: E402

KEY = r"Software\TaktTest-about"


def main():
    exe, dest = sys.argv[1:3]
    r = []

    def check(name, ok, detail=""):
        r.append({"name": name, "ok": bool(ok), "detail": str(detail)})
        print("통과" if ok else "실패", name, detail)

    def takt(a, *args):
        t = time.time()
        code = subprocess.run([exe, "--data", str(a.data), *args], env=a.env, timeout=30).returncode
        return code, round(time.time() - t, 2)

    a = App(exe, extra=["--demo", "--theme", "light"], key=KEY)
    try:
        # ---- 앱 정보 ----
        s = a.cmd("about")
        check("정보 화면이 열리고 포커스가 그 안에(트레이 메뉴와 같은 명령)", s["page"] == 3 and s["focus"].startswith("할 일 화면으로"), s["focus"])
        s = a.key("Esc", wait=0.5)
        check("Esc → 할 일 화면, 포커스는 시작 단추", s["page"] == 0 and s["focus"].startswith("시작"), s["focus"])
        a.key("?", wait=0.4)
        s = a.cmd("about")
        check("키 도움말을 보던 중이어도 정보 화면으로", s["page"] == 3 and not s["help"])
        a.key("Esc", ",", wait=0.4)
        for _ in range(80):
            if a.key("Tab", wait=0.03)["focus"] == f"{APP_NAME} 정보":
                break
        s = a.key("Enter", wait=0.5)
        check("설정 맨 아래 '정보' 단추로도 열림(키보드)", s["page"] == 3 and s["focus"].startswith("할 일 화면으로"), s["focus"])
        a.key("Esc", wait=0.4)
        a.cmd("hide")
        s = a.cmd("about")
        check("창이 숨어 있어도 창을 열고 정보 화면", s["visible"] and s["page"] == 3)
        a.key("Esc", wait=0.5)

        # ---- 추가 단추(라이트, 집중): 초록 위에 턱(28% 검정), 그 위에 10% 흰색 ----
        img = grab(a.hwnd).convert("RGB")
        e = [x for x in elements(a) if x["name"] == "추가" and x["type"].endswith("Button")][0]
        rc = ut.wt.RECT()
        ut.ctypes.windll.dwmapi.DwmGetWindowAttribute(a.hwnd, 9, ut.ctypes.byref(rc), 16)
        px = img.getpixel((e["x"] - rc.left + 14, e["y"] - rc.top + e["h"] // 3))
        want = tuple(round(c + (255 - c) * 26 / 255) for c in (v * (255 - 0x47) / 255 for v in (0x2F, 0x6B, 0x5B)))
        check("추가 단추 바탕이 새 색", all(abs(p - w) <= 3 for p, w in zip(px, want)), f"{px} / 기대 {want}")

        # ---- 설치·제거 인자 ----
        with winreg.CreateKey(winreg.HKEY_CURRENT_USER, KEY + r"\Run") as k:
            winreg.SetValueEx(k, APP_ID, 0, winreg.REG_SZ, r'"D:\other\fermatock.exe" --tray')
            code, _ = takt(a, "--forget-autostart")
            other = winreg.QueryValueEx(k, APP_ID)[0]
            check("--forget-autostart: 다른 위치의 등록은 그대로", code == 0 and "other" in other)
            winreg.SetValueEx(k, APP_ID, 0, winreg.REG_SZ, f'"{Path(exe).resolve()}" --tray')
            code, _ = takt(a, "--forget-autostart")
            try:
                winreg.QueryValueEx(k, APP_ID)
                left = True
            except OSError:
                left = False
            check("--forget-autostart: 이 실행 파일의 등록을 지움", code == 0 and not left)
        a.key("Space")
        time.sleep(1.2)
        code, secs = takt(a, "--quit-wait")
        st = db(a, "SELECT status, remaining_ms FROM timer_state")[0]
        check("--quit-wait: 진행 중인 앱이 일시정지로 저장하고 끝날 때까지 기다림", code == 0 and a.p.poll() == 0 and st[0] == "paused", f"{secs}초 {st}")
        code, secs = takt(a, "--quit-wait")
        check("--quit-wait: 떠 있지 않으면 바로 끝", code == 0 and secs < 1, f"{secs}초")
        empty = a.data / "none"
        subprocess.run([exe, "--data", str(empty), "--quit-wait"], timeout=20)
        check("설치용 인자는 데이터 폴더를 만들지 않음", not empty.exists())
    finally:
        a.p.poll() is None and a.close()
        delete_tree(KEY)

    # ---- 강제 종료(AC-11): 진행 중 죽인 뒤 다시 켜기 ----
    b = App(exe, extra=["--demo"])
    n = len(db(b, "SELECT id FROM focus_records"))
    b.key("Space", wait=0)
    t0 = time.time()
    time.sleep(33)  # 30초마다 적는 checkpoint가 한 번은 지나게
    before = 1_500_000 - (time.time() - t0) * 1000
    b.p.kill()
    b.p.wait()
    time.sleep(3)
    b2 = App(exe, data=b.data)
    s = b2.state()
    lost = s["remaining_ms"] - before
    check("강제 종료 → 일시정지로 복원, 꺼진 시간은 빼지 않고 잃은 진행분 30초 이하", s["status"] == "paused" and -300 <= lost <= 30_500, f"되돌아간 진행 {lost / 1000:.1f}초")
    check("강제 종료 → 할 일·기록 그대로, 파일 정상", s["tasks"] and len(db(b2, "SELECT id FROM focus_records")) == n and db(b2, "PRAGMA integrity_check")[0][0] == "ok", s["notice"])
    b2.quit()
    ok = all(x["ok"] for x in r)
    print("전체:", "통과" if ok else "실패", f"{sum(x['ok'] for x in r)}/{len(r)}")
    Path(dest).write_text(json.dumps({"passed": ok, "checks": r}, ensure_ascii=False, indent=1), encoding="utf-8")


def elements(a):
    out = subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(ut.HERE / "uia-dump.ps1"), "-Hwnd", str(a.hwnd)], capture_output=True, timeout=30)
    return json.loads(out.stdout.decode("utf-8", "replace"))


def db(a, sql):
    con = sqlite3.connect(f"file:{(a.data / 'takt.db').as_posix()}?mode=ro", uri=True)
    try:
        return con.execute(sql).fetchall()
    finally:
        con.close()


if __name__ == "__main__":
    main()
