"""Update notice test: checks what the real fermatock.exe asks a fake GitHub on this PC, and what it shows for each
answer. Takes about a minute. The real GitHub is not asked and no browser is opened (the app is told to write the
address it would open to a file). Window messages go only to the windows this tool started.

The release build has no way to point the check at another server, so this test uses an executable built separately:

    cargo build --release -p takt-app --features update-test --target-dir target\\update-test
    py -3 tools/test_update.py target\\update-test\\release\\fermatock.exe <results.json> [screenshot folder]

With a screenshot folder, the screens that show the notice are captured.
"""
import json, os, re, shutil, socket, sqlite3, ssl, subprocess, sys, tempfile, threading, time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import test_floating as ft  # noqa: E402
import test_network as netcheck  # noqa: E402

CFG = (HERE.parent / ".cargo/config.toml").read_text(encoding="utf-8")
REPO, NAME = (re.search(rf'^{k} = "([^"]+)"', CFG, re.M)[1] for k in ("APP_REPO", "APP_NAME"))
VERSION = re.search(r'^version = "([^"]+)"', (HERE.parent / "Cargo.toml").read_text(encoding="utf-8"), re.M)[1]
PATH, MOVED = f"/repos/{REPO}/releases/latest", "/repositories/7/releases/latest"
NEW = "99.1.0"


def release(tag, **more):
    return json.dumps({"url": "https://evil.example/", "html_url": "https://evil.example/", "tag_name": tag, "draft": False, "prerelease": False,
                       "body": "x" * 3000, **more}).encode()


def http(status, body=b"", *headers):
    return "\r\n".join([f"HTTP/1.1 {status}", f"Content-Length: {len(body)}", *headers, "", ""]).encode() + body


class Fake:
    """A fake GitHub. answer(path) gives the bytes to send; None means do not answer. Received requests collect in got."""

    def __init__(self, answer, tls=None):
        self.answer, self.tls, self.got, self.conns = answer, tls, [], 0
        self.sock = socket.create_server(("127.0.0.1", 0))
        self.port = self.sock.getsockname()[1]
        self.url = f"https://localhost:{self.port}" if tls else f"http://127.0.0.1:{self.port}"
        threading.Thread(target=self.run, daemon=True).start()

    def run(self):
        while True:
            try:
                c, _ = self.sock.accept()
            except OSError:
                return
            self.conns += 1
            threading.Thread(target=self.serve, args=(c,), daemon=True).start()

    def serve(self, c):
        try:
            c = self.tls.wrap_socket(c, server_side=True) if self.tls else c
            head = b""
            while b"\r\n\r\n" not in head:
                part = c.recv(4096)
                if not part:
                    return
                head += part
            self.got.append(head.decode())
            out = self.answer(head.split()[1].decode())
            if out is None:
                time.sleep(25)
            else:
                c.sendall(out)
        except OSError:
            pass
        finally:
            c.close()


START = threading.Lock()


class App(ft.App):
    def __init__(self, exe, url, data=None, extra=("--tray",), delay=300):
        data = Path(data or tempfile.mkdtemp(prefix="takt-update-"))
        self.opened = data / "opened.txt"
        with START:  # passed through environment variables, so apps are started one at a time
            os.environ.update(TAKT_UPDATE_URL=url, TAKT_UPDATE_DELAY_MS=str(delay), TAKT_UPDATE_OPEN=str(self.opened))
            super().__init__(exe, data, extra)

    def press(self, name):
        seen = []
        for _ in range(90):
            seen.append(self.key("Tab", wait=0.09)["focus"])  # longer than the 0.1 seconds at which the state is written
            if seen[-1].startswith(name):
                time.sleep(0.2)  # look again to see that keyboard focus really stopped there, then press
                if self.state()["focus"].startswith(name):
                    return self.key("Enter", wait=0.3)
        raise RuntimeError(f"could not move keyboard focus to: {name}, passed through: {list(dict.fromkeys(seen))}")

    def settings(self):
        """Opens the Settings screen (if it was open, leaves and opens it again: keyboard focus goes to the top)."""
        for name, page in (("Esc", 0), (",", 2)):
            for _ in range(5):
                if self.state()["page"] == page or self.key(name, wait=0.5)["page"] == page:
                    break
            else:
                raise RuntimeError(f"could not change the screen: {name}")

    def setting(self, key, value=None):
        """Reads a setting from the database file of an app that has exited (no value given), or changes it."""
        db = sqlite3.connect(self.data / "takt.db")
        with db:
            if value is not None:
                db.execute("insert into settings(key,value) values(?,?) on conflict(key) do update set value=excluded.value", (key, value))
            got = db.execute("select value from settings where key=?", (key,)).fetchone()
        db.close()
        return got[0] if got else ""


