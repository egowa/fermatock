"""8시간 연속 실행 시험(7-4). 실제 fermatock.exe(release 사본)를 별도 데이터 폴더에서 둘 띄워 두고 1분마다 상태를 적는다.

- window: 메인 창을 띄운 채 집중 1분·휴식 1분을 자동으로 계속(완료를 많이 겪게). 창은 화면 오른쪽 아래, 맨 뒤.
- tray:   창 없이 트레이로만, 기본 25분·5분 자동 시작.

소리는 내지 않는다(TAKT_SILENT). 사용자의 실제 데이터·설정·자동 실행은 건드리지 않는다. 도중에 PC가 절전하면 앱은 일시정지하고
(D-04), 이 도구가 그 사실을 적은 뒤 다시 시작시킨다. 절전했거나 누가 시험용 창을 눌러 멈췄으면(자동 시작이라 저절로는 "준비"가 되지 않는다)
연속 실행이 아니므로 "통과"라고 하지 않는다. 밤에 돌리기: tools\\soak-night.cmd

    py -3 tools/soak.py start  <fermatock.exe> <폴더> [시간=8]   # 시험을 돌린다(끝날 때까지 돌아오지 않음)
    py -3 tools/soak.py report <폴더>                       # 지금까지의 결과(진행 중에도 됨). 끝났고 모두 맞으면 "통과"
    py -3 tools/soak.py stop   <폴더>                       # 도중에 끝내기(이 도구가 띄운 앱만)
"""
import ctypes, json, os, shutil, sqlite3, subprocess, sys, time
from ctypes import wintypes as wt
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import winproc as sl  # noqa: E402

try:
    sys.stdout.reconfigure(encoding="utf-8")
except Exception:
    pass
k32, u32 = sl.k32, sl.u32
k32.GetTickCount64.restype = ctypes.c_uint64
APPS = {"window": {"focus": 1, "short": 1, "long": 1, "args": []}, "tray": {"focus": 25, "short": 5, "long": 15, "args": ["--tray"]}}
EVERY = 60


def awake_ms():
    t = ctypes.c_uint64()
    k32.QueryUnbiasedInterruptTime(ctypes.byref(t))
    return t.value // 10_000


def handles(pid):
    h = k32.OpenProcess(0x1000, False, pid)
    n = wt.DWORD()
    k32.GetProcessHandleCount(h, ctypes.byref(n))
    gdi, user = u32.GetGuiResources(h, 0), u32.GetGuiResources(h, 1)
    k32.CloseHandle(h)
    return n.value, gdi, user


def ro(db):
    return sqlite3.connect(f"file:{db.as_posix()}?mode=ro", uri=True, timeout=5)


def env_for(d):
    return dict(os.environ, TAKT_SILENT="1", TAKT_PROBE=str(d / "probe.json"))


