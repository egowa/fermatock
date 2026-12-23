"""Keyboard-only test (docs/keyboard.md): sends key messages to the real fermatock.exe and carries the work of every
screen through to the end without the mouse (tasks, History and assigning unassigned records, the confirmation prompt,
Settings, the keyboard shortcuts screen, text fields). It also counts the click sounds of Start and Reset
(TAKT_SILENT is set, so no sound is actually played).

No input device is used (no SendInput): WM_KEYDOWN/WM_CHAR/WM_KEYUP are only posted to the app's own window with
PostMessage, so the user's keyboard, mouse and foreground window are not touched. For the same reason combinations
with Ctrl, Alt or Shift cannot be sent from here (Windows reads the state of the modifier keys from real input only).
Key combinations are checked by the automated test (tests/keyboard.rs) against the same table.
The state is read from the probe file that the app writes (TAKT_PROBE). A temporary data folder for the test is used,
and only the app that this tool started is closed.

    py -3 tools/test_keyboard.py <fermatock.exe> <results.json>
    py -3 tools/hidden.py tools/test_keyboard.py <fermatock.exe> <results.json>    # without putting the window on the screen
"""
import ctypes, json, os, subprocess, sys, tempfile, time
from ctypes import wintypes as wt
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import winproc as sl  # noqa: E402

os.environ["TAKT_VIM"] = "1"  # Vim keys are off in a new database file. The test uses letter keys, so turn them on

u32 = ctypes.windll.user32
u32.PostMessageW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
u32.MapVirtualKeyW.argtypes = [wt.UINT, wt.UINT]
WM_KEYDOWN, WM_KEYUP, WM_CHAR = 0x100, 0x101, 0x102
VK = {"Space": 0x20, "Enter": 0x0D, "Esc": 0x1B, "Tab": 0x09, "Delete": 0x2E, "↑": 0x26, "↓": 0x28, "←": 0x25,
      "→": 0x27, "Home": 0x24, "End": 0x23, "F1": 0x70, "F2": 0x71}
EXT = {"Delete", "↑", "↓", "←", "→", "Home", "End"}
CHAR = {"Space": " ", "Enter": "\r", "Esc": "\x1b", "Tab": "\t"}


def post_key(hwnd, name):
    if name in VK:
        vk = VK[name]
        ch = CHAR.get(name)
    else:
        ch = name
        vk = ord(name.upper()) if name.isalpha() else u32.VkKeyScanW(ord(name)) & 0xFF
    sc = u32.MapVirtualKeyW(vk, 0)
    ext = (1 << 24) if name in EXT else 0
    down = 1 | (sc << 16) | ext
    up = down | (1 << 30) | (1 << 31)
    u32.PostMessageW(hwnd, WM_KEYDOWN, vk, down)
    if ch is not None:
        u32.PostMessageW(hwnd, WM_CHAR, ord(ch), down)
    u32.PostMessageW(hwnd, WM_KEYUP, vk, up & 0xFFFFFFFF)


def post_text(hwnd, text):
    """English letters, digits and spaces only (sent as key messages; Hangul needs an input method and cannot be entered this way)."""
    for c in text:
        post_key(hwnd, "Space" if c == " " else c)
        time.sleep(0.03)


