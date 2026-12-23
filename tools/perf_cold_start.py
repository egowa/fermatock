"""7단계 성능(AC-20)에서 perf_floating.py가 재지 않는 둘:

- 디스크에서 읽는 첫 실행(콜드에 가까운 값): 실행 파일을 새 이름으로 복사하고 파일 캐시에서 내보낸 뒤 띄운다. 재부팅 없이 할 수
  있는 데까지다. Windows의 공용 DLL·글꼴은 이미 메모리에 있으므로 진짜 재부팅 뒤 첫 실행보다 빠르게 나온다.
- 창을 닫고 진행 중일 때 깨어나는 횟수: 앱이 화면 상태를 새로 쓸 때마다 바뀌는 probe 파일의 시각을 센다(목표 30초에 한 번).

    py -3 tools/perf_cold_start.py <fermatock.exe> <결과.json>
"""
import ctypes, json, os, shutil, statistics, sys, tempfile, threading, time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import perf  # noqa: E402

k32 = perf.sl.k32


def drop_cache(p):
    """버퍼 없이 여는 순간 Windows는 그 파일의 캐시를 버린다(쓰기가 끝나 있고 매핑이 없을 때)."""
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
