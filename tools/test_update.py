"""새 버전 알림 시험: 이 PC 안의 가짜 GitHub에 실제 fermatock.exe가 무엇을 묻고, 답에 따라 무엇을 보이는지 본다. 약 1분.
진짜 GitHub에는 묻지 않고, 브라우저도 열지 않는다(열 주소를 파일에 적게 한다). 창 메시지는 자기가 띄운 창에만 보낸다.

배포판에는 다른 서버로 돌리는 길이 없으므로, 시험용으로 따로 빌드한 실행 파일을 쓴다:

    cargo build --release -p takt-app --features update-test --target-dir target\\update-test
    py -3 tools/test_update.py target\\update-test\\release\\fermatock.exe <결과.json> [그림 폴더]

그림 폴더를 주면 알림이 뜬 화면을 찍는다.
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
    """가짜 GitHub. answer(경로)가 보낼 바이트, None이면 답하지 않는다. got에 받은 요청이 쌓인다."""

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
        with START:  # 환경 변수로 넘기므로 띄우는 동안은 하나씩
            os.environ.update(TAKT_UPDATE_URL=url, TAKT_UPDATE_DELAY_MS=str(delay), TAKT_UPDATE_OPEN=str(self.opened))
            super().__init__(exe, data, extra)

    def press(self, name):
        seen = []
        for _ in range(90):
            seen.append(self.key("Tab", wait=0.09)["focus"])  # 상태가 적히는 0.1초보다 길게
            if seen[-1].startswith(name):
                time.sleep(0.2)  # 포커스가 정말 거기 멈췄는지 다시 보고 누른다
                if self.state()["focus"].startswith(name):
                    return self.key("Enter", wait=0.3)
        raise RuntimeError(f"포커스를 옮기지 못함: {name}, 지나온 곳: {list(dict.fromkeys(seen))}")

    def settings(self):
        """설정 화면을 연다(열려 있었으면 나갔다가 다시: 포커스가 맨 위로 간다)."""
        for name, page in (("Esc", 0), (",", 2)):
            for _ in range(5):
                if self.state()["page"] == page or self.key(name, wait=0.5)["page"] == page:
                    break
            else:
                raise RuntimeError(f"화면을 옮기지 못함: {name}")

    def setting(self, key, value=None):
        """끝난 앱의 저장 파일에서 설정을 읽거나(값 없음) 바꾼다."""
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
        print("통과" if ok else "실패", name, "" if ok else got, flush=True)

    # 1) 답마다 하나씩: 새 버전으로 받아들이는지, 몇 번 묻는지. 묻는 동안에도 앱은 바로 움직여야 한다.
    ok = http("200 OK", release("v" + NEW))
    other = Fake(lambda p: ok)
    CASES = {  # 이름: (답, 알릴 버전, 묻는 횟수)
        "새 버전": (lambda f, p: ok, NEW, 1),
        "v 없는 태그": (lambda f, p: http("200 OK", release(NEW)), NEW, 1),
        "같은 버전": (lambda f, p: http("200 OK", release("v" + VERSION)), "", 1),
        "옛 버전": (lambda f, p: http("200 OK", release("v0.0.1")), "", 1),
        "미리보기판": (lambda f, p: http("200 OK", release("v" + NEW, prerelease=True)), "", 1),
        "초안": (lambda f, p: http("200 OK", release("v" + NEW, draft=True)), "", 1),
        "미리보기판 태그": (lambda f, p: http("200 OK", release(f"v{NEW}-beta.1")), "", 1),
        "404": (lambda f, p: http("404 Not Found", b'{"message":"Not Found"}'), "", 1),
        "횟수 제한 403": (lambda f, p: http("403 rate limit exceeded", b"{}", "x-ratelimit-remaining: 0"), "", 1),
        "횟수 제한 429": (lambda f, p: http("429 Too Many Requests", b"{}", "retry-after: 1"), "", 1),
        "서버 오류 500": (lambda f, p: http("500 Oops", release("v" + NEW)), "", 1),
        "답 없음(느린 응답)": (lambda f, p: None, "", 1),
        "깨진 JSON": (lambda f, p: http("200 OK", release("v" + NEW)[:-20]), "", 1),
        "HTML": (lambda f, p: http("200 OK", b"<html>v99.1.0</html>"), "", 1),
        "끊긴 답": (lambda f, p: ok[:-500], "", 1),
        "너무 긴 답": (lambda f, p: http("200 OK", release("v" + NEW, body="x" * (1 << 20))), "", 1),
        "이름을 바꾼 저장소": (lambda f, p: ok if p == MOVED else http("301 Moved Permanently", b"", f"Location: {f.url}{MOVED}"), NEW, 2),
        "다른 서버로 넘기기": (lambda f, p: http("302 Found", b"", f"Location: {other.url}{MOVED}"), "", 1),
        "끝없이 넘기기": (lambda f, p: http("302 Found", b"", f"Location: {f.url}{PATH}"), "", 3),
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
            if name == "새 버전":
                info["request"] = got[0]
    check("넘겨진 다른 서버에는 묻지 않음", not other.got, other.got)
    lines = info["request"].strip().split("\r\n")
    head = dict(x.split(": ", 1) for x in lines[1:])
    check("보내는 것은 앱 이름과 받을 형식뿐", lines[0] == f"GET {PATH} HTTP/1.1" and head.pop("User-Agent") == NAME and set(head) <= {"Host", "Accept", "Connection"}, lines)

    # 2) 화면: 집중 중 도착 → 끝난 뒤 보임 → 열기 → 건너뛰기 → 지금 확인
    def shot(a, name):
        if shots:
            from test_motion import grab
            shots.mkdir(parents=True, exist_ok=True)
            time.sleep(0.7)
            grab(a.hwnd).save(shots / f"{name}.png")

    tag = ["v" + NEW]
    focusing = threading.Event()  # 집중이 시작된 것을 본 뒤에 답한다
    f = Fake(lambda p: focusing.wait(7) and http("200 OK", release(tag[0])))
    a = App(exe, f.url, extra=("--demo", "--theme", "light"))
    a.key("Space", wait=0.1)
    a.until(lambda s: s["status"] == "running" and f.got, 6)
    focusing.set()
    time.sleep(1)
    s = a.state()
    check("집중 중에 도착하면 보이지 않음", s["status"] == "running" and len(f.got) == 1 and s["update"]["found"] == "", s["update"])
    front = ft.kt.u32.GetForegroundWindow()
    a.key("r", wait=0.4)
    a.press("버리기")
    s = a.until(lambda s: s["update"]["found"], 3)
    check("집중이 끝나면 보임(안내 줄·소리·창 앞으로 나오기 없음)", s["update"]["found"] == NEW and not s["notice"] and s["sounds_played"] == 0
          and ft.kt.u32.GetForegroundWindow() == front, [s["update"], s["notice"], s["sounds_played"]])
    shot(a, "update-dot")
    a.settings()
    shot(a, "update-found")
    a.press("새 버전")              # 알림 줄: 단추 둘(릴리스 페이지 열기, 이 버전 건너뛰기). Enter는 고른 단추
    url = a.opened.read_text() if a.opened.exists() else ""
    check("여는 주소는 정한 저장소의 그 버전", url == f"https://github.com/{REPO}/releases/tag/v{NEW}", url)
    s = a.key("→", "Enter", wait=0.3)   # → : 건너뛰기 단추로
    check("건너뛰면 사라지고 포커스도 남지 않음", s["update"]["found"] == "" and not s["focus"].startswith("새 버전"), [s["update"], s["focus"]])
    a.quit()
    a.setting("update.checked_at", "0")  # 하루가 지난 것처럼
    a = App(exe, f.url, a.data, extra=("--theme", "light"))
    a.until(lambda s: len(f.got) >= 2, 5)
    time.sleep(0.7)
    s = a.state()
    check("건너뛴 버전은 다시 물어도 조용함", len(f.got) == 2 and s["update"]["found"] == "", [len(f.got), s["update"]])
    tag[0] = "v99.2.0"
    a.settings()
    a.press("지금 확인")
    s = a.until(lambda s: s["update"]["found"], 5)
    check("지금 확인: 더 새로운 버전", s["update"]["found"] == "99.2.0" and len(f.got) == 3, [s["update"], len(f.got)])
    a.settings()
    tag[0] = "v" + VERSION
    a.press("지금 확인")
    s = a.until(lambda s: s["update"]["answer"] == "UpToDate", 5)
    check("지금 확인: 최신 버전", s["update"] == {"on": True, "found": "", "answer": "UpToDate"}, s["update"])
    shot(a, "update-settings")
    f.sock.close()
    a.settings()
    a.press("지금 확인")
    s = a.until(lambda s: s["update"]["answer"] == "Failed", 20)
    check("인터넷 없음: 직접 물었을 때만 설정 화면에 한 줄", s["update"]["answer"] == "Failed" and not s["notice"], s["update"])
    a.quit()

    # 3) 켜면 정한 곳 하나, 끄면 소켓도 네트워크 DLL도 0
    def seen_by(a, secs):
        r = netcheck.watch(secs, only={a.p.pid})
        return {"remotes": r["remotes"], "sockets": len(r["sockets"]), "dlls": sorted(r["loaded"])}

    f = Fake(lambda p: None)
    on = App(exe, f.url, delay=1500)
    info["on"] = seen_by(on, 4)
    check("켜면 정한 곳 하나에만", info["on"]["remotes"] == [f"127.0.0.1:{f.port}"] and len(f.got) == 1, [info["on"], len(f.got)])
    on.quit()
    on.setting("update.on", "0")
    on.setting("update.checked_at", "0")
    off = App(exe, f.url, on.data, extra=("--page", "2"))
    off.key("Tab", "Tab")
    info["off"] = seen_by(off, 6)
    check("끄면 접속 0, 네트워크 DLL 0", info["off"] == {"remotes": [], "sockets": 0, "dlls": []} and len(f.got) == 1, [info["off"], len(f.got)])
    off.quit()

    # 4) 믿을 수 없는 인증서면 요청을 보내지 않는다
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
    check("믿을 수 없는 인증서: 요청을 보내지 않음", f.conns and not f.got and s["update"]["found"] == "", [f.conns, f.got, s["update"]])
    a.quit()

    out = {"exe": exe, "when": time.strftime("%Y-%m-%d %H:%M:%S"), "passed": sum(r["ok"] for r in res), "total": len(res), "checks": res, **info}
    Path(dest).parent.mkdir(parents=True, exist_ok=True)
    Path(dest).write_text(json.dumps(out, ensure_ascii=False, indent=1), encoding="utf-8")
    print(f"{out['passed']}/{out['total']}")
    sys.exit(out["passed"] != out["total"])


if __name__ == "__main__":
    main()
