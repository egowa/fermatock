//! Windows 로그인 때 자동 실행(6-4). 사용자 단위 Run 키 한 줄이라 관리자 권한이 필요 없다.
//!
//! 켜짐 여부는 따로 저장하지 않고 레지스트리에서 읽는다(사용자가 작업 관리자나 Windows 설정에서 껐어도 맞게 보인다).
//! 작업 관리자의 "사용 안 함"은 `StartupApproved\Run`의 같은 이름 값(첫 바이트가 홀수)으로 남는다. 앱에서 다시 켜면
//! 그 값을 지운다(지우지 않으면 켜도 실행되지 않는다).

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const APPROVED_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
pub const VALUE_NAME: &str = takt_core::APP_ID;

/// 자동 실행 등록 한 줄. 시험은 다른 키를 준다(사용자의 진짜 Run 키를 건드리지 않게).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Autostart {
    pub run_key: String,
    pub approved_key: String,
    pub value: String,
    pub command: String,
}

/// Run 키에 넣을 명령: 창 없이 트레이로 시작한다(01 문서 4.4절).
pub fn command_for(exe: &std::path::Path) -> String {
    format!("\"{}\" --tray", exe.display())
}

impl Autostart {
    /// 지금 실행 파일을 등록하는 항목.
    pub fn for_current_exe() -> Option<Autostart> {
        let exe = std::env::current_exe().ok()?;
        Some(Autostart { run_key: RUN_KEY.into(), approved_key: APPROVED_KEY.into(), value: VALUE_NAME.into(), command: command_for(&exe) })
    }

    /// 시험용: 진짜 Run 키 대신 `HKCU\<base>\Run`과 `HKCU\<base>\Approved`를 쓴다.
    pub fn under(base: &str, exe: &std::path::Path) -> Autostart {
        Autostart {
            run_key: format!(r"{}\Run", base),
            approved_key: format!(r"{}\Approved", base),
            value: VALUE_NAME.into(),
            command: command_for(exe),
        }
    }

    /// 로그인하면 이 실행 파일이 실제로 뜨는 상태인지. 다른 위치의 앱이 등록돼 있으면 꺼진 것으로 본다(켜면 이 파일로 바뀐다).
    pub fn is_enabled(&self) -> bool {
        let same = win::read_string(&self.run_key, &self.value).is_some_and(|v| v.eq_ignore_ascii_case(&self.command));
        same && !self.disabled_by_windows()
    }

    fn disabled_by_windows(&self) -> bool {
        win::read_first_byte(&self.approved_key, &self.value).is_some_and(|b| b & 1 == 1)
    }

    pub fn set(&self, on: bool) -> Result<(), String> {
        if on {
            if self.disabled_by_windows() {
                win::delete(&self.approved_key, &self.value)?;
            }
            win::write_string(&self.run_key, &self.value, &self.command)
        } else {
            win::delete(&self.run_key, &self.value)
        }
    }

    /// 앱 이름이 바뀐 뒤: 옛 이름(`old`)으로 된 등록을 이 실행 파일의 등록으로 바꾼다. 켜져 있던 것만 켜고, Windows에서
    /// "사용 안 함"으로 둔 것은 지우기만 한다. 이름만 같은 다른 프로그램의 등록은 건드리지 않는다.
    pub fn take_over(&self, old: impl Iterator<Item = &'static str>) -> Result<(), String> {
        for name in old {
            let was = Autostart { value: name.into(), ..self.clone() };
            let ours = format!("\\{}.exe\" --tray", name.to_lowercase());
            if !win::read_string(&was.run_key, name).is_some_and(|v| v.to_lowercase().ends_with(&ours)) {
                continue;
            }
            if !was.disabled_by_windows() && win::read_string(&self.run_key, &self.value).is_none() {
                self.set(true)?;
            }
            win::delete(&was.run_key, name)?;
            win::delete(&was.approved_key, name)?;
        }
        Ok(())
    }

