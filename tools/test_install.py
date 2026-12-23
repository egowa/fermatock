"""설치 → 실행 → 그 위에 다시 설치 → 제거 시험(7-1). 사용자의 실제 설치·데이터·자동 실행과 섞이지 않는다.

- 별도 앱 ID, 앱 이름 "<앱 이름> 시험", 별도 설치 폴더(%LOCALAPPDATA%\\Programs\\<앱 이름>-installtest), 임시 데이터 폴더, 시험용 자동 실행 키.
- 끝나면 이 시험이 만든 것만 지운다(임시 폴더, 시험용 레지스트리 키). 관리자 권한은 쓰지 않는다.

    py -3 tools/test_install.py <ISCC.exe> <fermatock.exe> <결과.json>
"""
import ctypes, hashlib, json, os, shutil, sqlite3, subprocess, sys, tempfile, time, uuid, winreg
from pathlib import Path

APP = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(APP / "tools"))
from winproc import APP_ID, APP_NAME, LANGS, snapshot  # noqa: E402

TITLE, DIRNAME, KEY = f"{APP_NAME} 시험", f"{APP_NAME}-installtest", r"Software\TaktTest-installtest"
UNINST = r"Software\Microsoft\Windows\CurrentVersion\Uninstall"
RUN = r"Software\Microsoft\Windows\CurrentVersion\Run"
SILENT = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
sha = lambda p: hashlib.sha256(Path(p).read_bytes()).hexdigest()


def reg(root, key, name=None):
    try:
        with winreg.OpenKey(root, key) as k:
            return True if name is None else winreg.QueryValueEx(k, name)[0]
    except OSError:
        return None


def tree(d):
    d = Path(d)
    return {str(p.relative_to(d)): (p.stat().st_size, p.stat().st_mtime_ns) for p in d.rglob("*") if p.is_file()} if d.is_dir() else None


def until(f, secs=20):
    end = time.time() + secs
    while time.time() < end:
        try:
            v = f()
        except Exception:
            v = None
        if v:
            return v
        time.sleep(0.1)
    return None


