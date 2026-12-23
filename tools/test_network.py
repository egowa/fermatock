"""Network check. Verifies that the app makes no connections when the update check is off, and connects to the one
configured host only when it is on. Network adapters and the firewall are not touched.

1. Whether the DLLs the executable imports (PE imports and delay imports) include a network DLL (always 0), and whether
   the DLLs loaded while it runs include one (0 when the update check is off).
2. For the given time, reads this PC's TCP and UDP tables every 0.05 seconds and looks for sockets of every process
   named fermatock.exe (test instances included). Run the other tests (test_keyboard, test_floating, test_system and
   so on) during this time so that every feature is used.
   (A very short connection that ends before it shows up in the table can be missed. That is why 1 is checked too.)

    py -3 tools/test_network.py <fermatock.exe> <results.json> <seconds>                  # must be 0; --data runs do not check for updates
    py -3 tools/test_network.py <fermatock.exe> <results.json> <seconds> api.github.com   # must connect only to port 443 of this host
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
    """List of (kind, pid). Row size and the pid offset follow the MIB_*ROW_OWNER_PID structures."""
    for kind, fn, fam, cls, row, at in (("tcp4", ip.GetExtendedTcpTable, 2, 5, 24, 20), ("tcp6", ip.GetExtendedTcpTable, 23, 5, 56, 52),
                                        ("udp4", ip.GetExtendedUdpTable, 2, 1, 12, 8), ("udp6", ip.GetExtendedUdpTable, 23, 1, 28, 24)):
        raw = table(fn, fam, cls)
        for i in range(struct.unpack_from("<I", raw)[0]):
            if 4 + row * (i + 1) <= len(raw):
                yield kind, struct.unpack_from("<I", raw, 4 + row * i + at)[0], raw[4 + row * i:4 + row * (i + 1)].hex()


def remote(kind, raw):
    """Remote address of a TCP row as "address:port". Empty string when there is no peer yet (a UDP peer cannot be known)."""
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
    """Watches the sockets and network DLLs of the processes named fermatock.exe (only those pids if `only` is given)
    for `secs` seconds. allowed(address) tells whether the address is in the set of allowed addresses at that moment."""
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
        # One name has several addresses and they can change with every lookup, so resolve again whenever an unknown address shows up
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
