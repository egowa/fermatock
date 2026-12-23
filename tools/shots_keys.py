"""키보드만으로 쓰기 그림(docs/15-keyboard-only.md): 커서와 포커스가 어디 있는지 보이는지를 라이트·다크와 세 모드 색에서 찍는다.

기록 줄의 커서, 붙일 할 일 고르기, 확인 질문의 두 단추, 설정 줄의 커서(숫자·켜고 끄기·색 견본·색 값), 키 도움말.
임시 데이터 폴더로 띄우고 앱 창에만 키 메시지를 넣는다(test_keyboard.py와 같은 방법). 자기 창만 찍는다.

    py -3 tools/shots_keys.py <fermatock.exe> <출력 폴더>
    py -3 tools/hidden.py tools/shots_keys.py <fermatock.exe> <출력 폴더>    # 창을 화면에 내놓지 않고
"""
import sys, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import test_keyboard as kt  # noqa: E402
from shots_themes import crop_frame  # noqa: E402

sl = kt.sl

# 이름: (모드를 고르는 키, 그 뒤에 누를 키들)
SCENES = {
    "tasks-cursor": ((), ("j", "j")),
    "tasks-done-button": ((), ("j", "x", "End", "j")),
    "records-cursor": ((), ("l", "j")),
    "records-assign": ((), ("l", "j", "Enter", "j")),
    "records-all": ((), ("l", "l", "j", "j")),
    "confirm-keep": ((), ("Space", "r")),
    "confirm-discard": ((), ("Space", "r", "→")),
    "settings-number": ((), (",", "j")),
    "settings-check": ((), (",", "j", "j", "j", "j")),
    "settings-theme": ((), (",", "j", "j", "j", "j", "j", "j")),
    "settings-color-swatch": ((), (",", "End", "k", "k", "k", "l", "l")),
    "settings-color-value": ((), (",", "End", "k", "k", "l")),
    "settings-about": ((), (",", "End")),
    "help-top": ((), ("?",)),
    "help-bottom": ((), ("?", "End")),
}


def shot(exe, out, name, theme, mode, keys):
    r = kt.Run(exe, ["--demo", "--theme", theme])
    try:
        r.key(*mode, *keys, wait=0.5)
        time.sleep(0.6)
        path = Path(out) / f"{name}.png"
        sl.capture(r.hwnd, path)
        crop_frame(r.hwnd, path)
        print(name)
    finally:
        r.close()


def main():
    exe, out = sys.argv[1], sys.argv[2]
    only = sys.argv[3:]
    Path(out).mkdir(parents=True, exist_ok=True)
    for scene, (mode, keys) in SCENES.items():
        if only and scene not in only:
            continue
        for theme in ("light", "dark"):
            shot(exe, out, f"{theme}-{scene}", theme, mode, keys)
    # 모드 색 위에서도 보이는지: 짧은 휴식(2), 긴 휴식(3)
    for mode, key in (("short", "2"), ("long", "3")):
        for scene in ("records-cursor", "confirm-discard", "tasks-done-button"):
            if only and scene not in only:
                continue
            keys = SCENES[scene][1]
            if scene == "confirm-discard":
                # 휴식은 버려도 묻지 않는다: 집중을 시작한 뒤 그 모드로 가려 할 때의 질문을 찍는다
                keys = ("Space", key, "→")
                shot(exe, out, f"light-{scene}-to-{mode}", "light", (), keys)
                continue
            for theme in ("light", "dark"):
                shot(exe, out, f"{theme}-{scene}-{mode}", theme, (key,), keys)


if __name__ == "__main__":
    main()
