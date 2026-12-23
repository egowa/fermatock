"""설치·제거 화면 그림과 잘림 검사: 시험용 앱 ID·이름·폴더로 설치 파일을 만들어 언어마다 눌러 보고 지운다.
보이지 않는 별도 데스크톱에서 돌므로 사용자의 화면·마우스·키보드를 쓰지 않는다. 단추는 설치 창에 메시지로만 누른다.

    py -3 tools/shots_installer.py <ISCC.exe> <fermatock.exe> <그림 폴더> [방식=system,100] [언어=ko,en,ja,zh-CN,zh-TW]

방식(Windows 설정은 바꾸지 않는다)
- system: 이 PC의 지금 배율 그대로.
- 100: 시험용 설치 프로그램에만 "배율을 모르는 프로그램" 호환 설정을 주어 배율 100%로.
- 125, 150, 175: 배율 100%에서 글꼴과 배치만 그만큼 키운다. 글자와 단추의 자리는 볼 수 있지만 체크 상자 크기는 100% 그대로라,
  그 배율의 체크 상자를 확인한 것은 아니다.

검사(실패하면 끝낼 때 1을 돌려준다)
- 체크 상자 목록의 왼쪽·오른쪽·아래 끝, 글자 칸의 오른쪽(한 줄일 때)·아래 끝, 단추 안쪽 양끝에 그림이 닿아 있으면 잘린 것으로 본다.
- 글자 칸·목록·단추끼리 겹치면 실패. 창 밖으로 나가도 실패.
- 언어마다 정해진 화면(추가 작업, 진행, 끝, 멈춤 안내, 제거 확인·진행·끝)이 모두 나와야 한다.
Windows가 직접 그리는 알림 창(제거 확인, 제거 끝)은 그림만 남긴다. 그림은 줄이지 말고 원래 크기로 본다.
"""
import ctypes, ctypes.wintypes as wt, os, shutil, subprocess, sys, tempfile, time, uuid, winreg
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import winproc as sl  # noqa: E402
from PIL import Image  # noqa: E402

TITLE, KEY = f"{sl.APP_NAME} Test", r"Software\TaktTest-installshots"
u32, k32 = sl.u32, sl.k32
u32.CreateDesktopW.restype = ctypes.c_void_p
u32.SetThreadDesktop.argtypes = [ctypes.c_void_p]
u32.SetThreadDpiAwarenessContext.argtypes = [ctypes.c_void_p]
u32.SetThreadDpiAwarenessContext.restype = ctypes.c_void_p
WIZARD, UNINSTALL, DIALOG = "TWizardForm", "TUninstallProgressForm", "#32770"
LEAVES = ("TNewStaticText", "TNewCheckListBox", "TNewButton", "TNewProgressBar", "TNewRadioButton", "TNewCheckBox", "TNewMemo", "TRichEditViewer")
PAGES = {"tasks", "installing", "finished", "stuck", "uninstall-ask", "uninstalling", "uninstall-done"}
# 진행 화면을 찍을 수 있게 시험용 설치 파일만 천천히 돌게 한다.
SLOW = """
[Code]
<event('CurInstallProgressChanged')>
procedure SlowInstall(Cur, Max: Integer);
begin
  Sleep(60);
end;
"""


class STARTUPINFO(ctypes.Structure):
    _fields_ = [("cb", wt.DWORD), ("r1", wt.LPWSTR), ("desktop", wt.LPWSTR), ("title", wt.LPWSTR)] + [(f"n{i}", wt.DWORD) for i in range(8)] + \
               [("show", wt.WORD), ("r2", wt.WORD), ("r3", ctypes.c_void_p), ("i", wt.HANDLE), ("o", wt.HANDLE), ("e", wt.HANDLE)]


class PROCESS_INFORMATION(ctypes.Structure):
    _fields_ = [("process", wt.HANDLE), ("thread", wt.HANDLE), ("pid", wt.DWORD), ("tid", wt.DWORD)]