class Run:
    def __init__(self, exe, extra=(), vim=True):
        self.data = Path(tempfile.mkdtemp(prefix="takt-key-"))
        self.probe = self.data / "probe.json"
        env = dict(os.environ, TAKT_PROBE=str(self.probe), TAKT_PROBE_POLL="1", TAKT_SILENT="1", TAKT_VIM="1" if vim else "0")
        self.p = subprocess.Popen([exe, "--data", str(self.data), *extra], env=env)
        self.hwnd = None
        t0 = time.time()
        while time.time() - t0 < 15:
            ws = [w for w in sl.windows([self.p.pid]) if sl.APP_NAME in w["title"]]
            if ws and self.probe.exists():
                self.hwnd = ws[0]["hwnd"]
                break
            time.sleep(0.1)
        if not self.hwnd:
            raise RuntimeError("window not found")
        sl.park(self.hwnd)
        time.sleep(0.8)

    def state(self):
        for _ in range(20):
            try:
                return json.loads(self.probe.read_text(encoding="utf-8"))
            except Exception:
                time.sleep(0.05)
        raise RuntimeError("could not read the probe file")

    def key(self, *names, wait=0.25):
        for n in names:
            post_key(self.hwnd, n)
            time.sleep(0.06)
        time.sleep(wait)
        return self.state()

    def text(self, s, wait=0.3):
        post_text(self.hwnd, s)
        time.sleep(wait)
        return self.state()

    def close(self):
        self.p.kill()
        self.p.wait()


