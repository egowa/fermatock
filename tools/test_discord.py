"""Discord 활동 상태 시험: 가짜 Discord(이름 붙은 파이프)에 fermatock.exe가 실제로 무엇을 보내는지 본다. 약 1분.
진짜 Discord에는 아무것도 보내지 않는다(TAKT_DISCORD_PIPE로 다른 파이프 이름을 준다). 입력 장치와 창 메시지도 쓰지 않는다.

    py -3 tools/test_discord.py <fermatock.exe> <결과.json> [성능을 잴 초, 0이면 재지 않음]
"""
import ctypes, json, os, sqlite3, struct, subprocess, sys, tempfile, threading, time
from ctypes import wintypes as wt
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import perf  # noqa: E402

k32 = ctypes.WinDLL("kernel32", use_last_error=True)
k32.CreateNamedPipeW.restype = wt.HANDLE
k32.CreateNamedPipeW.argtypes = [wt.LPCWSTR] + [wt.DWORD] * 6 + [ctypes.c_void_p]
k32.ConnectNamedPipe.argtypes = [wt.HANDLE, ctypes.c_void_p]
k32.PeekNamedPipe.argtypes = [wt.HANDLE, ctypes.c_void_p, wt.DWORD, ctypes.c_void_p, ctypes.POINTER(wt.DWORD), ctypes.c_void_p]
k32.ReadFile.argtypes = [wt.HANDLE, ctypes.c_void_p, wt.DWORD, ctypes.POINTER(wt.DWORD), ctypes.c_void_p]
k32.WriteFile.argtypes = k32.ReadFile.argtypes
k32.CloseHandle.argtypes = [wt.HANDLE]
READY = b'{"cmd":"DISPATCH","data":{"v":1},"evt":"READY","nonce":null}'


class Fake(threading.Thread):
    """가짜 Discord. got에 (때, 종류, 내용)을 쌓는다."""

    def __init__(self, prefix, silent=False):
        super().__init__(daemon=True)
        self.name_, self.silent, self.got, self.conns, self.hangups, self.stop = rf"\\.\pipe\{prefix}0", silent, [], 0, 0, False
        self.start()

    def run(self):
        while not self.stop:
            h = k32.CreateNamedPipeW(self.name_, 3, 1, 1, 4096, 4096, 0, None)  # 양방향, 기다리지 않음
            try:
                self.serve(h)
            finally:
                k32.CloseHandle(h)

    def serve(self, h):
        while not self.stop:
            k32.ConnectNamedPipe(h, None)
            if ctypes.get_last_error() in (535, 232):
                break
            time.sleep(0.005)
        self.conns += 1
        buf, n = b"", wt.DWORD()
        while not self.stop:
            if not k32.PeekNamedPipe(h, None, 0, None, ctypes.byref(n), None):
                self.hangups += 1
                return
            if not n.value:
                time.sleep(0.005)
                continue
            part = ctypes.create_string_buffer(n.value)
            k32.ReadFile(h, part, n.value, ctypes.byref(n), None)
            buf += part.raw[: n.value]
            while len(buf) >= 8 and len(buf) >= 8 + struct.unpack_from("<I", buf, 4)[0]:
                op, size = struct.unpack_from("<II", buf)
                body, buf = buf[8:8 + size], buf[8 + size:]
                self.got.append((time.time(), op, json.loads(body)))
                if not self.silent:
                    out = struct.pack("<II", 1, len(READY)) + READY if op == 0 else struct.pack("<II", 1, len(body)) + body
                    k32.WriteFile(h, out, len(out), ctypes.byref(n), None)

    def activities(self):
        return [g for g in self.got if g[1] == 1]

    def close(self):
        self.stop = True
        self.join(5)


