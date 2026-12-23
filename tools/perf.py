"""Performance measurement (compared with the provisional targets of D-12 in docs/decisions.md). The measuring functions are in winproc.py:
startup = from process creation until the event loop is first idle (the app records it in the probe file), median of the last 10 of 11 runs.
memory = private (committed, not shared) and working set. CPU = CPU cycles over the interval ÷ cycles per second (relative to one core).
No input devices are used. The app is operated only through a second launch (--cmd).

    py -3 tools/perf.py <fermatock.exe> <results.json> [seconds per state]
"""
import json, os, statistics, subprocess, sys, tempfile, time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import winproc as sl  # noqa: E402


def probe(path, cond=lambda p: True, timeout=10):
    t0 = time.time()
    while time.time() - t0 < timeout:
        try:
            p = json.loads(Path(path).read_text(encoding="utf-8"))
            if cond(p):
                return p
        except Exception:
            pass
        time.sleep(0.05)
    return None


def launch(exe, data, *args, env_probe=None):
    env = dict(os.environ)
    if env_probe:
        env["TAKT_PROBE"] = str(env_probe)
    return subprocess.Popen([exe, "--data", str(data), *args], env=env)


def cmd(exe, data, c):
    subprocess.run([exe, "--data", str(data), "--cmd", c], timeout=10)


def startup(exe, runs=11):
    data = Path(tempfile.mkdtemp(prefix="takt-perf-start-"))
    pr = data / "probe.json"
    vals = []
    for i in range(runs):
        if pr.exists():
            pr.unlink()
        p = launch(exe, data, *(["--demo"] if i == 0 else []), env_probe=pr)
        got = probe(pr, lambda x: x.get("startup_ms", -1) > 0)
        vals.append(got["startup_ms"] if got else None)
        cmd(exe, data, "quit")
        p.wait(timeout=10)
        time.sleep(0.3)
    rest = [v for v in vals[1:] if v is not None]
    return {"runs_ms": vals, "first_ms": vals[0], "median_ms": statistics.median(rest), "min_ms": min(rest), "max_ms": max(rest)}


def measure_state(pid, secs):
    cps = sl.cycles_per_second()
    a = sl.tree_totals(pid)
    time.sleep(secs)
    b = sl.tree_totals(pid)
    cpu_s = (b["cycles"] - a["cycles"]) / cps
    return {"secs": secs, "procs": b["procs"], "private_mb": b["private_mb"], "ws_mb": b["ws_mb"], "private_ws_mb": b["private_ws_mb"],
            "cpu_ms": round(cpu_s * 1000, 1), "cpu_pct_core": round(cpu_s / secs * 100, 3)}


def states(exe, secs):
    out = {}
    data = Path(tempfile.mkdtemp(prefix="takt-perf-states-"))
    pr = data / "probe.json"
    p = launch(exe, data, "--demo", env_probe=pr)
    probe(pr, lambda x: x.get("startup_ms", -1) > 0)
    ws = [w for w in sl.windows([p.pid]) if w["title"]]
    if ws:
        sl.park(ws[0]["hwnd"])
    time.sleep(5)
    out["main_ready"] = measure_state(p.pid, secs)
    cmd(exe, data, "toggle")
    probe(pr, lambda x: x["status"] == "running")
    time.sleep(5)
    out["main_running"] = measure_state(p.pid, secs)
    cmd(exe, data, "hide")
    probe(pr, lambda x: not x["visible"])
    time.sleep(5)
    out["tray_running"] = measure_state(p.pid, secs)
    cmd(exe, data, "quit")
    p.wait(timeout=10)
    # Straight into the tray (what starting with Windows at sign-in does)
    data2 = Path(tempfile.mkdtemp(prefix="takt-perf-tray-"))
    p = launch(exe, data2, "--demo", "--tray")
    time.sleep(5)
    out["tray_start_ready"] = measure_state(p.pid, secs)
    cmd(exe, data2, "quit")
    p.wait(timeout=10)
    return out


if __name__ == "__main__":
    exe, dest = sys.argv[1], sys.argv[2]
    secs = int(sys.argv[3]) if len(sys.argv) > 3 else 120
    r = {"exe": exe, "exe_mib": round(os.path.getsize(exe) / 1048576, 2), "when": time.strftime("%Y-%m-%d %H:%M:%S")}
    r["startup"] = startup(exe)
    r["states"] = states(exe, secs)
    Path(dest).write_text(json.dumps(r, ensure_ascii=False, indent=1), encoding="utf-8")
    print(json.dumps(r, ensure_ascii=False, indent=1))
