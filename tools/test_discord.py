"""Discord status test: checks what fermatock.exe actually sends to a fake Discord (a named pipe). Takes about a minute.
Nothing is sent to the real Discord (TAKT_DISCORD_PIPE gives a different pipe name). No input devices or window
messages are used either.

    py -3 tools/test_discord.py <fermatock.exe> <results.json> [seconds to measure performance; 0 skips it]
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
    """A fake Discord. Collects (time, kind, payload) in got."""

    def __init__(self, prefix, silent=False):
        super().__init__(daemon=True)
        self.name_, self.silent, self.got, self.conns, self.hangups, self.stop = rf"\\.\pipe\{prefix}0", silent, [], 0, 0, False
        self.start()

    def run(self):
        while not self.stop:
            h = k32.CreateNamedPipeW(self.name_, 3, 1, 1, 4096, 4096, 0, None)  # duplex, non-blocking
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
            # Let the app create the database file once, then only turn the setting on (the check box on the Settings
            # screen is covered by the controller tests, not by test_mouse).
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
        print("PASS" if ok else "FAIL", name, "" if ok else got, flush=True)

    # 1) Start → pause → resume → quit
    fake = Fake(tag + "a-")
    a = App(exe, tag + "a-")
    time.sleep(0.5)
    check("does not connect while ready", fake.conns == 0, fake.conns)
    a.cmd("toggle")
    until(lambda: len(fake.activities()) >= 1)
    first = fake.activities()[0][2] if fake.activities() else {}
    act = first.get("args", {}).get("activity", {})
    info["sent"] = first
    left = act.get("timestamps", {}).get("end", 0) - time.time()
    check("focus started: 25 minutes left", act.get("details") == "집중 중" and 1490 < left <= 1501, [act, left])
    check("only the agreed fields are sent", set(first) == {"cmd", "nonce", "args"} and set(first["args"]) == {"pid", "activity"}
          and set(act) <= {"details", "state", "timestamps"} and first["args"]["pid"] == a.p.pid, first)
    n, of = a.wait(lambda x: x["status"] == "running")["cycle"].split(" / ")
    check("finished focus count matches the app's screen", act.get("state") == f"{of}회 중 {n}회 완료", [act, n, of])
    check("no task title is sent", "보고서" not in json.dumps([g[2] for g in fake.got], ensure_ascii=False))
    time.sleep(4)
    check("nothing sent again for 4 seconds (not sent every second)", len(fake.activities()) == 1, len(fake.activities()))
    a.cmd("toggle")
    until(lambda: len(fake.activities()) >= 2)
    act = fake.activities()[-1][2]["args"].get("activity", {})
    check("paused: no time", act.get("details") == "집중 일시정지" and "timestamps" not in act, act)
    a.cmd("toggle")
    until(lambda: len(fake.activities()) >= 3)
    # 2) Discord closes and comes back midway
    fake.close()
    check("notices that Discord is gone", a.wait(lambda x: x["discord"]["link"] == "searching" or a.cmd("hide") or a.cmd("show")))
    t0 = a.wait(lambda x: True)["remaining_ms"]
    fake = Fake(tag + "a-")
    ok = until(lambda: len(fake.activities()) >= 1, 25)
    act = fake.activities()[0][2]["args"].get("activity", {}) if ok else {}
    snap = a.wait(lambda x: True)
    left = act.get("timestamps", {}).get("end", 0) - time.time()
    check("sends the current state again when Discord comes back", ok and act.get("details") == "집중 중", act)
    m, s = map(int, snap["time"].split(":"))
    check("the time sent again matches the screen (within 2 seconds)", abs(left - (m * 60 + s)) <= 2, [left, snap["time"], t0])
    took = a.quit()
    last = fake.activities()[-1][2]["args"]
    check("quit: clears the activity and exits", "activity" not in last and took < 3, [last, took])
    fake.close()

    # 3) A Discord that does not answer: the interface does not freeze, and quitting is immediate too
    fake = Fake(tag + "b-", silent=True)
    b = App(exe, tag + "b-")
    t = time.time()
    b.cmd("toggle")
    ok = b.wait(lambda x: x["status"] == "running", 3)
    check("starts at once even with an unresponsive Discord", ok and time.time() - t < 1.5, time.time() - t)
    x, y = b.wait(lambda x: True)["time"], time.sleep(2.2) or b.wait(lambda x: True)["time"]
    check("time keeps running even with an unresponsive Discord", x != y, [x, y])
    check("quits quickly even with an unresponsive Discord", (took := b.quit()) < 3, took)
    fake.close()

    # With the English interface it sends English
    fake = Fake(tag + "d-")
    b = App(exe, tag + "d-", args=["--tray"], lang="en")
    b.cmd("toggle")
    until(lambda: fake.activities())
    act = fake.activities()[0][2]["args"].get("activity", {}) if fake.activities() else {}
    n, of = b.wait(lambda x: x["status"] == "running")["cycle"].split(" / ")
    check("sends English when the interface is English", [act.get("details"), act.get("state")] == ["Focusing", f"{n} of {of} sessions done"], act)
    b.quit()
    fake.close()

    # 4) Default, no app ID, no test pipe
    fake = Fake(tag + "c-")
    c = App(exe, tag + "c-", on=False)
    c.cmd("toggle")
    d = App(exe, tag + "c-", app_id="", args=["--tray"])
    d.cmd("toggle")
    e = App(exe, None, args=["--tray"])
    e.cmd("toggle")
    time.sleep(1.5)
    check("off by default", c.wait(lambda x: True)["discord"] == {"on": False, "link": "off"})
    check("without an app ID the feature does not exist", d.wait(lambda x: True)["discord"] is None)
    check("a test run does not look for the real Discord", e.wait(lambda x: True)["discord"] is None)
    check("no connection while it is off", fake.conns == 0, fake.conns)
    for z in (c, d, e):
        z.quit()
    fake.close()

    # 5) Performance: side by side over the same period (running in the tray with no window, running with the window open)
    if secs:
        fake = Fake(tag + "e-")
        apps = {"off, tray": App(exe, tag + "e-", on=False, args=["--demo", "--tray"]), "connected, tray": App(exe, tag + "e-", args=["--tray"]),
                "no Discord, tray": App(exe, tag + "none-", args=["--tray"]), "off, window": App(exe, tag + "e-", on=False, args=["--demo"]),
                "no Discord, window": App(exe, tag + "none-")}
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
        check(f"{secs} s: sent only once", len(fake.activities()) == 1, len(fake.activities()))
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
