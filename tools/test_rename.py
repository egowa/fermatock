"""앱 이름이 바뀔 때 기록이 이어지는지 실제 실행 파일로 본다(docs/14-rename.md). 각각 약 1분이고 함께 돌려도 된다.

    py -3 tools/test_rename.py <옛 이름의 실행 파일> <새 실행 파일> <결과.json>                                      # 앱
    py -3 tools/test_rename.py <옛 이름의 실행 파일> <새 실행 파일> <결과.json> <ISCC.exe> <옛 설치 스크립트.iss>    # 설치판

- 두 앱을 --data 없이 띄우되 APPDATA를 임시 폴더로 바꾼다. 사용자의 실제 데이터 폴더와 떠 있는 앱은 이름이 달라(단일 실행
  이름은 저장 파일 경로에서 나온다) 서로 만나지 않는다. 자동 실행은 시험용 레지스트리 키에만 쓴다.
- 설치판 시험은 옛 설치판 위에 새 설치판을 덮는다(별도 앱 ID와 이름, 끝나면 제거).
- 새 버전 확인은 켠 뒤 3분에 하므로 그 전에 끝난다.
"""
import ctypes, hashlib, json, os, shutil, sqlite3, subprocess, sys, tempfile, time, uuid, winreg
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import winproc as wp  # noqa: E402
from test_install import SILENT, UNINST, reg, until  # noqa: E402
from test_system import instance_pipe  # noqa: E402

OLD_ID = wp.env("APP_OLD_IDS").split(",")[0]
KEY = rf"Software\TaktTest-rename-{os.getpid()}"
HKCU = winreg.HKEY_CURRENT_USER
DB = "takt.db"
wp.u32.SendMessageTimeoutW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_size_t, ctypes.c_size_t, ctypes.c_uint, ctypes.c_uint, ctypes.c_void_p]


class Fake:
    """가짜 APPDATA 하나와 거기서 띄운 앱들."""

    def __init__(self, root, name):
        self.home = root / name
        self.home.mkdir()
        self.old, self.new = self.home / OLD_ID, self.home / wp.APP_ID
        self.started = []
        self.env = dict(os.environ, APPDATA=str(self.home), TAKT_AUTOSTART_KEY=KEY, TAKT_SILENT="1", TAKT_PROBE_POLL="1", TAKT_LANG="ko")

    def start(self, exe, *args):
        probe = self.home / f"probe{len(self.started)}.json"
        p = subprocess.Popen([str(exe), *args], env=dict(self.env, TAKT_PROBE=str(probe)))
        p.probe = lambda cond=lambda d: d["startup_ms"] > 0, secs=20: until(lambda: (lambda d: d if cond(d) else None)(json.loads(probe.read_text(encoding="utf-8"))), secs)
        self.started.append(p)
        return p

    def cmd(self, exe, c):
        subprocess.run([str(exe), "--cmd", c], env=self.env, timeout=30)

    def quit(self, exe):
        return subprocess.run([str(exe), "--quit-wait"], env=self.env, timeout=40).returncode

    def stop(self):
        for p in self.started:
            if p.poll() is None:
                p.kill()
                p.wait(10)


def digest(d):
    return {str(p.relative_to(d)): hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(Path(d).rglob("*")) if p.is_file()} if Path(d).is_dir() else None


def rows(dbfile):
    """저장 파일과 -wal의 사본을 열어 읽는다(원본을 SQLite로 열지 않는다)."""
    with tempfile.TemporaryDirectory() as t:
        for s in ("", "-wal"):
            if Path(str(dbfile) + s).exists():
                shutil.copyfile(str(dbfile) + s, Path(t) / (DB + s))
        c = sqlite3.connect(Path(t) / DB)
        try:
            return {"tasks": c.execute("SELECT id, title, done, estimate FROM tasks ORDER BY id").fetchall(),
                    "records": c.execute("SELECT session_id, task_id, duration_ms, completed_at_utc FROM focus_records ORDER BY id").fetchall(),
                    "timer": c.execute("SELECT mode, status, remaining_ms, cycle_count FROM timer_state").fetchone()}
        finally:
            c.close()


def error_text(p, secs=30):
    """앱이 띄운 오류 상자의 글자. 읽고 나서 닫는다."""
    box = until(lambda: next((w for w in wp.windows([p.pid]) if w["class"] == "#32770"), None), secs)
    if not box:
        return None
    text = ctypes.create_unicode_buffer(2000)
    label = wp.u32.GetDlgItem(ctypes.c_void_p(box["hwnd"]), 0xFFFF)
    wp.u32.GetWindowTextW(label, text, 2000)
    wp.close_window(box["hwnd"])
    p.wait(10)
    return box["title"] + ": " + text.value