def start(desktop, args, env):
    """그 데스크톱에서 프로그램을 띄운다. 자식도 같은 데스크톱에 뜬다."""
    si, pi = STARTUPINFO(), PROCESS_INFORMATION()
    si.cb, si.desktop = ctypes.sizeof(si), "WinSta0\\" + desktop
    block = ctypes.create_unicode_buffer("".join(f"{k}={v}\0" for k, v in sorted(env.items(), key=lambda x: x[0].upper())) + "\0")
    line = ctypes.create_unicode_buffer(subprocess.list2cmdline([str(a) for a in args]))
    if not k32.CreateProcessW(None, line, None, None, False, 0x400, block, None, ctypes.byref(si), ctypes.byref(pi)):  # UNICODE_ENVIRONMENT
        raise ctypes.WinError(ctypes.get_last_error())
    return pi.pid


def children(hwnd):
    """보이는 자식 창 가운데 글자·목록·단추: (종류, 글자, 창 그림 안의 자리, hwnd, 부모)"""
    out, f = [], wt.RECT()
    u32.GetWindowRect(hwnd, ctypes.byref(f))

    @ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)
    def each(h, _):
        cls, txt, r = ctypes.create_unicode_buffer(64), ctypes.create_unicode_buffer(512), wt.RECT()
        u32.GetClassNameW(h, cls, 64)
        u32.GetWindowTextW(h, txt, 512)
        u32.GetWindowRect(h, ctypes.byref(r))
        if u32.IsWindowVisible(h) and r.right > r.left and (cls.value in LEAVES or cls.value == "Button"):
            out.append((cls.value, txt.value.replace("&", ""), (r.left - f.left, r.top - f.top, r.right - f.left, r.bottom - f.top), h))
        return True

    u32.EnumChildWindows(ctypes.c_void_p(hwnd), each, None)
    return out


def clipped(img, kids):
    """잘리거나 겹친 것의 설명 목록."""
    px, bad = img.load(), []

    def plain(points):
        """그 줄이 한 가지 색인가(글자나 상자가 닿아 있지 않은가)."""
        colors = [px[p] for p in points]
        return all(max(c[i] for c in colors) - min(c[i] for c in colors) < 24 for i in range(3))

    for cls, text, (l, t, r, b), _ in kids:
        name = f"{cls} {text[:30]!r}"
        if l < 0 or t < 0 or r > img.width or b > img.height:
            bad.append(f"{name}: 창 밖으로 나감")
            continue
        sides = {}
        if cls in ("TNewCheckListBox", "TNewStaticText"):
            sides = {"오른쪽": [(r - 1, y) for y in range(t, b)], "아래": [(x, b - 1) for x in range(l, r)]}
            if cls == "TNewCheckListBox":
                sides["왼쪽"] = [(l, y) for y in range(t, b)]
            else:
                ink = [not plain([(x, y) for x in range(l, r)]) for y in range(t, b)]
                if sum(a and not c for a, c in zip(ink, [False, *ink])) > 1:  # 여러 줄로 접힌 글은 줄 끝이 칸 끝에 딱 맞을 수 있다
                    del sides["오른쪽"]
        elif cls == "TNewButton":
            m = (b - t) // 6  # 테두리 안쪽
            sides = {"왼쪽": [(l + m, y) for y in range(t + m, b - m)], "오른쪽": [(r - 1 - m, y) for y in range(t + m, b - m)]}
        bad += [f"{name}: {side} 끝에 닿아 잘림" for side, line in sides.items() if not plain(line)]
    for i, a in enumerate(kids):
        for c in kids[i + 1:]:
            (l, t, r, b), (l2, t2, r2, b2) = a[2], c[2]
            if min(r, r2) > max(l, l2) and min(b, b2) > max(t, t2):
                bad.append(f"{a[0]} {a[1][:30]!r}와 {c[0]} {c[1][:30]!r}가 겹침")
    return bad