def start(exe, root, hours):
    root.mkdir(parents=True, exist_ok=False)
    copy = root / "fermatock.exe"
    shutil.copy2(exe, copy)
    procs = {}
    log = open(root / "soak.jsonl", "a", encoding="utf-8")

    def write(**kw):
        log.write(json.dumps({"t": time.time(), **kw}, ensure_ascii=False) + "\n")
        log.flush()

    def cmd(d, c):
        subprocess.run([str(copy), "--data", str(d), "--cmd", c], timeout=20)

    for n, a in APPS.items():
        d = root / n
        d.mkdir()
        subprocess.Popen([str(copy), "--data", str(d), "--tray"], env=env_for(d))  # 저장 파일을 먼저 만든다
        time.sleep(2)
        cmd(d, "quit")
        time.sleep(1)
        con = sqlite3.connect(d / "takt.db")
        rows = setting_rows(a)
        con.executemany("INSERT OR REPLACE INTO settings(key, value) VALUES(?, ?)", rows.items())
        con.execute("UPDATE timer_state SET target_ms = ?, remaining_ms = ?", (a["focus"] * 60_000,) * 2)
        con.commit()
        con.close()
        write(ev="settings", app=n, set=rows)
        p = subprocess.Popen([str(copy), "--data", str(d), *a["args"]], env=env_for(d))
        procs[n] = p
        time.sleep(1.5)
        ws = [w for w in sl.windows([p.pid]) if sl.APP_NAME in w["title"]]
        if ws:
            sl.park(ws[0]["hwnd"], 0)
            u32.SetWindowPos(ws[0]["hwnd"], wt.HWND(1), 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010)  # 맨 뒤로
        cmd(d, "toggle")
    (root / "info.json").write_text(json.dumps({"exe": str(exe), "started": time.time(), "hours": hours, "soak_pid": os.getpid(),
                                                "pids": {n: p.pid for n, p in procs.items()}}, ensure_ascii=False), encoding="utf-8")
    end = time.time() + hours * 3600
    base = k32.GetTickCount64() - awake_ms()
    while time.time() < end and not (root / "stop").exists():
        slept = k32.GetTickCount64() - awake_ms() - base
        if slept > 5000:
            base += slept
            write(ev="slept", ms=slept)
        for n, p in procs.items():
            d = root / n
            if p.poll() is not None:
                write(ev="died", app=n, code=p.returncode)
                continue
            try:
                con = ro(d / "takt.db")
                recs = con.execute("SELECT COUNT(*) FROM focus_records").fetchone()[0]
                st = con.execute("SELECT mode, status FROM timer_state").fetchone()
                con.close()
                t, h = sl.tree_totals(p.pid), handles(p.pid)
                write(ev="sample", app=n, private_mb=t["private_mb"], ws_mb=t["ws_mb"], cycles=t["cycles"], handles=h[0], gdi=h[1],
                      user=h[2], records=recs, mode=st[0], status=st[1])
                if st[1] != "running":
                    write(ev="resume", app=n)
                    cmd(d, "toggle")
            except Exception as e:  # 한 번 못 읽어도 시험은 계속한다
                write(ev="read_error", app=n, error=repr(e))
        time.sleep(EVERY)
    done = time.time() >= end
    for n, p in procs.items():
        if p.poll() is None:
            cmd(root / n, "quit")
            try:
                write(ev="quit", app=n, code=p.wait(timeout=15))
            except subprocess.TimeoutExpired:
                write(ev="quit_timeout", app=n)
                p.kill()
    write(ev="end", full=done)


def setting_rows(a):
    m = 60_000
    return {"timer.focus_ms": str(a["focus"] * m), "timer.short_break_ms": str(a["short"] * m), "timer.long_break_ms": str(a["long"] * m),
            "timer.auto_start_breaks": "1", "timer.auto_start_focus": "1", "ui.close_hint_shown": "1"}


