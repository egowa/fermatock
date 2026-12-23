//! Start with Windows at sign-in. It is a single value in the per-user Run key, so no administrator rights are needed.
//!
//! Whether it is on is not stored separately but read from the registry (so it shows correctly even if the user turned it off
//! in Task Manager or in Windows Settings). Task Manager's "Disabled" is kept as a value of the same name under
//! `StartupApproved\Run` (its first byte is odd). When the app turns autostart back on, it deletes that value (otherwise the
//! entry would not run even though it is on).

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const APPROVED_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
pub const VALUE_NAME: &str = takt_core::APP_ID;

/// One autostart entry. Tests pass different keys (so that the user's real Run key is not touched).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Autostart {
    pub run_key: String,
    pub approved_key: String,
    pub value: String,
    pub command: String,
}

/// The command to put in the Run key: start in the tray without a window (see docs/behavior.md).
pub fn command_for(exe: &std::path::Path) -> String {
    format!("\"{}\" --tray", exe.display())
}

impl Autostart {
    /// The entry that registers the current executable.
    pub fn for_current_exe() -> Option<Autostart> {
        let exe = std::env::current_exe().ok()?;
        Some(Autostart { run_key: RUN_KEY.into(), approved_key: APPROVED_KEY.into(), value: VALUE_NAME.into(), command: command_for(&exe) })
    }

    /// For tests: uses `HKCU\<base>\Run` and `HKCU\<base>\Approved` instead of the real Run key.
    pub fn under(base: &str, exe: &std::path::Path) -> Autostart {
        Autostart {
            run_key: format!(r"{}\Run", base),
            approved_key: format!(r"{}\Approved", base),
            value: VALUE_NAME.into(),
            command: command_for(exe),
        }
    }

    /// Whether this executable really starts at sign-in. If a copy of the app in another location is registered, it counts as
    /// off (turning it on changes the entry to this file).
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

    /// After the app was renamed: replaces an entry made under an old name (`old`) with an entry for this executable. Only an
    /// entry that was on is turned on; one that Windows has as "Disabled" is only deleted. An entry of another program that
    /// merely has the same name is not touched.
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

    /// On uninstall: deletes the entry only if it is for this executable. If a copy of the app in another location is
    /// registered, it is left as it is. Returns `true` if the entry was deleted.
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