class App:
    def __init__(self, exe, pipe=None, on=True, app_id=None, args=(), lang="ko"):
        self.exe, self.data = exe, Path(tempfile.mkdtemp(prefix="takt-discord-"))
        self.pr = self.data / "probe.json"
        env = {k: v for k, v in os.environ.items() if not k.startswith("TAKT_")}
        env.update(TAKT_PROBE=str(self.pr), TAKT_SILENT="1", TAKT_LANG=lang)
        if pipe:
            env["TAKT_DISCORD_PIPE"] = pipe
        if app_id is not None:
            env["TAKT_DISCORD_APP_ID"] = app_id
        if on:
            # 저장 파일을 한 번 만들게 한 뒤 설정만 켠다(설정 화면의 체크는 uitest가 아니라 controller 시험이 본다).
            p = subprocess.Popen([exe, "--data", str(self.data), "--demo", "--tray"], env=env)
            perf.probe(self.pr, lambda x: x.get("startup_ms", -1) > 0)
            perf.cmd(exe, self.data, "quit")
            p.wait(timeout=10)
            with sqlite3.connect(self.data / "takt.db") as db:
                db.execute("insert into settings(key,value) values('discord.on','1') on conflict(key) do update set value='1'")
            db.close()
            self.pr.unlink()
        self.p = subprocess.Popen([exe, "--data", str(self.data), *args], env=env)
        self.wait(lambda x: x.get("startup_ms", -1) > 0)

    def wait(self, cond, timeout=10):
        return perf.probe(self.pr, cond, timeout)

    def cmd(self, c):
        perf.cmd(self.exe, self.data, c)

    def quit(self):
        t = time.time()
        self.cmd("quit")
        self.p.wait(timeout=10)
        return time.time() - t


def until(cond, timeout=8):
    end = time.time() + timeout
    while time.time() < end:
        if cond():
            return True
        time.sleep(0.02)
    return False