def page_of(window, kids, removing, stuck):
    kinds = {k[0] for k in kids}
    if window["class"] == WIZARD:
        # 진행 막대 → 진행, 목록과 단추 둘 → 추가 작업, 목록과 단추 하나 → 끝
        n = sum(k[0] == "TNewButton" for k in kids)
        if "TNewProgressBar" in kinds:
            return "installing"
        if "TNewCheckListBox" in kinds:
            return "tasks" if n > 1 else "finished"
        # 제목 두 줄 말고 안내 문구까지 나온 뒤에 찍는다(앱이 끝나기를 15초 기다린다).
        return "stuck" if stuck and sum(k[0] in ("TNewStaticText", "TNewMemo") for k in kids) > 2 else None
    if window["class"] == UNINSTALL:
        return "uninstalling" if "TNewProgressBar" in kinds else None
    if window["class"] == DIALOG and removing:
        return "uninstall-ask" if sum(k[0] == "Button" for k in kids) > 1 else "uninstall-done"
    return None


def click(hwnd):
    u32.PostMessageW(hwnd, 0x00F5, 0, 0)  # BM_CLICK


class Run:
    def __init__(self, desktop, out, mode, lang):
        self.desktop, self.out, self.mode, self.lang = desktop, out, mode, lang
        self.seen, self.bad = set(), []

    def shoot(self, page, hwnd):
        file = self.out / f"{self.mode}-{self.lang}-{page}.png"
        sl.capture(hwnd, file)
        img, kids = Image.open(file).convert("RGB"), children(hwnd)
        self.seen.add(page)
        bad = [] if page in ("uninstall-ask", "uninstall-done") else clipped(img, kids)
        self.bad += [f"{page}: {b}" for b in bad]
        print("실패" if bad else "통과", self.mode, self.lang, page, f"{img.width}x{img.height}", *bad, sep="  ", flush=True)

    def follow(self, args, env, last, removing=False, stuck=False, secs=90):
        """띄우고, 새 화면마다 찍고, last 화면이 나올 때까지 앞으로 누른다."""
        pid, end = start(self.desktop, args, env), time.time() + secs
        try:
            while time.time() < end:
                # 제거 프로그램은 자기를 임시 폴더에 복사해 다시 띄우고 먼저 끝나므로, 창은 이 데스크톱 전체에서 찾는다.
                for w in desktop_windows():
                    kids = children(w["hwnd"])
                    page = page_of(w, kids, removing, stuck)
                    if not page:
                        continue
                    if page not in self.seen:
                        time.sleep(0.15 if page in ("installing", "uninstalling") else 0.6)
                        if page_of(w, children(w["hwnd"]), removing, stuck) != page:
                            continue
                        self.shoot(page, w["hwnd"])
                    if page == last:
                        if page == "uninstall-done":
                            click(next(k[3] for k in kids if k[0] == "Button"))
                            time.sleep(1.5)
                        return
                    if page == "tasks":
                        click(next(k[3] for k in kids if k[0] == "TNewButton"))
                    elif page == "uninstall-ask":  # 첫 단추가 "예"
                        click(next(k[3] for k in kids if k[0] == "Button"))
                time.sleep(0.05)
        finally:
            sl.kill_tree(pid)  # 마지막 화면에서 끝내므로 앱은 실행되지 않는다
            for p in {w["pid"] for w in desktop_windows(False)}:  # 이 데스크톱에는 이 시험이 띄운 것만 있다
                sl.kill_tree(p)


def desktop_windows(visible=True):
    pids = {p for p, (_, exe) in sl.snapshot().items() if exe.lower().endswith((".tmp", ".exe"))}
    return [w for w in sl.windows(pids, visible) if w["class"] in (WIZARD, UNINSTALL, DIALOG)]