def main():
    exe, out = sys.argv[1], sys.argv[2]
    results = []

    def check(name, ok, detail=""):
        results.append({"step": name, "ok": bool(ok), "detail": detail})
        print(("PASS " if ok else "FAIL ") + name + (f"  ({detail})" if detail else ""))

    def goto(r, row, down="j"):
        """Moves to that row of the Settings screen with keys."""
        s = r.key("Home", wait=0.15)
        for _ in range(40):
            if s["keys"]["setting"]["row"] == row:
                break
            s = r.key(down, wait=0.1)
        return s

    # ---------- Tasks screen, confirmation prompt, keyboard shortcuts screen, Settings (Vim on; the standard keys too) ----------
    r = Run(exe)
    try:
        s = r.state()
        check("Keyboard focus starts on the Start button (docs/behavior.md)", s["focus"].startswith("시작"), s["focus"])
        # One press of Space starts the timer
        s = r.key("Space")
        check("Space → Focus running", s["status"] == "running", s["status"])
        s = r.key("Space")
        check("Space → paused", s["status"] == "paused", s["status"])
        # Vim (on from the start): o → add field, text, Enter, Esc
        s = r.key("o")
        check("o → the Add a task field (Insert)", s["typing"] and "할 일 추가" in s["focus"], s["focus"])
        s = r.text("jkrdo 123 hl")
        check("In a text field, letter keys and digit keys are text: timer, mode and screen unchanged",
              s["status"] == "paused" and s["mode"] == "focus" and s["page"] == 0 and not s["tasks"],
              f"status={s['status']} mode={s['mode']} page={s['page']} field={s['add_text']}")
        s = r.key("Enter")
        s = r.text("mail")
        s = r.key("Enter")
        s = r.text("slides")
        s = r.key("Esc")
        titles = [t["title"] for t in s["tasks"]]
        check("Enter adds; Vim Esc adds the remaining text and leaves the field",
              titles == ["jkrdo 123 hl", "mail", "slides"] and not s["typing"], str(titles))
        s = r.key("j", "j")
        check("j j → cursor on the second row, keyboard focus on that row too",
              s["cursor"] == s["tasks"][1]["id"] and s["focus"] == "할 일: mail", f"{s['cursor']} {s['focus']}")
        s = r.key("Enter")
        check("Enter → picked for this session", s["tasks"][1]["selected"] and s["session_target"].endswith("mail"), s["session_target"])
        s = r.key("i")
        check("i → edit field", s["editing"] and s["typing"], s["focus"])
        s = r.key("End")
        s = r.text(" reply")
        s = r.key("Esc")
        titles = [t["title"] for t in s["tasks"]]
        check("Vim Esc → the edit is saved (docs/behavior.md)", titles[1] == "mail reply" and not s["editing"], str(titles))
        s = r.key("x")
        titles = [t["title"] for t in s["tasks"]]
        check("x → done (leaves the list)", titles == ["jkrdo 123 hl", "slides"] and len(s["done_tasks"]) == 1, str(titles))
        # The button that unfolds the completed tasks is also reached with the up and down keys
        s = r.key("j")
        check("j (below the last task) → the 'Show completed tasks' button",
              s["keys"]["done_cursor"] and s["focus"].startswith("완료한 할 일"), s["focus"])
        s = r.key("Enter")
        check("Enter → the completed tasks unfold", s["show_done"], str(s["show_done"]))
        s = r.key("j")
        check("j → the row of a completed task", s["cursor"] == s["done_tasks"][0]["id"] and s["focus"] == "할 일: mail reply", s["focus"])
        s = r.key("k", "Enter", "k")
        check("k Enter k → folded again, on the last task",
              not s["show_done"] and s["cursor"] == s["tasks"][1]["id"], f"{s['show_done']} {s['focus']}")
        s = r.key("d", "d")
        titles = [t["title"] for t in s["tasks"]]
        check("dd → deleted + undo line", len(titles) == 1 and s["undo"] != "", f"{titles} / {s['undo']}")
        s = r.key("u")
        check("u → undo", len(s["tasks"]) == 2, str([t["title"] for t in s["tasks"]]))
        # Standard keys (they work with Vim on too): ↑ ↓ Home End F2 Delete
        s = r.key("Home")
        check("Home → first row", s["cursor"] == s["tasks"][0]["id"], str(s["cursor"]))
        s = r.key("F2")
        check("F2 → edit field", s["editing"], s["focus"])
        s = r.key("Esc")
        check("Esc (Vim) → saves with nothing changed and leaves",
              not s["editing"] and s["tasks"][0]["title"] == "jkrdo 123 hl", s["tasks"][0]["title"])
        s = r.key("Delete")
        check("Delete → deleted", len(s["tasks"]) == 1 and s["undo"] != "", s["undo"])

        # Confirmation prompt: r → prompt (keyboard focus on Keep going). Left, right and Tab move between the buttons,
        # Enter presses. y discards, n and Esc keep going
        s = r.key("Space")
        s = r.key("r")
        check("r (focus running) → confirmation prompt, keyboard focus on 'Keep going'",
              s["confirm"] != "" and s["focus"].startswith("계속하기"), s["focus"])
        s = r.key("Enter")
        check("Enter → keep going (nothing discarded)", s["confirm"] == "" and s["status"] == "running", s["status"])
        s = r.key("r")
        s = r.key("Esc")
        check("Esc → keep going", s["confirm"] == "" and s["status"] == "running", s["status"])
        s = r.key("r")
        s = r.key("Tab")
        check("Tab in the prompt → to the 'Discard' button", s["focus"].startswith("버리기") and s["keys"]["confirm_discard"], s["focus"])
        s = r.key("Tab")
        check("Tab once more → back to 'Keep going' (it never leaves the two buttons)",
              s["focus"].startswith("계속하기") and not s["keys"]["confirm_discard"], s["focus"])
        s = r.key("→")
        a = s["focus"]
        s = r.key("←")
        check("→ ← move between the buttons", a.startswith("버리기") and s["focus"].startswith("계속하기"), f"{a} / {s['focus']}")
        s = r.key("l")
        a = s["focus"]
        s = r.key("j", "3", ",")
        check("h l move too, and no other key gets through before the answer",
              a.startswith("버리기") and s["confirm"] != "" and s["page"] == 0 and s["mode"] == "focus" and s["focus"].startswith("버리기"),
              f"{a} / page={s['page']} mode={s['mode']} {s['focus']}")
        s = r.key("Enter")
        check("Enter on 'Discard' → discarded (ready), keyboard focus on its default place",
              s["confirm"] == "" and s["status"] == "ready" and s["focus"] != "" and not s["focus"].startswith("버리기"),
              f"{s['status']} {s['focus']}")
        s = r.key("Space", "r", "n")
        check("n → keep going", s["confirm"] == "" and s["status"] == "running", s["status"])
        s = r.key("r", "y")
        check("y → discard", s["confirm"] == "" and s["status"] == "ready", s["status"])

        # Modes: digits 1 2 3 (the left and right arrows move between areas)
        s = r.key("2")
        a = s["mode"]
        s = r.key("3")
        b = s["mode"]
        s = r.key("1")
        check("2 3 1 → short break, long break, focus", (a, b, s["mode"]) == ("short_break", "long_break", "focus"), f"{a} {b} {s['mode']}")

        # Keyboard shortcuts screen
        s = r.key("F1")
        check("F1 → keyboard shortcuts screen, keyboard focus on Close", s["help"] and s["focus"].startswith("닫기"), s["focus"])
        s = r.key("j", "End", "2", "r", ",")
        check("In the shortcuts screen the up and down keys only scroll, other keys are ignored",
              s["help"] and s["status"] == "ready" and s["mode"] == "focus" and s["page"] == 0,
              f"{s['status']} {s['mode']} page={s['page']}")
        s = r.key("Esc")
        check("Esc → shortcuts screen closed", not s["help"], "")

        # Settings: up and down for the row, left and right for the value, Enter and Space to turn on and off
        s = r.key(",")
        check(", → Settings screen, cursor and keyboard focus on the first row (focus length)",
              s["page"] == 2 and s["keys"]["setting"]["row"] == "FocusLen" and s["focus"].startswith("집중 길이"), s["focus"])
        s = r.key("l")
        a = s["keys"]["focus_min"]
        s = r.key("h", "h")
        b = s["keys"]["focus_min"]
        s = r.key("+")
        check("l h h + → focus length 26, 24, 25 minutes",
              (a, b, s["keys"]["focus_min"]) == (26, 24, 25), f"{a} {b} {s['keys']['focus_min']}")
        s = r.key("↓", "j")
        check("↓ j → to the third row (long break length), keyboard focus on that row too",
              s["keys"]["setting"]["row"] == "LongLen" and s["focus"].startswith("긴 휴식 길이"), s["focus"])
        s = goto(r, "AutoBreaks")
        s = r.key("Enter")
        a = s["keys"]["auto_breaks"]
        s = r.key("Space")
        b = s["keys"]["auto_breaks"]
        s = r.key("l")
        c = s["keys"]["auto_breaks"]
        s = r.key("h")
        check("On/off row: Enter on, Space off, l on, h off (the timer is unchanged)",
              (a, b, c, s["keys"]["auto_breaks"]) == (True, False, True, False) and s["status"] == "ready",
              f"{a} {b} {c} {s['keys']['auto_breaks']} {s['status']}")
        s = goto(r, "Theme")
        s = r.key("l", wait=0.5)
        a = s["theme"]
        s = r.key("l", wait=0.5)
        b = s["theme"]
        s = r.key("h", "h", wait=0.5)
        check("Theme row: l l → light, dark; h h → system", (a, b, s["theme"]) == ("light", "dark", "system"), f"{a} {b} {s['theme']}")
        s = goto(r, "Vim")
        s = r.key("Enter")
        a = s["vim"]
        s = r.key("Enter")
        check("Vim row: Enter turns it off and on again", (a, s["vim"]) == (False, True), f"{a} {s['vim']}")
        s = goto(r, "Volume")
        s = r.key("h")
        check("Volume row: h → 60%", s["volume"] == 60, str(s["volume"]))
        s = goto(r, "FocusVoice")
        n0, v0 = s["sounds_played"], s["focus_voice"]
        s = r.key("l")
        a = (s["sounds_played"], s["focus_voice"])
        s = r.key("Enter")
        check("Sound row: l → next sound (played at once), Enter → Play",
              a[0] == n0 + 1 and a[1] != v0 and s["sounds_played"] == n0 + 2, f"{n0},{v0} → {a} → {s['sounds_played']}")
        s = goto(r, "ColorTarget")
        s = r.key("l")
        check("Color target row: l → short break", s["keys"]["setting"]["target"] == 1, str(s["keys"]["setting"]))
        s = r.key("j", "l", "l")
        a = dict(s["keys"]["setting"]), list(s["colors"]["custom"])
        s = r.key("Enter")
        check("Color swatch row: l l selects one, Enter uses that color",
              a[0]["row"] == "ColorPreset" and a[0]["preset"] == 2 and a[1][1] == "" and s["colors"]["custom"][1] != "",
              f"{a} → {s['colors']['custom']}")
        s = r.key("j", "Enter")
        check("Color code row: Enter → into the color code field", s["typing"] and "색 값" in s["focus"], s["focus"])
        s = r.text("336699")
        s = r.key("Enter")
        a = s["colors"]["custom"][1]
        s = r.key("Esc")
        check("Type a color code, Enter → applied; Esc → out of the field, back on the row",
              a == "#336699" and not s["typing"] and s["keys"]["setting"]["row"] == "ColorValue" and "색 값" in s["focus"],
              f"{a} {s['focus']}")
        s = r.key("l", "Enter")
        check("Color code row: l goes to the 'Default' button, Enter → only that color back to default",
              s["colors"]["custom"][1] == "", str(s["colors"]["custom"]))
        s = r.key("End")
        a = s["focus"]
        s = r.key("Enter")
        check("End → last row (About), Enter → About screen", s["page"] == 3 and "정보" in a, f"{a} page={s['page']}")
        s = r.key("j", "j")
        s = r.key("Esc")
        check("Esc → Tasks screen", s["page"] == 0, str(s["page"]))
        s = r.key(",")
        check("Reopening Settings puts the cursor on the row last viewed",
              s["keys"]["setting"]["row"] == "About", s["keys"]["setting"]["row"])
        # Tab in Settings: one stop per row (it does not stop at every button inside a row)
        s = r.key("Home")
        seen = []
        for _ in range(4):
            s = r.key("Tab", wait=0.12)
            seen.append(s["keys"]["setting"]["row"])
        check("In Settings, Tab also moves from row to row", seen == ["ShortLen", "LongLen", "Interval", "AutoBreaks"], str(seen))
        s = r.key("Esc")

        # One round of the Tab order (without an input device)
        seen = []
        for _ in range(22):
            s = r.key("Tab", wait=0.12)
            seen.append(s["focus"])
        check("Tab goes all the way around the screen",
              "할 일 추가 (Enter)" in " ".join(seen) and any(x.startswith("시작") or x.startswith("일시정지") for x in seen), " → ".join(seen))
        r.key("Esc", "Esc")
    finally:
        r.close()

    # ---------- History screen: assigning unassigned records to tasks (Vim keys) ----------
    r = Run(exe, ["--demo"])
    try:
        s = r.state()
        un0 = s["unassigned"]
        s = r.key("l")
        check("l → Unassigned area, cursor and keyboard focus on the first record",
              s["page"] == 1 and s["keys"]["unassigned_only"] and s["records"] and s["keys"]["record_cursor"] == s["records"][0]["id"] and s["focus"].startswith("기록:"),
              f"page={s['page']} {s['focus']}")
        s = r.key("j")
        a = s["keys"]["record_cursor"]
        s = r.key("k")
        check("j k → move between records",
              len(s["records"]) < 2 or (a == s["records"][1]["id"] and s["keys"]["record_cursor"] == s["records"][0]["id"]),
              f"{a} {s['keys']['record_cursor']}")
        s = r.key("Enter", wait=0.4)
        asg = s["keys"]["assign"]
        check("Enter → the Choose a task list (starts on the first row)",
              asg is not None and asg["pick"] == 0 and len(asg["rows"]) >= 2, str(asg))
        s = r.key("Space", "l", "2")
        check("Other keys are ignored while choosing",
              s["keys"]["assign"] is not None and s["status"] == "ready" and s["mode"] == "focus" and s["keys"]["unassigned_only"],
              f"{s['status']} {s['mode']}")
        s = r.key("j")
        want = s["keys"]["assign"]["rows"][1]
        check("j → second task", s["keys"]["assign"]["pick"] == 1, str(s["keys"]["assign"]["pick"]))
        s = r.key("Enter", wait=0.4)
        check("Enter → assigned to that task (one fewer unassigned, the list closes)",
              s["unassigned"] == un0 - 1 and s["keys"]["assign"] is None, f"unassigned {un0}→{s['unassigned']}")
        check("Keys still work after assigning (keyboard focus on the next record or the Start button)",
              s["focus"].startswith("기록:") or s["focus"].startswith("시작"), s["focus"])
        if s["records"]:
            s = r.key("Enter", wait=0.4)
            asg = s["keys"]["assign"]
            check("Enter again → starts on the task just assigned", asg is not None and asg["rows"][asg["pick"]] == want, f"{asg} / {want}")
            s = r.key("Esc")
            check("Esc → only the list closes (still on the History screen)",
                  s["keys"]["assign"] is None and s["page"] == 1, f"page={s['page']}")
        s = r.key("l")
        check("l → All records area",
              s["page"] == 1 and not s["keys"]["unassigned_only"] and len(s["records"]) >= 2, f"{len(s['records'])} rows")
        n = len(s["records"])
        assigned = next((i for i, x in enumerate(s["records"]) if x["task"] != "미할당"), None)
        s = r.key("Home")
        for _ in range(assigned or 0):
            s = r.key("j", wait=0.1)
        s = r.key("Enter", wait=0.4)
        asg = s["keys"]["assign"]
        check("Enter on an assigned record → 'Unassign' at the very end of the list",
              asg is not None and asg["rows"][-1] == "할당 해제", str(asg and asg["rows"][-3:]))
        un1 = s["unassigned"]
        s = r.key("End", "Enter", wait=0.4)
        check("End Enter → unassigned (one more unassigned)",
              s["unassigned"] == un1 + 1 and len(s["records"]) == n, f"unassigned {un1}→{s['unassigned']}")
        s = r.key("d", "d")
        check("dd → record deleted + undo line", len(s["records"]) == n - 1 and s["undo"] != "", s["undo"])
        s = r.key("u")
        check("u → undo", len(s["records"]) == n, f"{len(s['records'])} rows")
        s = r.key("l")
        a = (s["page"], s["keys"]["unassigned_only"])
        s = r.key("h")
        b = (s["page"], s["keys"]["unassigned_only"])
        s = r.key("h")
        c = s["page"]
        s = r.key("h")
        check("l (stops at the end) h h h → All, Unassigned, Tasks, Tasks",
              (a, b, c, s["page"]) == ((1, False), (1, True), 0, 0) and s["mode"] == "focus", f"{a} {b} {c} {s['page']} {s['mode']}")
    finally:
        r.close()

    # ---------- The same work with the standard keys only (Vim off) ----------
    r = Run(exe, ["--demo"], vim=False)
    try:
        s = r.state()
        un0 = s["unassigned"]
        s = r.key("l", "j", "x", ",")
        check("With Vim off, letter keys do nothing",
              s["page"] == 0 and s["cursor"] == -1 and not s["done_tasks"] or s["page"] == 0 and s["cursor"] == -1,
              f"page={s['page']} cursor={s['cursor']}")
        s = r.key("→")
        check("→ → Unassigned area, cursor on the first record",
              s["page"] == 1 and s["keys"]["unassigned_only"] and s["keys"]["record_cursor"] == s["records"][0]["id"], s["focus"])
        s = r.key("↓", "Enter", wait=0.4)
        s = r.key("↓", "Enter", wait=0.4)
        check("↓ Enter ↓ Enter → the second record is assigned to the second task",
              s["unassigned"] == un0 - 1 and s["keys"]["assign"] is None, f"unassigned {un0}→{s['unassigned']}")
        s = r.key("→")
        n = len(s["records"])
        s = r.key("End", "Delete")
        check("→ End Delete → the last row of All records is deleted",
              not s["keys"]["unassigned_only"] and len(s["records"]) == n - 1 and s["undo"] != "", s["undo"])
        s = r.key("←", "←")
        check("← ← → Tasks screen", s["page"] == 0 and s["mode"] == "focus", f"page={s['page']} mode={s['mode']}")
        # The confirmation prompt with standard keys: 2 (short break) during a running focus session → prompt → → → Enter
        s = r.key("Space", "2")
        check("2 during a running focus session → confirmation prompt, keyboard focus on 'Keep going'",
              s["confirm"] != "" and s["focus"].startswith("계속하기") and s["mode"] == "focus", s["focus"])
        s = r.key("h", "l")
        check("With Vim off, h l do not move between the buttons of the prompt", s["focus"].startswith("계속하기"), s["focus"])
        s = r.key("→", "Enter")
        check("→ Enter → discarded, on to the short break",
              s["confirm"] == "" and s["mode"] == "short_break" and s["status"] == "ready", f"{s['mode']} {s['status']}")
        s = r.key("1", "Space", "3", "n")
        check("1 Space 3 n → the focus session goes on",
              s["confirm"] == "" and s["mode"] == "focus" and s["status"] == "running", f"{s['mode']} {s['status']}")
        # Settings with standard keys: Tab to the Settings button, Enter, ↓ →, Esc
        s = r.key("Space")
        for _ in range(20):
            s = r.key("Tab", wait=0.1)
            if s["focus"].startswith("설정 화면"):
                break
        s = r.key("Enter", wait=0.5)
        check("Tab to the Settings button, Enter → Settings screen (cursor on the first row)",
              s["page"] == 2 and s["keys"]["setting"]["row"] == "FocusLen" and s["focus"].startswith("집중 길이"), s["focus"])
        s = r.key("→", "↓", "↓", "↓", "↓", "Space")
        check("→ ↓↓↓↓ Space → focus 26 minutes, auto-start of breaks on",
              s["keys"]["focus_min"] == 26 and s["keys"]["auto_breaks"], f"{s['keys']['focus_min']} {s['keys']['auto_breaks']}")
        s = r.key("Esc")
        check("Esc → Tasks screen", s["page"] == 0, str(s["page"]))
    finally:
        r.close()

    # In the real app: a 1-minute focus session ends → the sound plays once
    r = Run(exe)
    try:
        n = 0
        s = r.state()
        while s["time"] != "01:00" and n < 40:
            s = r.key("-", wait=0.08)
            n += 1
        check("The - key sets this session to 1 minute (D-06)", s["time"] == "01:00", f"{s['time']} ({n} presses)")
        s = r.key("Space")
        check("Space (Start button) → one click sound",
              s.get("clicks_played") == 1 and s.get("last_click") == "start", f"{s.get('clicks_played')} {s.get('last_click')}")
        t0 = time.time()
        while time.time() - t0 < 75:
            s = r.state()
            if s["sounds_played"] > 0 and s["status"] != "running":
                break
            time.sleep(0.5)
        time.sleep(3)
        s = r.state()
        check("The 1-minute focus session ends → the notification sound plays exactly once",
              s["sounds_played"] == 1 and s["last_sound"].endswith(":focus"), f"{s['sounds_played']} {s['last_sound']}")
        check("The end of a session plays no click sound", s["clicks_played"] == 1, str(s["clicks_played"]))
        s = r.key("r")
        check("r (Reset button) → click sound, the lower one",
              s["clicks_played"] == 2 and s["last_click"] == "reset", f"{s['clicks_played']} {s['last_click']}")
    finally:
        r.close()

    Path(out).parent.mkdir(parents=True, exist_ok=True)
    Path(out).write_text(json.dumps({"exe": exe, "when": time.strftime("%Y-%m-%d %H:%M:%S"), "results": results}, ensure_ascii=False, indent=1), encoding="utf-8")
    bad = [x for x in results if not x["ok"]]
    print(f"{len(results) - len(bad)}/{len(results)} passed")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
