"""Two performance figures that perf_floating.py does not measure:

- First start read from disk (close to a cold start): copies the executable under a new name, evicts it from the file cache, then
  starts it. This is as far as one can go without rebooting. The shared Windows DLLs and fonts are already in memory, so the result
  is faster than a real first start after a reboot.
- How often the app wakes up while a session runs with the window closed: counts the changes of the probe file's modification time,
  which changes each time the app rewrites its screen state (target: once every 30 seconds).

    py -3 tools/perf_cold_start.py <fermatock.exe> <results.json>
"""
import ctypes, json, os, shutil, statistics, sys, tempfile, threading, time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import perf  # noqa: E402

k32 = perf.sl.k32


def drop_cache(p):
    """Windows drops a file's cache the moment the file is opened unbuffered (when writing has finished and nothing maps it)."""
    k32.CreateFileW.restype = ctypes.c_void_p
    h = k32.CreateFileW(str(p), 0x80000000, 7, None, 3, 0x20000000, None)
    k32.CloseHandle(ctypes.c_void_p(h))


def cold(exe, runs=6):
    root = Path(tempfile.mkdtemp(prefix="takt-perf7-"))
    out = {"dropped_ms": [], "cached_ms": []}
    for i in range(runs):
        for k in out:
            c, d = root / f"{k}{i}.exe", root / f"{k}{i}"
            shutil.copyfile(exe, c)
            with open(c, "rb+") as f:
                os.fsync(f.fileno())
            d.mkdir()
            if k == "dropped_ms":
                drop_cache(c)
            p = perf.launch(str(c), d, env_probe=d / "probe.json")
            got = perf.probe(d / "probe.json", lambda x: x.get("startup_ms", -1) > 0)
            out[k].append(got["startup_ms"])
            perf.cmd(str(c), d, "quit")
            p.wait(timeout=10)
            c.unlink()
    return {k: {"runs": v, "median": statistics.median(v), "max": max(v)} for k, v in out.items()}


def wakeups(exe, secs=95):
    d = Path(tempfile.mkdtemp(prefix="takt-perf7-"))
    pr = d / "probe.json"
    p = perf.launch(exe, d, "--tray", env_probe=pr)
    perf.probe(pr, lambda x: x.get("startup_ms", -1) > 0)
    perf.cmd(exe, d, "toggle")
    time.sleep(1)
    seen, end = [], time.time() + secs
    last = pr.stat().st_mtime_ns
    while time.time() < end:
        try:
            m = pr.stat().st_mtime_ns
        except OSError:
            m = last
        if m != last:
            last = m
            seen.append(round(secs - (end - time.time()), 1))
        time.sleep(0.02)
    perf.cmd(exe, d, "quit")
    p.wait(timeout=10)
    return {"secs": secs, "at_s": seen}


def main():
    exe, r = sys.argv[1], {}
    t = threading.Thread(target=lambda: r.update(tray_wakeups=wakeups(exe)))
    t.start()
    r["cold"] = cold(exe)
    t.join()
    Path(sys.argv[2]).write_text(json.dumps(r, ensure_ascii=False, indent=1), encoding="utf-8")
    print(json.dumps(r, ensure_ascii=False))


if __name__ == "__main__":
    main()