def main():
    iscc, exe, dest = sys.argv[1:4]
    tmp = Path(tempfile.mkdtemp(prefix="takt-inst-"))
    data, guid = tmp / "data", str(uuid.uuid4()).upper()
    target = Path(os.environ["LOCALAPPDATA"]) / "Programs" / DIRNAME
    lnk = Path(os.environ["APPDATA"]) / r"Microsoft\Windows\Start Menu\Programs" / f"{TITLE}.lnk"
    if target.exists() or lnk.exists():
        sys.exit(f"이전 시험의 흔적이 있어 멈춤: {target} / {lnk}")
    real = {"data": Path(os.environ["APPDATA"]) / APP_ID, "run": reg(winreg.HKEY_CURRENT_USER, RUN, APP_ID)}
    real_before, real_pids = tree(real["data"]), user_apps()
    env = dict(os.environ, TAKT_AUTOSTART_KEY=KEY, TAKT_SILENT="1", TAKT_PROBE=str(tmp / "probe.json"))
    r = {"steps": [], "elevated": bool(ctypes.windll.shell32.IsUserAnAdmin())}

    def step(name, ok, **info):
        r["steps"].append({"name": name, "ok": bool(ok), **info})
        print("통과" if ok else "실패", name, json.dumps(info, ensure_ascii=False) if info else "")

    def setup(tag):
        t = time.time()
        p = subprocess.run([str(inst), *SILENT, f"/LOG={tmp / (tag + '.log')}"], env=env, timeout=120)
        return p.returncode, round(time.time() - t, 1)

    def takt(*a):
        return subprocess.run([str(target / "fermatock.exe"), "--data", str(data), *a], env=env, timeout=30).returncode

    probe = lambda: json.loads((tmp / "probe.json").read_text(encoding="utf-8"))
    state = lambda: sqlite3.connect(f"file:{(data / 'takt.db').as_posix()}?mode=ro", uri=True).execute("SELECT status, remaining_ms FROM timer_state").fetchone()
    uninst_key = f"{UNINST}\\{{{guid}}}_is1"
    try:
        c = subprocess.run([iscc, "/Q", f"/DAppGuid={guid}", f"/DAppTitle={TITLE}", f"/DDirName={DIRNAME}", f"/DExe={Path(exe).resolve()}",
                            f"/DOutDir={tmp}", "/DOutName=test-setup", f"/DExtraArgs=--data {data}", str(APP / "installer" / "setup.iss")], capture_output=True)
        inst = next(tmp.glob("test-setup-*.exe"), None)
        step("시험용 설치 파일 만들기", c.returncode == 0 and inst, mib=inst and round(inst.stat().st_size / 1048576, 1),
             err=(c.stdout + c.stderr).decode("utf-8", "replace")[-800:] if c.returncode else None)
        if c.returncode:
            return
        code, s = setup("install")
        files = sorted(p.name for p in target.iterdir())
        step("설치(관리자 권한 없이)", code == 0 and sha(target / "fermatock.exe") == sha(exe) and {*(f"guide.{l}.html" for l in LANGS), "licenses.txt"} <= set(files), code=code, secs=s, files=files)
        step("시작 메뉴에 등록", lnk.is_file())
        step("설정의 설치된 앱에 등록(이 계정에만)", reg(winreg.HKEY_CURRENT_USER, uninst_key, "DisplayName") == TITLE and not reg(winreg.HKEY_LOCAL_MACHINE, uninst_key),
             version=reg(winreg.HKEY_CURRENT_USER, uninst_key, "DisplayVersion"))
        step("설치만으로는 데이터 폴더도 자동 실행도 만들지 않음", not data.exists() and reg(winreg.HKEY_CURRENT_USER, KEY + r"\Run", APP_ID) is None)

        old = os.environ.copy()
        os.environ.update(env)
        os.startfile(lnk)
        os.environ.clear()
        os.environ.update(old)
        p = until(lambda: (lambda x: x if x["startup_ms"] > 0 else None)(probe()))
        step("시작 메뉴 바로 가기로 실행 → 집중 25:00 준비(AC-01 화면)", p and p["status"] == "ready" and p["time"] == "25:00" and (data / "takt.db").is_file())
        takt("--cmd", "toggle")
        step("시작 → 진행 중", until(lambda: state()[0] == "running"))
        with winreg.CreateKey(winreg.HKEY_CURRENT_USER, KEY + r"\Run") as k:  # 설정에서 자동 실행을 켠 상태(같은 값은 stage6 시험이 확인)
            winreg.SetValueEx(k, APP_ID, 0, winreg.REG_SZ, f'"{target / "fermatock.exe"}" --tray')

        time.sleep(1.5)
        pid = p and p["pid"]
        code, s = setup("upgrade")
        st = state()
        step("진행 중에 다시 설치 → 세션을 일시정지로 저장하고 바꿔 설치", code == 0 and st[0] == "paused" and 0 < st[1] < 1_500_000 and not alive(pid), code=code, secs=s, db=st)
        step("다시 설치해도 자동 실행 설정은 그대로", reg(winreg.HKEY_CURRENT_USER, KEY + r"\Run", APP_ID))
        (tmp / "probe.json").unlink()
        subprocess.Popen([str(target / "fermatock.exe"), "--data", str(data)], env=env)
        p = until(lambda: (lambda x: x if x["startup_ms"] > 0 else None)(probe()))
        step("새로 설치한 것으로 실행 → 같은 남은 시간의 일시정지 세션", p and p["status"] == "paused" and abs(p["remaining_ms"] - st[1]) < 5)
        takt("--cmd", "toggle")
        until(lambda: state()[0] == "running")
        before = tree(data)

        un = target / "unins000.exe"
        t = time.time()
        code = subprocess.run([str(un), *SILENT], env=env, timeout=120).returncode
        gone = until(lambda: not target.exists())
        st = state()
        step("진행 중에 제거 → 저장하고 끝낸 뒤 프로그램 폴더가 사라짐", code == 0 and gone and not alive(p["pid"]) and st[0] == "paused", secs=round(time.time() - t, 1), db=st,
             left=None if gone else sorted(x.name for x in target.iterdir()))
        step("시작 메뉴·설치된 앱 목록에서 사라짐", not lnk.exists() and not reg(winreg.HKEY_CURRENT_USER, uninst_key))
        step("자동 실행 등록도 정리됨", reg(winreg.HKEY_CURRENT_USER, KEY + r"\Run", APP_ID) is None)
        integ = sqlite3.connect(f"file:{(data / 'takt.db').as_posix()}?mode=ro", uri=True).execute("PRAGMA integrity_check").fetchone()[0]
        step("할 일·기록 파일은 그대로 남음", integ == "ok" and before and set(tree(data)) >= {k for k in before if not k.endswith(("-wal", "-shm"))}, files=sorted(tree(data)))

        # 끝나지 않는 앱: 단일 실행 표식만 쥐고 명령에 답하지 않는 것(이 스크립트)을 앞에 두고 설치해 본다
        sys.path.insert(0, str(APP / "tools"))
        from test_system import instance_pipe
        name = instance_pipe(data / "takt.db").split("\\")[-1].rsplit(".s", 1)[0]
        h = ctypes.windll.kernel32.CreateMutexW(None, False, f"Local\\{name}")
        code, s = setup("stuck")
        step("앱을 끝낼 수 없으면 아무것도 바꾸지 않고 멈춤", code != 0 and not target.exists(), code=code, secs=s)
        ctypes.windll.kernel32.CloseHandle(h)
    finally:
        if (target / "unins000.exe").exists():
            takt("--quit-wait")
            subprocess.run([str(target / "unins000.exe"), *SILENT], env=env, timeout=120)
            until(lambda: not target.exists())
        for k in (KEY + r"\Run", KEY + r"\Approved", KEY):
            try:
                winreg.DeleteKey(winreg.HKEY_CURRENT_USER, k)
            except OSError:
                pass
        # 쓰던 앱의 타이머가 돌고 있으면 그 앱이 30초마다 저장한다. 그 앱이 앞뒤로 그대로 떠 있을 때만 저장 파일의 변화를 봐준다.
        after, before = tree(real["data"]) or {}, real_before or {}
        changed = sorted(k for k in after.keys() | before.keys() if after.get(k) != before.get(k))
        own = bool(real_pids) and user_apps() == real_pids and set(changed) <= {"takt.db", "takt.db-wal", "takt.db-shm"}
        step("사용자의 실제 데이터 폴더와 자동 실행 값은 그대로", (not changed or own) and reg(winreg.HKEY_CURRENT_USER, RUN, APP_ID) == real["run"],
             **({"쓰던 앱이 저장한 파일": changed} if changed and own else {"changed": changed} if changed else {}))
        r["passed"] = all(s["ok"] for s in r["steps"])
        print("전체:", "통과" if r["passed"] else "실패", f'{sum(s["ok"] for s in r["steps"])}/{len(r["steps"])}')
        Path(dest).write_text(json.dumps(r, ensure_ascii=False, indent=1), encoding="utf-8")
        if r["passed"]:
            shutil.rmtree(tmp, ignore_errors=True)
        else:
            print("기록 폴더(실패라 남김):", tmp)


def user_apps():
    """지금 떠 있는 앱의 PID. 시험을 시작할 때와 끝날 때만 부르므로 시험이 띄운 것은 들어가지 않는다."""
    return sorted(p for p, (_, exe) in snapshot().items() if exe.lower() == "fermatock.exe")


def alive(pid):
    h = ctypes.windll.kernel32.OpenProcess(0x100000, False, pid)
    if not h:
        return False
    w = ctypes.windll.kernel32.WaitForSingleObject(h, 0)
    ctypes.windll.kernel32.CloseHandle(h)
    return w != 0


if __name__ == "__main__":
    main()