def main():
    exe, dest = sys.argv[1], sys.argv[2]
    secs = int(sys.argv[3]) if len(sys.argv) > 3 else 0
    res, info = {}, {}
    tag = f"takt-fake-{os.getpid()}-"

    def check(name, ok, got=None):
        res[name] = bool(ok)
        print("통과" if ok else "실패", name, "" if ok else got, flush=True)

    # 1) 시작 → 일시정지 → 재개 → 종료
    fake = Fake(tag + "a-")
    a = App(exe, tag + "a-")
    time.sleep(0.5)
    check("준비 상태에서는 연결하지 않음", fake.conns == 0, fake.conns)
    a.cmd("toggle")
    until(lambda: len(fake.activities()) >= 1)
    first = fake.activities()[0][2] if fake.activities() else {}
    act = first.get("args", {}).get("activity", {})
    info["sent"] = first
    left = act.get("timestamps", {}).get("end", 0) - time.time()
    check("집중 시작: 남은 시간 25분", act.get("details") == "집중 중" and 1490 < left <= 1501, [act, left])
    check("보내는 항목은 정한 것뿐", set(first) == {"cmd", "nonce", "args"} and set(first["args"]) == {"pid", "activity"}
          and set(act) <= {"details", "state", "timestamps"} and first["args"]["pid"] == a.p.pid, first)
    n, of = a.wait(lambda x: x["status"] == "running")["cycle"].split(" / ")
    check("마친 집중 수가 앱 화면과 같음", act.get("state") == f"{of}회 중 {n}회 완료", [act, n, of])
    check("할 일 이름이 없음", "보고서" not in json.dumps([g[2] for g in fake.got], ensure_ascii=False))
    time.sleep(4)
    check("4초 동안 다시 보내지 않음(매초 보내지 않음)", len(fake.activities()) == 1, len(fake.activities()))
    a.cmd("toggle")
    until(lambda: len(fake.activities()) >= 2)
    act = fake.activities()[-1][2]["args"].get("activity", {})
    check("일시정지: 시간 없음", act.get("details") == "집중 일시정지" and "timestamps" not in act, act)
    a.cmd("toggle")
    until(lambda: len(fake.activities()) >= 3)
    # 2) Discord가 도중에 꺼졌다 켜짐
    fake.close()
    check("Discord가 꺼진 것을 앎", a.wait(lambda x: x["discord"]["link"] == "searching" or a.cmd("hide") or a.cmd("show")))
    t0 = a.wait(lambda x: True)["remaining_ms"]
    fake = Fake(tag + "a-")
    ok = until(lambda: len(fake.activities()) >= 1, 25)
    act = fake.activities()[0][2]["args"].get("activity", {}) if ok else {}
    snap = a.wait(lambda x: True)
    left = act.get("timestamps", {}).get("end", 0) - time.time()
    check("다시 켜지면 지금 상태를 다시 보냄", ok and act.get("details") == "집중 중", act)
    m, s = map(int, snap["time"].split(":"))
    check("다시 보낸 시간이 화면과 같음(2초 안)", abs(left - (m * 60 + s)) <= 2, [left, snap["time"], t0])
    took = a.quit()
    last = fake.activities()[-1][2]["args"]
    check("종료: 지우고 끝냄", "activity" not in last and took < 3, [last, took])
    fake.close()

    # 3) 답하지 않는 Discord: 화면은 멈추지 않고 종료도 바로
    fake = Fake(tag + "b-", silent=True)
    b = App(exe, tag + "b-")
    t = time.time()
    b.cmd("toggle")
    ok = b.wait(lambda x: x["status"] == "running", 3)
    check("답 없는 Discord에서도 바로 시작", ok and time.time() - t < 1.5, time.time() - t)
    x, y = b.wait(lambda x: True)["time"], time.sleep(2.2) or b.wait(lambda x: True)["time"]
    check("답 없는 Discord에서도 시간이 흐름", x != y, [x, y])
    check("답 없는 Discord에서도 종료가 빠름", (took := b.quit()) < 3, took)
    fake.close()

    # 영어 화면이면 영어로 보냄
    fake = Fake(tag + "d-")
    b = App(exe, tag + "d-", args=["--tray"], lang="en")
    b.cmd("toggle")
    until(lambda: fake.activities())
    act = fake.activities()[0][2]["args"].get("activity", {}) if fake.activities() else {}
    n, of = b.wait(lambda x: x["status"] == "running")["cycle"].split(" / ")
    check("영어 화면이면 영어로 보냄", [act.get("details"), act.get("state")] == ["Focusing", f"{n} of {of} sessions done"], act)
    b.quit()
    fake.close()

    # 4) 기본값·ID 없음·시험용 파이프 없음
    fake = Fake(tag + "c-")
    c = App(exe, tag + "c-", on=False)
    c.cmd("toggle")
    d = App(exe, tag + "c-", app_id="", args=["--tray"])
    d.cmd("toggle")
    e = App(exe, None, args=["--tray"])
    e.cmd("toggle")
    time.sleep(1.5)
    check("기본은 꺼짐", c.wait(lambda x: True)["discord"] == {"on": False, "link": "off"})
    check("앱 ID가 없으면 기능도 없음", d.wait(lambda x: True)["discord"] is None)
    check("시험용 실행은 진짜 Discord를 찾지 않음", e.wait(lambda x: True)["discord"] is None)
    check("꺼져 있으면 연결도 없음", fake.conns == 0, fake.conns)
    for z in (c, d, e):
        z.quit()
    fake.close()

    # 5) 성능: 같은 시간에 나란히(창 없이 트레이에서 진행 중, 창을 연 채 진행 중)
    if secs:
        fake = Fake(tag + "e-")
        apps = {"끔·트레이": App(exe, tag + "e-", on=False, args=["--demo", "--tray"]), "연결됨·트레이": App(exe, tag + "e-", args=["--tray"]),
                "Discord 없음·트레이": App(exe, tag + "none-", args=["--tray"]), "끔·창": App(exe, tag + "e-", on=False, args=["--demo"]),
                "Discord 없음·창": App(exe, tag + "none-")}
        for z in apps.values():
            z.cmd("toggle")
        time.sleep(6)
        sl = perf.sl
        cps = sl.cycles_per_second()
        before = {k: (time.perf_counter(), sl.tree_totals(z.p.pid)) for k, z in apps.items()}
        time.sleep(secs)
        info["perf"] = {}
        for k, z in apps.items():
            t, now = time.perf_counter(), sl.tree_totals(z.p.pid)
            info["perf"][k] = {"private_mb": now["private_mb"], "cpu_pct_core": round((now["cycles"] - before[k][1]["cycles"]) / cps / (t - before[k][0]) * 100, 4),
                               "link": z.wait(lambda x: True)["discord"]["link"]}
            print(k, info["perf"][k])
        check(f"{secs}초 동안 한 번만 보냄", len(fake.activities()) == 1, len(fake.activities()))
        for z in apps.values():
            z.quit()
        fake.close()

    out = {"exe": exe, "exe_mib": round(os.path.getsize(exe) / 1048576, 3), "when": time.strftime("%Y-%m-%d %H:%M:%S"), "passed": sum(res.values()), "total": len(res), "checks": res, **info}
    Path(dest).parent.mkdir(parents=True, exist_ok=True)
    Path(dest).write_text(json.dumps(out, ensure_ascii=False, indent=1), encoding="utf-8")
    print(f"{out['passed']}/{out['total']}")
    sys.exit(out["passed"] != out["total"])


if __name__ == "__main__":
    main()