def build(iscc, exe, tmp, mode):
    """시험용 설치 파일. setup.iss를 그대로 끼워 넣고 시험에 필요한 것만 덧붙인다."""
    font = f"[LangOptions]\nDialogFontSize={round(9 * int(mode) / 100)}\nWelcomeFontSize={round(14 * int(mode) / 100)}\n" if mode in ("125", "150", "175") else ""
    iss = tmp / f"shots-{mode}.iss"
    root = HERE.parent / "installer"
    iss.write_text(f'#include "{root / "setup.iss"}"\n[Setup]\nSourceDir={root}\n{font}{SLOW}', encoding="utf-8-sig")
    subprocess.run([iscc, "/Q", f"/DAppGuid={str(uuid.uuid4()).upper()}", f"/DAppTitle={TITLE}", f"/DDirName={sl.APP_NAME}-shots", f"/DExe={Path(exe).resolve()}",
                    f"/DOutDir={tmp}", f"/DOutName=shots-{mode}", f"/DExtraArgs=--data {tmp / 'data'}", str(iss)], check=True)
    return next(tmp.glob(f"shots-{mode}-*.exe"))


def main():
    sys.stdout.reconfigure(errors="backslashreplace")  # 콘솔 글자표에 없는 한자
    iscc, exe, out = sys.argv[1:4]
    modes = (sys.argv[4] if len(sys.argv) > 4 else "system,100").split(",")
    langs = sys.argv[5].split(",") if len(sys.argv) > 5 else sl.LANGS
    out = Path(out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    tmp = Path(tempfile.mkdtemp(prefix="takt-instshot-"))
    target, desktop = tmp / "app", f"takt-shots-{os.getpid()}"
    handle = u32.CreateDesktopW(desktop, None, None, 0, 0x10000000, None)
    if not handle or not u32.SetThreadDesktop(handle):
        sys.exit("별도 데스크톱을 만들지 못함")
    from test_system import instance_pipe
    mutex = "Local\\" + instance_pipe(tmp / "data" / "takt.db").split("\\")[-1].rsplit(".s", 1)[0]
    failed = []
    for mode in modes:
        inst = build(iscc, exe, tmp, mode)
        env = dict(os.environ, TAKT_AUTOSTART_KEY=KEY, TAKT_SILENT="1", TEMP=str(tmp / "temp"), TMP=str(tmp / "temp"))
        (tmp / "temp").mkdir(exist_ok=True)  # 도중에 끝낸 설치 프로그램이 남기는 파일도 함께 지워지게
        if mode != "system":
            env["__COMPAT_LAYER"] = "DPIUNAWARE"
        # 찍는 쪽도 같은 배율로 보아야 좌표와 그림이 맞는다(-1: 배율 모름, -4: 모니터마다).
        u32.SetThreadDpiAwarenessContext(ctypes.c_void_p(-4 if mode == "system" else -1))
        for lang in langs:
            r, args = Run(desktop, out, mode, lang), [inst, f"/LANG={lang.replace('-', '_')}", f"/DIR={target}"]
            try:
                # 앱을 끝낼 수 없을 때의 안내: 단일 실행 표식만 쥐고 답하지 않는다. 아무것도 설치되지 않는다.
                h = k32.CreateMutexW(None, False, mutex)
                r.follow(args, env, "stuck", stuck=True)
                k32.CloseHandle(wt.HANDLE(h))
                r.follow(args, env, "finished")
                r.follow([target / "unins000.exe"], env, "uninstall-done", removing=True)
            finally:
                if (target / "unins000.exe").exists():
                    subprocess.run([str(target / "unins000.exe"), "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"], env=env, timeout=60)
                    time.sleep(2)
            if PAGES - r.seen:
                r.bad.append(f"나오지 않은 화면: {sorted(PAGES - r.seen)}")
                print("실패", mode, lang, r.bad[-1], flush=True)
            failed += [f"{mode} {lang} {b}" for b in r.bad]
    for k in (KEY + r"\Run", KEY + r"\Approved", KEY):
        try:
            winreg.DeleteKey(winreg.HKEY_CURRENT_USER, k)
        except OSError:
            pass
    print("남은 것:", sorted(x.name for x in target.iterdir()) if target.exists() else "없음")
    print("전체:", f"실패 {len(failed)}건" if failed else "통과", "기록 폴더:", tmp)
    if not failed:
        shutil.rmtree(tmp, ignore_errors=True)
    sys.exit(bool(failed))


if __name__ == "__main__":
    main()
