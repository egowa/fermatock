"""보이지 않는 데스크톱에서 도구를 돌린다. 앱 창이 사용자의 화면·작업 표시줄·트레이에 나타나지 않고 포커스도 가져가지 않는다.

    py -3 tools/hidden.py tools/shots_lang.py <fermatock.exe> <출력 폴더> ja --only settings

그림을 찍거나 창 메시지만 쓰는 도구에 쓴다. 실제 마우스·키보드를 쓰는 시험은 여기서 되지 않는다.
"""
import ctypes
import ctypes.wintypes as wt
import os
import subprocess
import sys

GENERIC_ALL = 0x10000000


class STARTUPINFO(ctypes.Structure):
    _fields_ = [("cb", wt.DWORD), ("lpReserved", wt.LPWSTR), ("lpDesktop", wt.LPWSTR), ("lpTitle", wt.LPWSTR),
                ("dwX", wt.DWORD), ("dwY", wt.DWORD), ("dwXSize", wt.DWORD), ("dwYSize", wt.DWORD),
                ("dwXCountChars", wt.DWORD), ("dwYCountChars", wt.DWORD), ("dwFillAttribute", wt.DWORD),
                ("dwFlags", wt.DWORD), ("wShowWindow", wt.WORD), ("cbReserved2", wt.WORD), ("lpReserved2", ctypes.c_void_p),
                ("hStdInput", wt.HANDLE), ("hStdOutput", wt.HANDLE), ("hStdError", wt.HANDLE)]


class PROCESS_INFORMATION(ctypes.Structure):
    _fields_ = [("hProcess", wt.HANDLE), ("hThread", wt.HANDLE), ("dwProcessId", wt.DWORD), ("dwThreadId", wt.DWORD)]


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    k32 = ctypes.WinDLL("kernel32", use_last_error=True)
    u32 = ctypes.WinDLL("user32", use_last_error=True)
    u32.CreateDesktopW.restype = wt.HANDLE
    u32.CreateDesktopW.argtypes = [wt.LPCWSTR, wt.LPCWSTR, ctypes.c_void_p, wt.DWORD, wt.DWORD, ctypes.c_void_p]
    k32.WaitForSingleObject.argtypes = [wt.HANDLE, wt.DWORD]
    k32.GetExitCodeProcess.argtypes = [wt.HANDLE, ctypes.POINTER(wt.DWORD)]
    # 데스크톱은 이 프로세스가 끝나면 함께 없어진다. 자식 프로세스(앱)도 같은 데스크톱에 뜬다.
    name = f"fermatock-tools-{os.getpid()}"
    if not u32.CreateDesktopW(name, None, None, 0, GENERIC_ALL, None):
        raise ctypes.WinError(ctypes.get_last_error())
    si = STARTUPINFO(cb=ctypes.sizeof(STARTUPINFO), lpDesktop=name)
    pi = PROCESS_INFORMATION()
    cmd = ctypes.create_unicode_buffer(subprocess.list2cmdline([sys.executable, *sys.argv[1:]]))
    if not k32.CreateProcessW(None, cmd, None, None, True, 0, None, None, ctypes.byref(si), ctypes.byref(pi)):
        raise ctypes.WinError(ctypes.get_last_error())
    k32.WaitForSingleObject(pi.hProcess, 0xFFFFFFFF)
    code = wt.DWORD()
    k32.GetExitCodeProcess(pi.hProcess, ctypes.byref(code))
    sys.exit(code.value)


if __name__ == "__main__":
    main()
