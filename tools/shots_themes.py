"""5단계 화면 그림: 테마·키 도움말·설정·키보드 커서·확인 질문. 자기 창만 찍는다(PrintWindow).

임시 데이터 폴더로 띄우고, 키가 필요한 그림은 앱 창에만 키 메시지를 넣는다(test_keyboard.py와 같은 방법).
찍은 뒤 띄운 앱만 끝낸다.

    py -3 tools/shots_themes.py <fermatock.exe> <출력 폴더>
"""
import sys, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import test_keyboard as kt  # noqa: E402

sl = kt.sl


def crop_frame(hwnd, path):
    """보이지 않는 크기 조절 테두리(검게 찍힌다)를 잘라 낸다(tools/shots.py와 같음)."""
    import ctypes
    from ctypes import wintypes as wt
    from PIL import Image
    r, f = wt.RECT(), wt.RECT()
    ctypes.windll.user32.GetWindowRect(hwnd, ctypes.byref(r))
    if ctypes.windll.dwmapi.DwmGetWindowAttribute(hwnd, 9, ctypes.byref(f), ctypes.sizeof(f)) != 0:
        return
    img = Image.open(path)
    img.crop((f.left - r.left, f.top - r.top, f.right - r.left, f.bottom - r.top)).save(path)


def shot(exe, out, name, args, keys=(), wait=1.0):
    r = kt.Run(exe, args, vim=bool(keys))
    try:
        if keys:
            r.key(*keys, wait=0.4)
        time.sleep(wait)
        path = Path(out) / f"{name}.png"
        sl.capture(r.hwnd, path)
        crop_frame(r.hwnd, path)
        print(name, path)
        return r.state()
    finally:
        r.close()


def main():
    exe, out = sys.argv[1], sys.argv[2]
    Path(out).mkdir(parents=True, exist_ok=True)
    shot(exe, out, "main-light", ["--demo", "--theme", "light"])
    shot(exe, out, "main-dark", ["--demo", "--theme", "dark"])
    # 키보드 사용 중: j 두 번(커서 줄 테두리), 선택 줄(왼쪽 막대)과 다른 모양
    shot(exe, out, "keyboard-cursor", ["--demo", "--theme", "light"], keys=("j", "j"))
    shot(exe, out, "help", ["--demo", "--theme", "light", "--help-screen"])
    shot(exe, out, "help-dark", ["--demo", "--theme", "dark", "--help-screen"])
    shot(exe, out, "settings-light", ["--demo", "--theme", "light", "--page", "2"])
    shot(exe, out, "settings-dark", ["--demo", "--theme", "dark", "--page", "2"])
    # r → 확인 질문, 포커스는 "계속하기"(키를 쓴 뒤라 테두리가 보인다)
    shot(exe, out, "confirm-keyboard", ["--demo", "--theme", "light"], keys=("Space", "r"))


if __name__ == "__main__":
    main()