def main():
    old_exe, new_exe, dest = (Path(a).resolve() for a in sys.argv[1:4])
    root = Path(tempfile.mkdtemp(prefix="takt-rename-"))
    r, fakes = {"steps": []}, []

    def step(name, ok, **info):
        r["steps"].append({"name": name, "ok": bool(ok), **info})
        print("통과" if ok else "실패", name, json.dumps(info, ensure_ascii=False, default=str) if info else "", flush=True)

    def fake(name, crash=False):
        """옛 앱을 실제로 띄워 만든 기록. crash면 진행 중에 강제로 끝내 -wal을 남긴다."""
        f = Fake(root, name)
        fakes.append(f)
        p = f.start(old_exe, "--demo")
        p.probe()
        if crash:
            f.cmd(old_exe, "toggle")
            p.probe(lambda d: d["status"] == "running")
            time.sleep(0.5)
            p.kill()
            p.wait(10)
        else:
            f.quit(old_exe)
        return f

    def run_value(name):
        return reg(HKCU, KEY + r"\Run", name)

    try:
        if len(sys.argv) > 5:
            return installs(step, fake, old_exe, new_exe, Path(sys.argv[4]), Path(sys.argv[5]).resolve(), root)

        # ---- 옛 앱이 켜진 채로 새 앱을 켠다. 자동 실행도 켜져 있었다 ----
        f = fake("running")
        with winreg.CreateKey(HKCU, KEY + r"\Run") as k:
            winreg.SetValueEx(k, OLD_ID, 0, winreg.REG_SZ, f'"{old_exe}" --tray')
        was = f.start(old_exe)
        was.probe()
        f.cmd(old_exe, "toggle")
        was.probe(lambda d: d["status"] == "running")
        now = f.start(new_exe)
        d = now.probe()
        step("옛 앱이 켜져 있으면 끝내고 이어받음", d and was.poll() == 0 and len(d["tasks"]) == 4 and d["status"] == "paused" and "이어받았습니다" in d["notice"],
             status=d and d["status"], notice=d and d["notice"])
        a, b = rows(f.old / DB), rows(f.new / DB)
        step("할 일, 기록, 타이머가 같음", a == b and len(a["records"]) == 7 and a["timer"][1] == "paused", timer=a["timer"])
        step("자동 실행은 새 앱으로 옮겨짐", run_value(OLD_ID) is None and run_value(wp.APP_ID) == f'"{new_exe}" --tray', value=run_value(wp.APP_ID))

        # ---- 새 앱이 켜져 있을 때 옛 앱을 켠다 ----
        before = digest(f.old)
        now_hidden = f.cmd(new_exe, "hide") or now.probe(lambda d: not d["visible"])
        again = f.start(old_exe)
        ended = until(lambda: again.poll() is not None, 10)
        shown = now.probe(lambda d: d["visible"])
        step("새 앱이 켜져 있으면 옛 앱은 켜지지 않고 새 창이 나옴", now_hidden and ended and shown and now.poll() is None and digest(f.old) == before)

        # ---- 새 앱에서 이어 쓰고 다시 켠다 ----
        f.cmd(new_exe, "toggle")
        now.probe(lambda d: d["status"] == "running")
        time.sleep(1.2)
        f.quit(new_exe)
        p = f.start(new_exe)
        d = p.probe()
        step("다시 켜면 새 폴더의 것을 이어 씀(다시 복사하지 않음)", d and d["remaining_ms"] < a["timer"][2] and "이어받았습니다" not in d["notice"] and digest(f.old) == before,
             left=d and d["remaining_ms"], old_left=a["timer"][2])
        f.quit(new_exe)

        # ---- 옛 앱이 갑자기 꺼져 -wal이 남음 ----
        f = fake("crashed", crash=True)
        before, a = digest(f.old), rows(f.old / DB)
        half = f.home / f"{wp.APP_ID}.importing"
        half.mkdir()
        (half / DB).write_bytes(b"half")  # 지난번에 복사하다 꺼진 것처럼
        d = f.start(new_exe).probe()
        step("-wal까지 이어받고 원본은 한 글자도 바뀌지 않음", d and DB + "-wal" in before and len(d["tasks"]) == 4 and rows(f.new / DB)["records"] == a["records"] and digest(f.old) == before and not half.exists(),
             old_files=sorted(before), status=d and d["status"], db=a["timer"])
        f.quit(new_exe)

        # ---- 켜지 않아야 하는 경우들 ----
        f = fake("blocked")
        before = digest(f.old)
        name = instance_pipe(f.old / DB).split("\\")[-1].rsplit(".s", 1)[0]
        h = ctypes.windll.kernel32.CreateMutexW(None, False, f"Local\\{name}")  # 답하지 않는 옛 앱
        text = error_text(f.start(new_exe))
        ctypes.windll.kernel32.CloseHandle(h)
        step("옛 앱을 끝낼 수 없으면 알리고 켜지 않음", text and "끝내지 못했습니다" in text and not f.new.exists(), text=text)

        c = sqlite3.connect(f.old / DB)
        c.execute("SELECT count(*) FROM tasks").fetchone()
        text = error_text(f.start(new_exe))
        c.close()
        step("다른 프로그램이 저장 파일을 쓰고 있으면 알리고 켜지 않음", text and "쓰고 있습니다" in text and not f.new.exists(), text=text)

        before = digest(f.old)
        big = f.old / "backups" / "big.bin"
        big.write_bytes(b"")
        # 크기만 큰 구멍 난 파일이라 실제로는 자리를 쓰지 않는다(os.truncate는 0을 채워 쓰므로 안 된다)
        for c in (["sparse", "setflag", str(big)], ["file", "seteof", str(big), str(shutil.disk_usage(root).free + (1 << 30))]):
            subprocess.run(["fsutil", *c], check=True, capture_output=True)
        text = error_text(f.start(new_exe))
        big.unlink()
        step("디스크가 모자라면 복사하지 않고 알림", text and "부족합니다" in text and sorted(x.name for x in f.home.iterdir() if x.is_dir()) == [OLD_ID], text=text)

        d = f.start(new_exe).probe()
        step("문제가 풀린 뒤 다시 켜면 이어받음", d and len(d["tasks"]) == 4 and digest(f.old) == before)
        f.quit(new_exe)

        # ---- 이미 새 폴더가 있음, 자동 실행을 꺼 둠 ----
        f = fake("both")
        f.new.mkdir()
        c = sqlite3.connect(f.new / DB)  # 새 앱의 빈 저장 파일(테이블은 앱이 만든다)
        c.execute("PRAGMA user_version=0")
        c.execute("VACUUM")
        c.close()
        before = digest(f.old)
        d = f.start(new_exe).probe()
        step("새 폴더가 이미 있으면 그것을 쓰고 옛것은 그대로 둠", d and not d["tasks"] and digest(f.old) == before, notice=d and d["notice"])
        f.quit(new_exe)

        f = fake("apart")
        was = f.start(old_exe)
        was.probe()
        p = f.start(new_exe, "--data", str(f.home / "other"))
        d = p.probe()
        step("--data를 준 실행은 옛 앱과 옛 폴더를 보지 않음", d and not d["tasks"] and was.poll() is None and not f.new.exists())
        subprocess.run([str(new_exe), "--data", str(f.home / "other"), "--quit-wait"], env=f.env, timeout=40)
        f.quit(old_exe)
    except Exception as e:
        step(f"도중에 멈춤: {e!r}", False)
        raise
    finally:
        for f in fakes:
            f.stop()
        for k in (KEY + r"\Run", KEY + r"\Approved", KEY):
            try:
                winreg.DeleteKey(HKCU, k)
            except OSError:
                pass
        r["passed"] = bool(r["steps"]) and all(s["ok"] for s in r["steps"])
        print("전체:", "통과" if r["passed"] else "실패", f'{sum(s["ok"] for s in r["steps"])}/{len(r["steps"])}')
        dest.write_text(json.dumps(r, ensure_ascii=False, indent=1, default=str), encoding="utf-8")
        if r["passed"]:
            shutil.rmtree(root, ignore_errors=True)
        else:
            print("기록 폴더(실패라 남김):", root)


