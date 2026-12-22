"""설치 프로그램 화면 그림: 시험용 앱 ID·이름·폴더로 설치 파일을 만들어 언어마다 한 번씩 눌러 보고 지운다.
창이 앞으로 나오므로 사용자가 PC를 쓰지 않을 때만 시작한다. 단추는 설치 창에 메시지로만 누른다.

    py -3 tools/installshots.py <ISCC.exe> <fermatock.exe> <그림 폴더> [최대 대기 초=600]
"""
import ctypes, os, subprocess, sys, tempfile, time, uuid
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import mousetest as mt  # noqa: E402
import winproc as sl  # noqa: E402
from motion import grab  # noqa: E402

TITLE = f"{sl.APP_NAME} Test"
u32 = sl.u32


def buttons(hwnd):
    out = []

    @ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)
    def each(h, _):
        cls, txt = ctypes.create_unicode_buffer(64), ctypes.create_unicode_buffer(128)
        u32.GetClassNameW(ctypes.c_void_p(h), cls, 64)
        u32.GetWindowTextW(ctypes.c_void_p(h), txt, 128)
        if cls.value == "TNewButton" and u32.IsWindowVisible(ctypes.c_void_p(h)):
            out.append((txt.value.replace("&", ""), h))
        return True

    u32.EnumChildWindows(ctypes.c_void_p(hwnd), each, None)
    return out


def main():
    iscc, exe, out = sys.argv[1:4]
    out = Path(out)
    tmp = Path(tempfile.mkdtemp(prefix="takt-instshot-"))
    target = tmp / "app"
    subprocess.run([iscc, "/Q", f"/DAppGuid={str(uuid.uuid4()).upper()}", f"/DAppTitle={TITLE}", f"/DDirName={sl.APP_NAME}-shots", f"/DExe={Path(exe).resolve()}",
                    f"/DOutDir={tmp}", "/DOutName=shots", f"/DExtraArgs=--data {tmp / 'data'}", str(HERE.parent / "installer" / "setup.iss")], check=True)
    inst = next(tmp.glob("shots-*.exe"))
    end = time.time() + float(sys.argv[4] if len(sys.argv) > 4 else 600)
    while mt.idle_seconds() < 60:
        if time.time() > end:
            sys.exit("사용자가 PC를 계속 써서 시작하지 않음")
        time.sleep(3)
    for lang in sl.LANGS:
        p = subprocess.Popen([str(inst), f"/LANG={lang.replace('-', '_')}", f"/DIR={target}", "/NOICONS"])
        shown = []
        try:
            t_end = time.time() + 40
            while time.time() < t_end and p.poll() is None:
                pids = [c["pid"] for c in sl.tree(p.pid)]
                w = next((w for w in sl.windows(pids) if w["class"] == "TWizardForm"), None)
                bs = buttons(w["hwnd"]) if w else []
                if not bs:
                    time.sleep(0.2)
                    continue
                time.sleep(0.5)
                names = [b[0] for b in bs]
                if names not in shown and u32.IsWindowEnabled(ctypes.c_void_p(bs[0][1])):
                    shown.append(names)
                    grab(w["hwnd"]).save(out / f"{lang}-setup-{len(shown)}.png")
                    print(lang, names, flush=True)
                finish = next((h for n, h in bs if any(x in n for x in ("Finish", "종료", "완료", "完了", "完成"))), None)
                if finish:
                    break
                go = next((h for n, h in bs if any(x in n for x in ("Next", "Install", "다음", "설치", "次へ", "インストール", "下一步", "安装", "安裝"))), None)
                if go:
                    u32.PostMessageW(ctypes.c_void_p(go), 0x00F5, 0, 0)  # BM_CLICK
                time.sleep(0.5)
        finally:
            sl.kill_tree(p.pid)  # 마지막 화면에서 끝내므로 앱은 실행되지 않는다
            un = target / "unins000.exe"
            if un.exists():
                subprocess.run([str(un), "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"], timeout=60)
                time.sleep(2)
    print("남은 것:", sorted(x.name for x in target.iterdir()) if target.exists() else "없음")


if __name__ == "__main__":
    main()
