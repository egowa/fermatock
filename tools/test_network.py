"""네트워크 확인(AC-19, 7-2). 새 버전 확인을 끄면 접속이 0이고, 켜면 정한 주소 하나뿐인지 본다. 네트워크 어댑터나 방화벽은 건드리지 않는다.

1. 실행 파일이 가져오는 DLL(PE import·delay import)에 네트워크 DLL이 있는지(늘 0), 실행 중 올라온 DLL에 있는지(확인을 끄면 0).
2. 정한 시간 동안 이 PC의 TCP·UDP 표를 0.05초마다 보며 이름이 fermatock.exe인 모든 프로세스(시험용 포함)의 소켓을 찾는다.
   이 시간 동안 다른 시험(keytest, floattest, systest 등)을 함께 돌려 모든 기능을 쓰게 한다.
   (표에 오르기 전에 끝나는 아주 짧은 연결은 놓칠 수 있다. 그래서 1번과 함께 본다.)

    py -3 tools/test_network.py <fermatock.exe> <결과.json> <초>                  # 0이어야 한다. --data로 돌리는 시험은 새 버전을 묻지 않는다
    py -3 tools/test_network.py <fermatock.exe> <결과.json> <초> api.github.com   # 이 주소의 443번에만 접속해야 한다
"""
import ctypes, json, socket, struct, sys, time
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


def remote(kind, raw):
    """TCP 줄의 상대 주소 "주소:포트". 아직 상대가 없으면 빈 글자(UDP는 상대를 알 수 없다)."""
    b = bytes.fromhex(raw)
    if kind == "tcp4":
        host, port = socket.inet_ntop(socket.AF_INET, b[12:16]), struct.unpack_from(">H", b, 16)[0]
    elif kind == "tcp6":
        host, port = f"[{socket.inet_ntop(socket.AF_INET6, b[24:40])}]", struct.unpack_from(">H", b, 44)[0]
    else:
        return ""
    return f"{host}:{port}" if port else ""


def takt_pids():
    arr = (wt.DWORD * 8192)()
    need = wt.DWORD()
    psapi.EnumProcesses(arr, ctypes.sizeof(arr), ctypes.byref(need))
    out = {}
    for pid in arr[: need.value // 4]:
        h = k32.OpenProcess(0x1000 | 0x10, False, pid)
        if h:
            b, n = ctypes.create_unicode_buffer(1024), wt.DWORD(1024)
            if k32.QueryFullProcessImageNameW(h, 0, b, ctypes.byref(n)) and b.value.lower().endswith("\\fermatock.exe"):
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


def watch(secs, only=None, allowed=None):
    """`secs`초 동안 이름이 fermatock.exe인 프로세스(only를 주면 그 pid만)의 소켓과 네트워크 DLL을 본다.
    allowed(주소)는 그때그때의 허용 주소 모음에 있는지."""
    seen, mods, hits, polls, total = set(), {}, [], 0, 0
    remotes, strangers = set(), set()
    pids, scan = {}, 0
    end = time.time() + secs
    while time.time() < end:
        if time.time() - scan > 0.5:
            pids, scan = {p: m for p, m in takt_pids().items() if only is None or p in only}, time.time()
            seen |= set(pids)
            for m in pids.values():
                for x in m & NET:
                    mods[x] = mods.get(x, 0) + 1
        for kind, pid, raw in sockets():
            total += 1
            if pid in seen:
                hits.append([kind, pid, raw])
                r = remote(kind, raw)
                if r:
                    remotes.add(r)
                if (r or kind.startswith("udp")) and not (allowed and allowed(r)):
                    strangers.add(r or kind)
        polls += 1
        time.sleep(0.05)
    return {"seen": seen, "loaded": mods, "sockets": hits, "polls": polls, "total": total, "remotes": sorted(remotes), "strangers": sorted(strangers)}


def main():
    exe, dest, secs = sys.argv[1], sys.argv[2], float(sys.argv[3])
    host = sys.argv[4] if len(sys.argv) > 4 else None
    known = set()

    def allowed(addr):
        # 이름 하나에 주소가 여럿이고 물을 때마다 바뀔 수 있어, 모르는 주소가 보일 때마다 다시 찾는다
        for _ in range(5):
            if addr in known:
                return True
            for fam, *_, sa in socket.getaddrinfo(host, 443, type=socket.SOCK_STREAM):
                known.add(f"[{sa[0]}]:443" if fam == socket.AF_INET6 else f"{sa[0]}:443")
        return addr in known

    imp = imports(exe)
    w = watch(secs, allowed=allowed if host else None)
    static = sorted(set(imp) & NET)
    ok = bool(w["seen"]) and not static and (bool(w["remotes"]) and not w["strangers"] if host else not w["sockets"] and not w["loaded"])
    r = {"exe": exe, "seconds": secs, "imports": imp, "network_imports": static, "loaded_network_dlls": w["loaded"], "processes_watched": len(w["seen"]),
         "polls": w["polls"], "sockets_seen_on_pc": w["total"], "takt_sockets": w["sockets"][:20], "allowed": host, "remotes": w["remotes"], "strangers": w["strangers"], "ok": ok}
    Path(dest).write_text(json.dumps(r, ensure_ascii=False, indent=1), encoding="utf-8")
    print({k: v for k, v in r.items() if k != "imports"})
    sys.exit(not ok)


if __name__ == "__main__":
    main()
