"""6단계 화면 그림: 플로팅 타이머, 명령어 팔레트, 색 설정을 라이트·다크로.
자기 창만 찍는다(PrintWindow, test_motion.py의 grab). 임시 데이터 폴더, 띄운 앱만 끝낸다.

    py -3 tools/shots_float.py <fermatock.exe> <출력 폴더>
"""
import sys, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import test_keyboard as kt  # noqa: E402
from test_floating import App  # noqa: E402
from test_motion import grab  # noqa: E402

KEY = r"Software\TaktTest-shots"  # 읽기만 한다(자동 실행 줄이 보이게). 켜지 않으므로 만들어지지 않는다.


def tab_to(r, prefix):
    for _ in range(70):
        s = r.key("Tab", wait=0.03)
        if s["focus"].startswith(prefix):
            return s
    raise RuntimeError(prefix)


def main():
    exe, out = sys.argv[1], Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)

    def save(h, name):
        img = grab(h)
        img.save(out / f"{name}.png")
        print(name, img.size)

    for th in ("light", "dark"):
        r = App(exe, extra=["--demo", "--theme", th], key=KEY)
        try:
            # 플로팅: 세 모드
            r.key("f")
            s = r.until(lambda s: s["float"]["on"] and s["float"]["hwnd"])
            time.sleep(0.5)
            h = s["float"]["hwnd"]
            for i, m in enumerate(("focus", "short", "long")):
                if i:
                    r.key(str(i + 1), wait=0.6)   # 2 짧은 휴식, 3 긴 휴식
                save(h, f"{th}-float-{m}")
            r.key("1", wait=0.6)
            save(r.hwnd, f"{th}-main-float-on")
            # 팔레트
            r.key(":", wait=0.4)
            save(r.hwnd, f"{th}-palette")
            r.text("s")
            r.key("↓", wait=0.3)
            save(r.hwnd, f"{th}-palette-pick")
            r.key("Enter")
            r.key("Space")
            r.key(":")
            r.text("timer 300")
            r.key("Enter", wait=0.4)
            save(r.hwnd, f"{th}-palette-error")
            r.key("Esc")
            # 색 설정
            r.key(",", wait=0.6)
            save(r.hwnd, f"{th}-settings-top")
            tab_to(r, "모든 색을")   # 포커스를 따라 아래까지 스크롤된다
            time.sleep(0.5)
            save(r.hwnd, f"{th}-settings-color")
            tab_to(r, "색 견본")          # 견본 줄: 좌우로 고르고 Enter(파랑은 셋째)
            r.key("→", "→", "Enter", wait=0.3)
            r.key("↓", wait=0.4)
            save(r.hwnd, f"{th}-settings-blue")
            r.key("Esc", wait=0.6)
            save(r.hwnd, f"{th}-main-blue")
            save(h, f"{th}-float-blue")
        finally:
            r.close()
        r = App(exe, extra=["--demo", "--theme", th], key=KEY)
        try:
            r.key("f")
            s = r.until(lambda s: s["float"]["on"] and s["float"]["hwnd"])
            r.key(":")
            r.text("timer 180")
            r.key("Enter", wait=0.6)
            save(s["float"]["hwnd"], f"{th}-float-3h")
        finally:
            r.close()
    r = App(exe, extra=["--demo", "--theme", "light", "--help-screen"])
    try:
        save(r.hwnd, "light-help")
    finally:
        r.close()


if __name__ == "__main__":
    main()
