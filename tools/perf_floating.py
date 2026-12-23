"""Performance with the floating timer on and off, compared with the previous version's executable under the same conditions.
The method is the same as in perf.py (startup: median of the last 10 of 11 runs; private memory; CPU cycles ÷ cycles per second
= relative to one core).

One app per state is started, all are kept running together and measured over the same 60 seconds (each uses less than 1% of a core,
so they do not crowd each other out, and both executables go through exactly the same conditions). For startup the two executables
are started in turn, once each.

    py -3 tools/perf_floating.py <new fermatock.exe> <previous version's fermatock.exe> <results.json> [seconds]
"""
import json, os, statistics, subprocess, sys, tempfile, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import perf  # noqa: E402

sl = perf.sl


def startup(new, old, runs=11):
    vals = {"new": [], "old": [], "new_float": []}
    dirs = {k: Path(tempfile.mkdtemp(prefix="takt-perf6-")) for k in vals}
    for i in range(runs):
        for k in vals:
            exe, data, pr = old if k == "old" else new, dirs[k], dirs[k] / "probe.json"
            pr.unlink(missing_ok=True)
            p = perf.launch(exe, data, *(["--demo"] if i == 0 else []), env_probe=pr)
            got = perf.probe(pr, lambda x: x.get("startup_ms", -1) > 0, timeout=2)
            vals[k].append(got and got["startup_ms"])  # the previous version sometimes fails to record it
            if i == 0 and k == "new_float":
                perf.cmd(exe, data, "float")
                perf.probe(pr, lambda x: x["float"]["on"])
            perf.cmd(exe, data, "quit")
            p.wait(timeout=10)
            time.sleep(0.15)
    out = {}
    for k, v in vals.items():
        rest = [x for x in v[1:] if x]
        out[k] = {"runs_ms": v, "missed": v.count(None), "median_ms": statistics.median(rest), "min_ms": min(rest), "max_ms": max(rest)}
    return out


# name: (whether it is the new one, launch arguments, commands to send, minimize the window)
STATES = {
    "old_ready": (False, [], [], False),
    "old_running": (False, [], ["toggle"], False),
    "old_tray_running": (False, [], ["toggle", "hide"], False),
    "old_tray_start": (False, ["--tray"], [], False),
    "new_ready": (True, [], [], False),
    "new_running": (True, [], ["toggle"], False),
    "new_tray_running": (True, [], ["toggle", "hide"], False),
    "new_tray_start": (True, ["--tray"], [], False),
    "new_float_ready": (True, [], ["float"], False),
    "new_float_running_main_open": (True, [], ["float", "toggle"], False),
    "new_float_running_main_min": (True, [], ["float", "toggle"], True),
    "new_float_running_main_closed": (True, [], ["float", "toggle", "hide"], False),
    "new_float_closed_again": (True, [], ["float", "toggle", "hide", "float"], False),
}


def main():
    new, old, dest = sys.argv[1:4]
    secs = int(sys.argv[4]) if len(sys.argv) > 4 else 60
    st = startup(new, old)
    apps = {}
    try:
        for i, (name, (is_new, args, cmds, minimize)) in enumerate(STATES.items()):
            exe, data = (new if is_new else old), Path(tempfile.mkdtemp(prefix="takt-perf6-"))
            pr = data / "probe.json"
            p = perf.launch(exe, data, "--demo", *args, env_probe=pr)
            apps[name] = (p, exe, data, pr)
            perf.probe(pr, lambda x: x.get("startup_ms", -1) > 0, timeout=2)
            ws = [w for w in sl.windows([p.pid]) if sl.APP_NAME in w["title"]]
            if ws:
                sl.park(ws[0]["hwnd"], 0)
            for c in cmds:
                perf.cmd(exe, data, c)
                time.sleep(0.2)
            if minimize:
                sl.u32.PostMessageW(ws[0]["hwnd"], 0x112, 0xF020, 0)
        time.sleep(6)
        cps = sl.cycles_per_second()
        a = {}
        for n, (p, *_r) in apps.items():
            a[n] = (time.perf_counter(), sl.tree_totals(p.pid))
        time.sleep(secs)
        out = {}
        for n, (p, _e, _d, pr) in apps.items():
            t, b = time.perf_counter(), sl.tree_totals(p.pid)
            probe = json.loads(pr.read_text(encoding="utf-8"))
            out[n] = {"private_mb": b["private_mb"], "ws_mb": b["ws_mb"], "secs": round(t - a[n][0], 1),
                      "cpu_pct_core": round((b["cycles"] - a[n][1]["cycles"]) / cps / (t - a[n][0]) * 100, 3),
                      "status": probe["status"], "visible": probe["visible"], "float": probe.get("float", {}).get("on")}
    finally:
        for p, exe, data, _ in apps.values():
            perf.cmd(exe, data, "quit")
            try:
                p.wait(timeout=8)
            except subprocess.TimeoutExpired:
                p.kill()
    r = {"new": new, "old": old, "exe_mib": {"new": round(os.path.getsize(new) / 1048576, 2), "old": round(os.path.getsize(old) / 1048576, 2)},
         "when": time.strftime("%Y-%m-%d %H:%M:%S"), "startup": st, "states": out}
    Path(dest).write_text(json.dumps(r, ensure_ascii=False, indent=1), encoding="utf-8")
    for k, v in st.items():
        print("startup", k, "missed", v["missed"], v["median_ms"], v["min_ms"], v["max_ms"])
    for k, v in out.items():
        print(f"{k:32} {v['private_mb']:6} MB  CPU {v['cpu_pct_core']:6}%  {v['status']} window={v['visible']} floating={v['float']}")


if __name__ == "__main__":
    main()
