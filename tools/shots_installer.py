"""Screenshots of the install and uninstall pages, with a check for clipping: builds an installer with a test app ID, name
and folder, clicks through it in each language, and removes it. It runs on a separate, invisible desktop, so it does not use
the user's screen, mouse or keyboard. Buttons are pressed only by messages sent to the installer window.

    py -3 tools/shots_installer.py <ISCC.exe> <fermatock.exe> <screenshot folder> [modes=system,100] [languages=ko,en,ja,zh-CN,zh-TW]

Modes (Windows settings are not changed)
- system: the display scaling this PC has now.
- 100: gives only the test installer the "DPI-unaware program" compatibility setting, so it runs at 100% scaling.
- 125, 150, 175: at 100% scaling, enlarges only the font and the layout by that much. This shows where text and buttons end up,
  but check boxes keep their 100% size, so the check boxes of that scaling are not verified.

Checks (on failure the exit code is 1)
- A control counts as clipped when something is drawn right at the left, right or bottom edge of a check box list, at the right
  (when it has one line) or bottom edge of a text control, or at either inner end of a button.
- Text controls, lists and buttons that overlap each other fail. So does anything that extends outside the window.
- For each language every expected page must appear (additional tasks, progress, finished, the notice when the app cannot be
  closed, and uninstall confirmation, progress and done).
Message boxes that Windows draws itself (uninstall confirmation, uninstall done) are only captured. Look at the images at
their original size, not scaled down.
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
# Makes only the test installer run slowly so that the progress page can be captured.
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
    """Starts a program on that desktop. Its children appear on the same desktop."""
    si, pi = STARTUPINFO(), PROCESS_INFORMATION()
    si.cb, si.desktop = ctypes.sizeof(si), "WinSta0\\" + desktop
    block = ctypes.create_unicode_buffer("".join(f"{k}={v}\0" for k, v in sorted(env.items(), key=lambda x: x[0].upper())) + "\0")
    line = ctypes.create_unicode_buffer(subprocess.list2cmdline([str(a) for a in args]))
    if not k32.CreateProcessW(None, line, None, None, False, 0x400, block, None, ctypes.byref(si), ctypes.byref(pi)):  # UNICODE_ENVIRONMENT
        raise ctypes.WinError(ctypes.get_last_error())
    return pi.pid


def children(hwnd):
    """The text, list and button controls among the visible child windows: (class, text, position within the window image, hwnd, parent)"""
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
    """Descriptions of whatever is clipped or overlapping."""
    px, bad = img.load(), []

    def plain(points):
        """Is that line a single color (no text or box touching it)?"""
        colors = [px[p] for p in points]
        return all(max(c[i] for c in colors) - min(c[i] for c in colors) < 24 for i in range(3))

    for cls, text, (l, t, r, b), _ in kids:
        name = f"{cls} {text[:30]!r}"
        if l < 0 or t < 0 or r > img.width or b > img.height:
            bad.append(f"{name}: extends outside the window")
            continue
        sides = {}
        if cls in ("TNewCheckListBox", "TNewStaticText"):
            sides = {"right": [(r - 1, y) for y in range(t, b)], "bottom": [(x, b - 1) for x in range(l, r)]}
            if cls == "TNewCheckListBox":
                sides["left"] = [(l, y) for y in range(t, b)]
            else:
                ink = [not plain([(x, y) for x in range(l, r)]) for y in range(t, b)]
                if sum(a and not c for a, c in zip(ink, [False, *ink])) > 1:  # wrapped text may end exactly at the edge of the control
                    del sides["right"]
        elif cls == "TNewButton":
            m = (b - t) // 6  # inside the border
            sides = {"left": [(l + m, y) for y in range(t + m, b - m)], "right": [(r - 1 - m, y) for y in range(t + m, b - m)]}
        bad += [f"{name}: clipped at the {side} edge" for side, line in sides.items() if not plain(line)]
    for i, a in enumerate(kids):
        for c in kids[i + 1:]:
            (l, t, r, b), (l2, t2, r2, b2) = a[2], c[2]
            if min(r, r2) > max(l, l2) and min(b, b2) > max(t, t2):
                bad.append(f"{a[0]} {a[1][:30]!r} and {c[0]} {c[1][:30]!r} overlap")
    return bad


def page_of(window, kids, removing, stuck):
    kinds = {k[0] for k in kids}
    if window["class"] == WIZARD:
        # progress bar → installing; list and two buttons → tasks; list and one button → finished
        n = sum(k[0] == "TNewButton" for k in kids)
        if "TNewProgressBar" in kinds:
            return "installing"
        if "TNewCheckListBox" in kinds:
            return "tasks" if n > 1 else "finished"
        # Capture only after the notice text has appeared, not just the two title lines
        # (the installer waits 15 seconds for the app to exit).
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
        print("FAIL" if bad else "PASS", self.mode, self.lang, page, f"{img.width}x{img.height}", *bad, sep="  ", flush=True)

    def follow(self, args, env, last, removing=False, stuck=False, secs=90):
        """Starts it, captures each new page, and clicks forward until the page named by last appears."""
        pid, end = start(self.desktop, args, env), time.time() + secs
        try:
            while time.time() < end:
                # The uninstaller copies itself to the temp folder, starts that copy and exits first,
                # so windows are searched on this whole desktop.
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
                    elif page == "uninstall-ask":  # the first button is "Yes"
                        click(next(k[3] for k in kids if k[0] == "Button"))
                time.sleep(0.05)
        finally:
            sl.kill_tree(pid)  # ended on the last page, so the app is never started
            for p in {w["pid"] for w in desktop_windows(False)}:  # this desktop holds only what this test started
                sl.kill_tree(p)


def desktop_windows(visible=True):
    pids = {p for p, (_, exe) in sl.snapshot().items() if exe.lower().endswith((".tmp", ".exe"))}
    return [w for w in sl.windows(pids, visible) if w["class"] in (WIZARD, UNINSTALL, DIALOG)]


def build(iscc, exe, tmp, mode):
    """The test installer. Includes setup.iss as it is and appends only what the test needs."""
    font = f"[LangOptions]\nDialogFontSize={round(9 * int(mode) / 100)}\nWelcomeFontSize={round(14 * int(mode) / 100)}\n" if mode in ("125", "150", "175") else ""
    iss = tmp / f"shots-{mode}.iss"
    root = HERE.parent / "installer"
    iss.write_text(f'#include "{root / "setup.iss"}"\n[Setup]\nSourceDir={root}\n{font}{SLOW}', encoding="utf-8-sig")
    subprocess.run([iscc, "/Q", f"/DAppGuid={str(uuid.uuid4()).upper()}", f"/DAppTitle={TITLE}", f"/DDirName={sl.APP_NAME}-shots", f"/DExe={Path(exe).resolve()}",
                    f"/DOutDir={tmp}", f"/DOutName=shots-{mode}", f"/DExtraArgs=--data {tmp / 'data'}", str(iss)], check=True)
    return next(tmp.glob(f"shots-{mode}-*.exe"))


def main():
    sys.stdout.reconfigure(errors="backslashreplace")  # Chinese characters missing from the console code page
    iscc, exe, out = sys.argv[1:4]
    modes = (sys.argv[4] if len(sys.argv) > 4 else "system,100").split(",")
    langs = sys.argv[5].split(",") if len(sys.argv) > 5 else sl.LANGS
    out = Path(out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    tmp = Path(tempfile.mkdtemp(prefix="takt-instshot-"))
    target, desktop = tmp / "app", f"takt-shots-{os.getpid()}"
    handle = u32.CreateDesktopW(desktop, None, None, 0, 0x10000000, None)
    if not handle or not u32.SetThreadDesktop(handle):
        sys.exit("Could not create a separate desktop")
    from test_system import instance_pipe
    mutex = "Local\\" + instance_pipe(tmp / "data" / "takt.db").split("\\")[-1].rsplit(".s", 1)[0]
    failed = []
    for mode in modes:
        inst = build(iscc, exe, tmp, mode)
        env = dict(os.environ, TAKT_AUTOSTART_KEY=KEY, TAKT_SILENT="1", TEMP=str(tmp / "temp"), TMP=str(tmp / "temp"))
        (tmp / "temp").mkdir(exist_ok=True)  # so that files left by an installer killed midway are deleted too
        if mode != "system":
            env["__COMPAT_LAYER"] = "DPIUNAWARE"
        # The capturing side must see the same scaling for coordinates and image to match (-1: DPI unaware, -4: per monitor).
        u32.SetThreadDpiAwarenessContext(ctypes.c_void_p(-4 if mode == "system" else -1))
        for lang in langs:
            r, args = Run(desktop, out, mode, lang), [inst, f"/LANG={lang.replace('-', '_')}", f"/DIR={target}"]
            try:
                # The notice for an app that cannot be closed: hold only the single-instance marker and do not answer.
                # Nothing gets installed.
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
                r.bad.append(f"Pages that did not appear: {sorted(PAGES - r.seen)}")
                print("FAIL", mode, lang, r.bad[-1], flush=True)
            failed += [f"{mode} {lang} {b}" for b in r.bad]
    for k in (KEY + r"\Run", KEY + r"\Approved", KEY):
        try:
            winreg.DeleteKey(winreg.HKEY_CURRENT_USER, k)
        except OSError:
            pass
    print("Left behind:", sorted(x.name for x in target.iterdir()) if target.exists() else "nothing")
    print("Total:", f"FAIL ({len(failed)})" if failed else "PASS", "Log folder:", tmp)
    if not failed:
        shutil.rmtree(tmp, ignore_errors=True)
    sys.exit(bool(failed))


if __name__ == "__main__":
    main()
