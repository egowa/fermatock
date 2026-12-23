"""5단계 접근성 점검: 화면 낭독기(내레이터 등)가 읽는 UI Automation 트리를 화면마다 뽑아 이름·역할을 확인한다.

내레이터를 실제로 켜지는 않는다(소리를 내고 키보드를 가로채 사용자의 다른 작업을 방해한다). 대신 내레이터가
읽는 것과 같은 자료(UIA 이름·역할·사용 가능 여부)를 앱 창 하나에서만 읽는다. 시험용 임시 데이터 폴더를 쓰고,
띄운 앱만 끝낸다.

    py -3 tools/test_accessibility.py <fermatock.exe> <결과.json>
"""
import json, os, subprocess, sys, tempfile, time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import winproc as sl  # noqa: E402

HERE = Path(__file__).resolve().parent
SCREENS = {
    "main": ["--demo"],
    "records": ["--demo", "--page", "1"],
    "settings": ["--demo", "--page", "2"],
    "help": ["--demo", "--help-screen"],
    "about": ["--demo", "--page", "3"],  # 7단계
    "settings-color": ["--demo", "--page", "2"],  # 아래쪽 색 항목까지 Tab으로 내려가서
    "palette": ["--demo", "--palette", ":"],  # 6단계
}
ACTIONABLE = {"ControlType.Button", "ControlType.CheckBox", "ControlType.TabItem", "ControlType.ListItem", "ControlType.Edit"}


def dump(exe, args, tab_to=None):
    data = Path(tempfile.mkdtemp(prefix="takt-a11y-"))
    probe = data / "probe.json"
    p = subprocess.Popen([exe, "--data", str(data), *args], env=dict(os.environ, TAKT_PROBE=str(probe), TAKT_SILENT="1", **({"TAKT_PROBE_POLL": "1"} if tab_to else {})))
    try:
        hwnd = None
        t0 = time.time()
        while time.time() - t0 < 15:
            ws = [w for w in sl.windows([p.pid]) if sl.APP_NAME in w["title"]]
            if ws and probe.exists():
                hwnd = ws[0]["hwnd"]
                break
            time.sleep(0.1)
        sl.park(hwnd)
        time.sleep(1.5)
        if tab_to:
            import test_keyboard as kt
            for _ in range(70):
                kt.post_key(hwnd, "Tab")
                time.sleep(0.2)
                if json.loads(probe.read_text(encoding="utf-8")).get("focus", "").startswith(tab_to):
                    break
            else:
                raise RuntimeError(f"{tab_to}까지 가지 못함")
            time.sleep(0.5)
        out = subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(HERE / "uia-dump.ps1"), "-Hwnd", str(hwnd)],
                             capture_output=True, timeout=60)
        return json.loads(out.stdout.decode("utf-8", "replace") or "[]")
    finally:
        p.kill()
        p.wait()


def main():
    exe, out = sys.argv[1], sys.argv[2]
    report = {}
    total_bad = 0
    for name, args in SCREENS.items():
        nodes = dump(exe, args, "모든 색을" if name == "settings-color" else None)
        visible = [n for n in nodes if not n.get("off")]
        act = [n for n in visible if n["type"] in ACTIONABLE]
        unnamed = [n for n in act if not (n.get("name") or "").strip()]
        by_type = {}
        for n in visible:
            by_type[n["type"]] = by_type.get(n["type"], 0) + 1
        report[name] = {"nodes": len(visible), "by_type": by_type, "unnamed_actionable": unnamed,
                        "names": [f'{n["type"].split(".")[-1]}: {n["name"]}' for n in act]}
        total_bad += len(unnamed)
        print(f"[{name}] 요소 {len(visible)}개, 누를 수 있는 것 {len(act)}개, 이름 없는 것 {len(unnamed)}개")
        for n in act:
            print("   ", n["type"].split(".")[-1], "|", n["name"], "" if n.get("enabled", True) else "(흐림)")
    Path(out).write_text(json.dumps(report, ensure_ascii=False, indent=1), encoding="utf-8")
    sys.exit(1 if total_bad else 0)


if __name__ == "__main__":
    main()