def report(root):
    info = json.loads((root / "info.json").read_text(encoding="utf-8"))
    ev = [json.loads(x) for x in (root / "soak.jsonl").read_text(encoding="utf-8").splitlines()]
    last = ev[-1]
    ended = next((e for e in ev if e["ev"] == "end"), None)
    hours = (last["t"] - info["started"]) / 3600
    out, ok = {"started": time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(info["started"])), "hours": round(hours, 2), "target_hours": info["hours"],
               "finished": bool(ended and ended["full"]), "slept": [e["ms"] for e in ev if e["ev"] == "slept"], "apps": {}}, True
    cps = sl.cycles_per_second()
    for n, a in APPS.items():
        s = [e for e in ev if e["ev"] == "sample" and e["app"] == n]
        warm = [e for e in s if e["t"] > info["started"] + min(1800, hours * 900)] or s
        con = ro(root / n / "takt.db")
        integ = con.execute("PRAGMA integrity_check").fetchone()[0]
        rec = con.execute("SELECT session_id, duration_ms, completed_at_utc FROM focus_records ORDER BY completed_at_utc").fetchall()
        con.close()
        f = a["focus"] * 60_000
        # 자동으로 이어지므로 완료 간격은 정확히 집중 + 휴식이어야 한다(네 번째 뒤는 긴 휴식). 절전·재개가 있으면 그 사이는 뺀다.
        gaps = [b[2] - c[2] for c, b in zip(rec, rec[1:])]
        want = {(a["focus"] + a["short"]) * 60_000, (a["focus"] + a["long"]) * 60_000}
        off = [min(abs(g - w) for w in want) for g in gaps]
        stops = sum(1 for e in ev if e["ev"] in ("resume",) and e["app"] == n)
        r = {"samples": len(s), "records": len(rec), "duplicate_sessions": len(rec) - len({x[0] for x in rec}),
             "wrong_length": sum(1 for x in rec if x[1] != f), "max_gap_error_ms": max(off, default=None),
             "gaps_off_over_1s": sum(1 for x in off if x > 1000), "resumed_after_pause": stops, "integrity": integ,
             "private_mb": {"first": s[0]["private_mb"], "after_warmup": warm[0]["private_mb"], "last": s[-1]["private_mb"], "max": max(e["private_mb"] for e in s)},
             "handles": [warm[0]["handles"], s[-1]["handles"]], "gdi": [warm[0]["gdi"], s[-1]["gdi"]], "user": [warm[0]["user"], s[-1]["user"]],
             "cpu_pct_core": round((s[-1]["cycles"] - s[0]["cycles"]) / cps / max(s[-1]["t"] - s[0]["t"], 1) * 100, 3),
             "died": [e for e in ev if e["ev"] in ("died", "quit_timeout") and e["app"] == n], "read_errors": sum(1 for e in ev if e["ev"] == "read_error" and e["app"] == n)}
        expect = int((s[-1]["t"] - info["started"]) * 1000 // max(want))
        r["stopped_by_input_at"] = next((time.strftime("%H:%M:%S", time.localtime(e["t"])) for e in s if e["status"] != "running"), None) if not out["slept"] or any(e["status"] == "ready" for e in s) else None
        broken = bool(out["slept"] or r["stopped_by_input_at"])
        r["ok"] = (not r["died"] and r["duplicate_sessions"] == 0 and r["wrong_length"] == 0 and integ == "ok" and (broken or len(rec) >= expect * 0.95)
                   and r["gaps_off_over_1s"] <= stops + len(out["slept"]) and r["private_mb"]["last"] - r["private_mb"]["after_warmup"] < 3
                   and r["handles"][1] - r["handles"][0] < 30 and r["gdi"][1] - r["gdi"][0] < 20 and r["user"][1] - r["user"][0] < 20)
        ok &= r["ok"]
        out["apps"][n] = r
    why = (["절전"] if out["slept"] else []) + (["시험용 창이 눌려 멈춤"] if any(a["stopped_by_input_at"] for a in out["apps"].values()) else [])
    if why:
        out["result"] = f"통과 아님: 연속 실행이 끊김({', '.join(why)}). " + ("그 밖의 이상은 없음" if ok else "그 밖의 이상도 있음")
    else:
        out["result"] = ("통과" if ok else "실패") if out["finished"] else ("진행 중, 지금까지 이상 없음" if ok and not ended else "진행 중, 이상 있음" if not ended else "도중에 끝남(통과 아님)")
    (root / "report.json").write_text(json.dumps(out, ensure_ascii=False, indent=1), encoding="utf-8")
    print(json.dumps(out, ensure_ascii=False, indent=1))


if __name__ == "__main__":
    what, root = sys.argv[1], Path(sys.argv[3] if sys.argv[1] == "start" else sys.argv[2]).resolve()
    if what == "start":
        start(Path(sys.argv[2]).resolve(), root, float(sys.argv[4]) if len(sys.argv) > 4 else 8)
    elif what == "report":
        report(root)
    else:
        (root / "stop").write_text("")
        print("1분 안에 끝납니다")
