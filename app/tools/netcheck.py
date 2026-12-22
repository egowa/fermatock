"""오프라인 확인(AC-19, 7-2). 네트워크 어댑터나 방화벽을 건드리지 않고, takt.exe가 네트워크를 쓰는지 두 가지로 본다.

1. 실행 파일이 가져오는 DLL(PE import·delay import)에 네트워크 DLL이 있는지, 실행 중 올라온 DLL에 있는지.
2. 정한 시간 동안 이 PC의 TCP·UDP 표를 0.05초마다 보며 이름이 takt.exe인 모든 프로세스(시험용 포함)의 소켓을 찾는다.
   이 시간 동안 다른 시험(keytest, floattest, systest 등)을 함께 돌려 모든 기능을 쓰게 한다.
   (표에 오르기 전에 끝나는 아주 짧은 연결은 놓칠 수 있다. 그래서 1번과 함께 본다.)

    py -3 tools/netcheck.py <takt.exe> <결과.json> <초>
"""
import ctypes, json, struct, sys, time
from ctypes import wintypes as wt
from pathlib import Path

NET = {"ws2_32.dll", "wsock32.dll", "mswsock.dll", "winhttp.dll", "wininet.dll", "urlmon.dll", "dnsapi.dll", "httpapi.dll", "webio.dll", "msquic.dll", "rasapi32.dll", "iphlpapi.dll"}
k32, ip = ctypes.WinDLL("kernel32"), ctypes.WinDLL("iphlpapi")
psapi = ctypes.WinDLL("psapi")
k32.OpenProcess.restype = wt.HANDLE


def imports(path):
    d = Path(path).read_bytes()
    pe = struct.unpack_from("<I", d, 0x3C)[0]
    nsec, opt = struct.unpack_from("<H", d, pe + 6)[0], struct.unpack_from("<H", d, pe + 20)[0]
    dirs = pe + 24 + 112
    secs = [struct.unpack_from("<IIII", d, pe + 24 + opt + 40 * i + 8) for i in range(nsec)]
    off = lambda rva: next(rva - va + raw for vs, va, rs, raw in secs if va <= rva < va + max(vs, rs))
    name = lambda rva: d[off(rva):d.index(b"\0", off(rva))].decode().lower()
    out = []
    for idx, size, at in ((1, 20, 12), (13, 32, 4)):
        rva = struct.unpack_from("<I", d, dirs + 8 * idx)[0]
        p = off(rva) if rva else 0
        while p and struct.unpack_from("<I", d, p + at)[0]:
            out.append(name(struct.unpack_from("<I", d, p + at)[0]))
            p += size
    return sorted(set(out))


def table(fn, family, cls):
    size = wt.DWORD(0)
    fn(None, ctypes.byref(size), False, family, cls, 0)
    buf = ctypes.create_string_buffer(size.value + 4096)
    size = wt.DWORD(len(buf))
    return buf.raw if fn(buf, ctypes.byref(size), False, family, cls, 0) == 0 else b"\0" * 4


def sockets():
    """(종류, pid) 목록. 행 크기와 pid 자리는 MIB_*ROW_OWNER_PID 구조체."""
    for kind, fn, fam, cls, row, at in (("tcp4", ip.GetExtendedTcpTable, 2, 5, 24, 20), ("tcp6", ip.GetExtendedTcpTable, 23, 5, 56, 52),
                                        ("udp4", ip.GetExtendedUdpTable, 2, 1, 12, 8), ("udp6", ip.GetExtendedUdpTable, 23, 1, 28, 24)):
        raw = table(fn, fam, cls)
        for i in range(struct.unpack_from("<I", raw)[0]):
            if 4 + row * (i + 1) <= len(raw):
                yield kind, struct.unpack_from("<I", raw, 4 + row * i + at)[0], raw[4 + row * i:4 + row * (i + 1)].hex()


def takt_pids():
    arr = (wt.DWORD * 8192)()
    need = wt.DWORD()
    psapi.EnumProcesses(arr, ctypes.sizeof(arr), ctypes.byref(need))
    out = {}
    for pid in arr[: need.value // 4]:
        h = k32.OpenProcess(0x1000 | 0x10, False, pid)
        if h:
            b, n = ctypes.create_unicode_buffer(1024), wt.DWORD(1024)
            if k32.QueryFullProcessImageNameW(h, 0, b, ctypes.byref(n)) and b.value.lower().endswith("\\takt.exe"):
                mods, mn = (wt.HMODULE * 1024)(), wt.DWORD()
                names = set()
                if psapi.EnumProcessModulesEx(h, mods, ctypes.sizeof(mods), ctypes.byref(mn), 3):
                    for m in mods[: mn.value // 8]:
                        nb = ctypes.create_unicode_buffer(260)
                        psapi.GetModuleBaseNameW(h, wt.HMODULE(m), nb, 260)
                        names.add(nb.value.lower())
                out[pid] = names
            k32.CloseHandle(h)
    return out


def main():
    exe, dest, secs = sys.argv[1], sys.argv[2], float(sys.argv[3])
    imp = imports(exe)
    seen, mods, hits, polls, total = set(), {}, [], 0, 0
    pids, scan = {}, 0
    end = time.time() + secs
    while time.time() < end:
        if time.time() - scan > 0.5:
            pids, scan = takt_pids(), time.time()
            seen |= set(pids)
            for m in pids.values():
                for x in m & NET:
                    mods[x] = mods.get(x, 0) + 1
        for kind, pid, raw in sockets():
            total += 1
            if pid in seen:
                hits.append([kind, pid, raw])
        polls += 1
        time.sleep(0.05)
    r = {"exe": exe, "seconds": secs, "imports": imp, "network_imports": sorted(set(imp) & NET), "loaded_network_dlls": mods,
         "processes_watched": len(seen), "polls": polls, "sockets_seen_on_pc": total, "takt_sockets": hits[:20], "ok": not hits and bool(seen)}
    Path(dest).write_text(json.dumps(r, ensure_ascii=False, indent=1), encoding="utf-8")
    print({k: v for k, v in r.items() if k != "imports"})


if __name__ == "__main__":
    main()