def installs(step, fake, old_exe, new_exe, iscc, old_iss, root):
    """옛 설치판(바탕 화면 바로 가기, 자동 실행 켬, 켜진 채) 위에 새 설치판을 덮고, 마지막에 제거한다."""
    f, guid = fake("installed"), str(uuid.uuid4()).upper()
    programs = Path(os.environ["LOCALAPPDATA"]) / "Programs"
    start_menu = Path(os.environ["APPDATA"]) / r"Microsoft\Windows\Start Menu\Programs"
    with winreg.OpenKey(HKCU, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders") as k:
        desktop = Path(winreg.QueryValueEx(k, "Desktop")[0])
    uninst_key = f"{UNINST}\\{{{guid}}}_is1"
    made = {}
    for tag, iss, exe, base in (("old", old_iss, old_exe, OLD_ID), ("new", HERE.parent / "installer" / "setup.iss", new_exe, wp.APP_NAME)):
        title, folder = f"{base} 이름 시험", f"{base}-renametest"
        m = made[tag] = {"dir": programs / folder, "exe": programs / folder / exe.name, "lnk": start_menu / f"{title}.lnk", "desk": desktop / f"{title}.lnk", "title": title}
        if any(m[x].exists() for x in ("dir", "lnk", "desk")):
            sys.exit(f"이전 시험의 흔적이 있어 멈춤: {m}")
        c = subprocess.run([str(iscc), "/Q", f"/DAppGuid={guid}", f"/DAppTitle={title}", f"/DDirName={folder}", f"/DExe={exe}", f"/DOutDir={root}", f"/DOutName=setup-{tag}", str(iss)], capture_output=True)
        m["setup"] = next(root.glob(f"setup-{tag}-*.exe"), None)
        if c.returncode:
            return step(f"설치 파일 만들기({tag})", False, err=(c.stdout + c.stderr).decode("utf-8", "replace")[-800:])
    old, new = made["old"], made["new"]
    setup = lambda m, *a: subprocess.run([str(m["setup"]), *SILENT, f"/LOG={root / (m['setup'].stem + '.log')}", *a], env=f.env, timeout=120).returncode
    try:
        code = setup(old, "/TASKS=desktopicon")
        step("옛 설치판 설치(바탕 화면 바로 가기 포함)", code == 0 and old["exe"].is_file() and old["lnk"].is_file() and old["desk"].is_file())
        with winreg.CreateKey(HKCU, KEY + r"\Run") as k:
            winreg.SetValueEx(k, OLD_ID, 0, winreg.REG_SZ, f'"{old["exe"]}" --tray')
        was = f.start(old["exe"])
        was.probe()
        (old["dir"] / "내 메모.txt").write_text("사용자가 넣은 파일", encoding="utf-8")

        code = setup(new)
        step("그 위에 새 설치판 설치 → 켜져 있던 옛 앱을 끝냄", code == 0 and was.poll() == 0 and new["exe"].is_file(), code=code)
        step("옛 프로그램 파일과 바로 가기가 남지 않음(사용자가 넣은 파일은 둠)", [x.name for x in old["dir"].iterdir()] == ["내 메모.txt"] and not old["lnk"].exists() and not old["desk"].exists(),
             left=[x.name for x in old["dir"].iterdir()])
        step("시작 메뉴와 바탕 화면에 새 이름", new["lnk"].is_file() and new["desk"].is_file())
        step("설치된 앱 목록에는 새 이름 하나", reg(HKCU, uninst_key, "DisplayName") == new["title"] and Path(reg(HKCU, uninst_key, "Inno Setup: App Path")) == new["dir"],
             shown=reg(HKCU, uninst_key, "DisplayName"))
        step("자동 실행은 한 번도 켜기 전에 새 설치판으로 옮겨짐", reg(HKCU, KEY + r"\Run", OLD_ID) is None and reg(HKCU, KEY + r"\Run", wp.APP_ID) == f'"{new["exe"]}" --tray')
        step("설치는 데이터를 만들지도 건드리지도 않음", not f.new.exists())
        before = digest(f.old)
        d = f.start(new["exe"]).probe()
        step("새 설치판을 처음 켜면 쓰던 기록이 그대로", d and len(d["tasks"]) == 4 and rows(f.new / DB)["records"] == rows(f.old / DB)["records"] and digest(f.old) == before, notice=d and d["notice"])

        code = subprocess.run([str(new["dir"] / "unins000.exe"), *SILENT], env=f.env, timeout=120).returncode
        gone = until(lambda: not new["dir"].exists())
        step("제거하면 프로그램, 바로 가기, 자동 실행이 사라지고 두 데이터 폴더는 남음",
             code == 0 and gone and not new["lnk"].exists() and not new["desk"].exists() and not reg(HKCU, uninst_key) and reg(HKCU, KEY + r"\Run", wp.APP_ID) is None
             and digest(f.old) == before and len(rows(f.new / DB)["records"]) == 7)
    finally:
        f.stop()
        for m in (new, old):
            if (m["dir"] / "unins000.exe").exists():
                subprocess.run([str(m["dir"] / "unins000.exe"), *SILENT], env=f.env, timeout=120)
        memo = old["dir"] / "내 메모.txt"
        if memo.exists():
            memo.unlink()
            old["dir"].rmdir()


if __name__ == "__main__":
    main()