    /// 제거할 때(7단계): 이 실행 파일로 된 등록만 지운다. 다른 위치의 앱이 등록돼 있으면 그대로 둔다. 지웠으면 `true`.
    pub fn forget(&self) -> Result<bool, String> {
        if !win::read_string(&self.run_key, &self.value).is_some_and(|v| v.eq_ignore_ascii_case(&self.command)) {
            return Ok(false);
        }
        win::delete(&self.run_key, &self.value)?;
        win::delete(&self.approved_key, &self.value)?;
        Ok(true)
    }
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    const HKCU: isize = 0x8000_0001u32 as i32 as isize;
    const RRF_RT_REG_SZ: u32 = 0x2;
    const RRF_RT_REG_BINARY: u32 = 0x8;
    const REG_SZ: u32 = 1;
    const ERROR_FILE_NOT_FOUND: i32 = 2;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(key: isize, sub: *const u16, value: *const u16, flags: u32, kind: *mut u32, data: *mut c_void, len: *mut u32) -> i32;
        fn RegSetKeyValueW(key: isize, sub: *const u16, value: *const u16, kind: u32, data: *const c_void, len: u32) -> i32;
        fn RegDeleteKeyValueW(key: isize, sub: *const u16, value: *const u16) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn read(sub: &str, value: &str, flags: u32) -> Option<Vec<u8>> {
        let (s, v) = (wide(sub), wide(value));
        let mut len = 0u32;
        unsafe {
            if RegGetValueW(HKCU, s.as_ptr(), v.as_ptr(), flags, std::ptr::null_mut(), std::ptr::null_mut(), &mut len) != 0 {
                return None;
            }
            let mut buf = vec![0u8; len as usize];
            if RegGetValueW(HKCU, s.as_ptr(), v.as_ptr(), flags, std::ptr::null_mut(), buf.as_mut_ptr() as *mut c_void, &mut len) != 0 {
                return None;
            }
            buf.truncate(len as usize);
            Some(buf)
        }
    }

    pub fn read_string(sub: &str, value: &str) -> Option<String> {
        let b = read(sub, value, RRF_RT_REG_SZ)?;
        let w: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|c| *c != 0).collect();
        Some(String::from_utf16_lossy(&w))
    }

    pub fn read_first_byte(sub: &str, value: &str) -> Option<u8> {
        read(sub, value, RRF_RT_REG_BINARY)?.first().copied()
    }

    pub fn write_string(sub: &str, value: &str, text: &str) -> Result<(), String> {
        let t = wide(text);
        let r = unsafe {
            RegSetKeyValueW(HKCU, wide(sub).as_ptr(), wide(value).as_ptr(), REG_SZ, t.as_ptr() as *const c_void, (t.len() * 2) as u32)
        };
        if r == 0 {
            Ok(())
        } else {
            Err(std::io::Error::from_raw_os_error(r).to_string())
        }
    }

    pub fn delete(sub: &str, value: &str) -> Result<(), String> {
        match unsafe { RegDeleteKeyValueW(HKCU, wide(sub).as_ptr(), wide(value).as_ptr()) } {
            0 | ERROR_FILE_NOT_FOUND => Ok(()),
            r => Err(std::io::Error::from_raw_os_error(r).to_string()),
        }
    }
}

#[cfg(not(windows))]
mod win {
    use takt_core::lang::pick;

    pub fn read_string(_: &str, _: &str) -> Option<String> {
        None
    }
    pub fn read_first_byte(_: &str, _: &str) -> Option<u8> {
        None
    }
    pub fn write_string(_: &str, _: &str, _: &str) -> Result<(), String> {
        Err(pick("Windows 전용", "Windows only").into())
    }
    pub fn delete(_: &str, _: &str) -> Result<(), String> {
        Err(pick("Windows 전용", "Windows only").into())
    }
}