def main():
    exe, dest = sys.argv[1], sys.argv[2]
    shots = Path(sys.argv[3]) if len(sys.argv) > 3 else None
    res, info = [], {}

    def check(name, ok, got=""):
        res.append({"name": name, "ok": bool(ok), "got": "" if ok else str(got)})
        print("PASS" if ok else "FAIL", name, "" if ok else got, flush=True)

    # 1) One app per answer: whether it is accepted as a new version, and how many requests are made.
    #    The app must respond at once even while it is asking.
    ok = http("200 OK", release("v" + NEW))
    other = Fake(lambda p: ok)
    CASES = {  # name: (answer, version to announce, number of requests)
        "newer version": (lambda f, p: ok, NEW, 1),
        "tag without v": (lambda f, p: http("200 OK", release(NEW)), NEW, 1),
        "same version": (lambda f, p: http("200 OK", release("v" + VERSION)), "", 1),
        "older version": (lambda f, p: http("200 OK", release("v0.0.1")), "", 1),
        "prerelease": (lambda f, p: http("200 OK", release("v" + NEW, prerelease=True)), "", 1),
        "draft": (lambda f, p: http("200 OK", release("v" + NEW, draft=True)), "", 1),
        "prerelease tag": (lambda f, p: http("200 OK", release(f"v{NEW}-beta.1")), "", 1),
        "404": (lambda f, p: http("404 Not Found", b'{"message":"Not Found"}'), "", 1),
        "rate limit 403": (lambda f, p: http("403 rate limit exceeded", b"{}", "x-ratelimit-remaining: 0"), "", 1),
        "rate limit 429": (lambda f, p: http("429 Too Many Requests", b"{}", "retry-after: 1"), "", 1),
        "server error 500": (lambda f, p: http("500 Oops", release("v" + NEW)), "", 1),
        "no answer (slow response)": (lambda f, p: None, "", 1),
        "broken JSON": (lambda f, p: http("200 OK", release("v" + NEW)[:-20]), "", 1),
        "HTML": (lambda f, p: http("200 OK", b"<html>v99.1.0</html>"), "", 1),
        "truncated answer": (lambda f, p: ok[:-500], "", 1),
        "answer too long": (lambda f, p: http("200 OK", release("v" + NEW, body="x" * (1 << 20))), "", 1),
        "renamed repository": (lambda f, p: ok if p == MOVED else http("301 Moved Permanently", b"", f"Location: {f.url}{MOVED}"), NEW, 2),
        "redirect to another server": (lambda f, p: http("302 Found", b"", f"Location: {other.url}{MOVED}"), "", 1),
        "endless redirect": (lambda f, p: http("302 Found", b"", f"Location: {f.url}{PATH}"), "", 3),
    }

    def case(item):
        name, (answer, want, asks) = item
        f = Fake(lambda p: answer(f, p))
        a = App(exe, f.url)
        try:
            a.until(lambda s: len(f.got) >= asks, 6)
            t = time.time()
            a.cmd("toggle", 0)
            moved = a.until(lambda s: s["status"] == "running", 3)["status"] == "running" and time.time() - t < 2
            time.sleep(1.5)
            a.cmd("toggle", 0.2)
            t = time.time()
            a.quit()
            took = time.time() - t
            tag = a.setting("update.latest").removeprefix("v")
            shown = "" if tag in (VERSION, "0.0.1") else tag
            return name, shown == want and len(f.got) == asks and moved and took < 3, [tag, len(f.got), moved, round(took, 1)], f.got
        finally:
            if a.p.poll() is None:
                a.close()
            f.sock.close()

    with ThreadPoolExecutor(5) as pool:
        for name, good, detail, got in pool.map(case, CASES.items()):
            check(name, good, detail)
            if name == "newer version":
                info["request"] = got[0]
    check("the other server in the redirect is not asked", not other.got, other.got)
    lines = info["request"].strip().split("\r\n")
    head = dict(x.split(": ", 1) for x in lines[1:])
    check("only the app name and the accepted format are sent",
          lines[0] == f"GET {PATH} HTTP/1.1" and head.pop("User-Agent") == NAME and set(head) <= {"Host", "Accept", "Connection"}, lines)

    # 2) Interface: arrives during focus → shown after it ends → open → skip → check now
    def shot(a, name):
        if shots:
            from test_motion import grab
            shots.mkdir(parents=True, exist_ok=True)
            time.sleep(0.7)
            grab(a.hwnd).save(shots / f"{name}.png")

    tag = ["v" + NEW]
    focusing = threading.Event()  # answer only after seeing that the focus session has started
    f = Fake(lambda p: focusing.wait(7) and http("200 OK", release(tag[0])))
    a = App(exe, f.url, extra=("--demo", "--theme", "light"))
    a.key("Space", wait=0.1)
    a.until(lambda s: s["status"] == "running" and f.got, 6)
    focusing.set()
    time.sleep(1)
    s = a.state()
    check("not shown if it arrives during a focus session", s["status"] == "running" and len(f.got) == 1 and s["update"]["found"] == "", s["update"])
    front = ft.kt.u32.GetForegroundWindow()
    a.key("r", wait=0.4)
    a.press("버리기")
    s = a.until(lambda s: s["update"]["found"], 3)
    check("shown when the focus session ends (no notice, no sound, window not brought to the front)",
          s["update"]["found"] == NEW and not s["notice"] and s["sounds_played"] == 0
          and ft.kt.u32.GetForegroundWindow() == front, [s["update"], s["notice"], s["sounds_played"]])
    shot(a, "update-dot")
    a.settings()
    shot(a, "update-found")
    a.press("새 버전")              # notice row: two buttons (Open release page, Skip this version). Enter presses the selected one
    url = a.opened.read_text() if a.opened.exists() else ""
    check("the address opened is that version in the configured repository", url == f"https://github.com/{REPO}/releases/tag/v{NEW}", url)
    s = a.key("→", "Enter", wait=0.3)   # → : to the skip button
    check("skipping removes it and keyboard focus does not stay there",
          s["update"]["found"] == "" and not s["focus"].startswith("새 버전"), [s["update"], s["focus"]])
    a.quit()
    a.setting("update.checked_at", "0")  # as if a day had passed
    a = App(exe, f.url, a.data, extra=("--theme", "light"))
    a.until(lambda s: len(f.got) >= 2, 5)
    time.sleep(0.7)
    s = a.state()
    check("a skipped version stays quiet when asked again", len(f.got) == 2 and s["update"]["found"] == "", [len(f.got), s["update"]])
    tag[0] = "v99.2.0"
    a.settings()
    a.press("지금 확인")
    s = a.until(lambda s: s["update"]["found"], 5)
    check("Check now: a newer version", s["update"]["found"] == "99.2.0" and len(f.got) == 3, [s["update"], len(f.got)])
    a.settings()
    tag[0] = "v" + VERSION
    a.press("지금 확인")
    s = a.until(lambda s: s["update"]["answer"] == "UpToDate", 5)
    check("Check now: up to date", s["update"] == {"on": True, "found": "", "answer": "UpToDate"}, s["update"])
    shot(a, "update-settings")
    f.sock.close()
    a.settings()
    a.press("지금 확인")
    s = a.until(lambda s: s["update"]["answer"] == "Failed", 20)
    check("no internet: one line on the Settings screen, only when asked by hand", s["update"]["answer"] == "Failed" and not s["notice"], s["update"])
    a.quit()

    # 3) On: only the one configured host. Off: zero sockets and zero network DLLs
    def seen_by(a, secs):
        r = netcheck.watch(secs, only={a.p.pid})
        return {"remotes": r["remotes"], "sockets": len(r["sockets"]), "dlls": sorted(r["loaded"])}

    f = Fake(lambda p: None)
    on = App(exe, f.url, delay=1500)
    info["on"] = seen_by(on, 4)
    check("on: only the one configured host", info["on"]["remotes"] == [f"127.0.0.1:{f.port}"] and len(f.got) == 1, [info["on"], len(f.got)])
    on.quit()
    on.setting("update.on", "0")
    on.setting("update.checked_at", "0")
    off = App(exe, f.url, on.data, extra=("--page", "2"))
    off.key("Tab", "Tab")
    info["off"] = seen_by(off, 6)
    check("off: 0 connections, 0 network DLLs", info["off"] == {"remotes": [], "sockets": 0, "dlls": []} and len(f.got) == 1,
          [info["off"], len(f.got)])
    off.quit()

    # 4) With an untrusted certificate, no request is sent
    openssl = shutil.which("openssl") or r"C:\Program Files\Git\mingw64\bin\openssl.exe"
    d = Path(tempfile.mkdtemp(prefix="takt-update-tls-"))
    subprocess.run([openssl, "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", str(d / "k.pem"), "-out", str(d / "c.pem"), "-days", "2", "-subj", "/CN=localhost"],
                   check=True, capture_output=True)
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.load_cert_chain(d / "c.pem", d / "k.pem")
    f = Fake(lambda p: ok, tls=ctx)
    a = App(exe, f.url)
    a.until(lambda s: f.conns, 6)
    time.sleep(1.5)
    s = a.state()
    check("untrusted certificate: no request is sent", f.conns and not f.got and s["update"]["found"] == "", [f.conns, f.got, s["update"]])
    a.quit()

    out = {"exe": exe, "when": time.strftime("%Y-%m-%d %H:%M:%S"), "passed": sum(r["ok"] for r in res), "total": len(res), "checks": res, **info}
    Path(dest).parent.mkdir(parents=True, exist_ok=True)
    Path(dest).write_text(json.dumps(out, ensure_ascii=False, indent=1), encoding="utf-8")
    print(f"{out['passed']}/{out['total']}")
    sys.exit(out["passed"] != out["total"])


if __name__ == "__main__":
    main()
