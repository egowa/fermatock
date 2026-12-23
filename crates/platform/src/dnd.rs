//! Windows "Do not disturb" while a focus session runs (docs/do-not-disturb.md).
//!
//! Windows has no public way for an app to turn Do not disturb on. This uses the COM object the Windows notification settings
//! use themselves (`QuietHoursSettings`). Microsoft does not document it, so it may stop working after an update: every failure is
//! only reported, and the timer never depends on it. No administrator rights, no registry writes, no service restarts.
//!
//! - [`Keeper`] holds the rules and works on anything that is [`Quiet`], so they are tested without touching Windows.
//! - Before it turns Do not disturb on, it writes a marker file that holds the profile to go back to. The marker is deleted once
//!   the profile is back. A marker found at startup means the previous run died in between, and [`Keeper::recover`] puts the
//!   profile back. It is a file rather than a value in the database so that restoring a backup cannot bring back an old marker.
//! - [`Dnd`] runs all of this on its own thread: a call goes to another process and may block. The thread is started only when
//!   the setting is on or a marker is left.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

/// Profile ids of Windows. Do not disturb off, and on (priority notifications still come through). A third one, `AlarmsOnly`, is
/// never set here but is respected when the user has it.
pub const OFF: &str = "Microsoft.QuietHoursProfile.Unrestricted";
pub const ON: &str = "Microsoft.QuietHoursProfile.PriorityOnly";

/// File name of the marker, in the data folder.
pub const MARKER: &str = "dnd-turned-on-by-app.txt";

/// Something whose Do not disturb profile can be read and changed.
pub trait Quiet {
    fn get(&mut self) -> Result<String, String>;
    fn set(&mut self, profile: &str) -> Result<(), String>;
}

/// What the timer wants now.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Want {
    /// The setting is off.
    #[default]
    Off,
    /// The setting is on, but no focus session is running (ready, paused, break).
    Rest,
    /// This focus session is running.
    Focus(String),
}

/// The rules: when to turn Do not disturb on, and what to put back.
pub struct Keeper<Q> {
    quiet: Q,
    marker: PathBuf,
    now: Want,
    /// The profile that was in place after the running session began. If it is different when the session stops, the user changed it.
    expected: Option<String>,
    /// The session during which the user changed the profile. It is left alone for the rest of that session.
    hands_off: Option<String>,
}

impl<Q: Quiet> Keeper<Q> {
    pub fn new(quiet: Q, marker: PathBuf) -> Keeper<Q> {
        Keeper { quiet, marker, now: Want::Off, expected: None, hands_off: None }
    }

    /// Puts back what this app turned on, if anything. If the profile is no longer the one this app set, the user chose it, and it
    /// stays. On an error the marker stays too, so that it is tried again next time.
    pub fn recover(&mut self) -> Result<(), String> {
        let before = match std::fs::read_to_string(&self.marker) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.to_string()),
        };
        if self.quiet.get()? == ON {
            // A marker cut short by a power loss holds nothing usable. It is only ever written when the profile was OFF.
            let before = if before.trim().is_empty() { OFF } else { before.trim() };
            self.change(before)?;
        }
        std::fs::remove_file(&self.marker).map_err(|e| e.to_string())
    }

    pub fn apply(&mut self, want: Want) -> Result<(), String> {
        if want == self.now {
            return Ok(());
        }
        let before = std::mem::replace(&mut self.now, want.clone());
        if want == Want::Off {
            self.hands_off = None;
        }
        let expected = self.expected.take();
        if let (Want::Focus(session), Some(expected)) = (before, expected) {
            if self.quiet.get()? != expected && want != Want::Off {
                self.hands_off = Some(session);
            }
        }
        self.recover()?;
        match want {
            Want::Off => Ok(()),
            // Only a check, so that Settings can say at once that this Windows cannot do it.
            Want::Rest => self.quiet.get().map(|_| ()),
            Want::Focus(session) => self.enter(&session),
        }
    }

    fn enter(&mut self, session: &str) -> Result<(), String> {
        let found = self.quiet.get()?;
        if self.hands_off.as_deref() == Some(session) {
            return Ok(());
        }
        if found != OFF {
            // Already on: the user's own choice. It is neither changed now nor turned off later.
            self.expected = Some(found);
            return Ok(());
        }
        write_through(&self.marker, &found).map_err(|e| e.to_string())?;
        match self.change(ON) {
            Ok(()) => {
                self.expected = Some(ON.into());
                Ok(())
            }
            Err(e) => {
                let _ = self.recover();
                Err(e)
            }
        }
    }

    /// Sets the profile and reads it back.
    fn change(&mut self, profile: &str) -> Result<(), String> {
        self.quiet.set(profile)?;
        for _ in 0..10 {
            if self.quiet.get()? == profile {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        Err("the profile did not change".into())
    }
}

/// The marker has to be on the disk before Do not disturb goes on.
fn write_through(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut f = std::fs::File::create(path)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()
}

/// For tests of the real executable: a text file stands in for Windows. It holds the profile; without the file every call fails.
pub struct FileQuiet(pub PathBuf);

impl Quiet for FileQuiet {
    fn get(&mut self) -> Result<String, String> {
        std::fs::read_to_string(&self.0).map(|s| s.trim().to_string()).map_err(|e| e.to_string())
    }
    fn set(&mut self, profile: &str) -> Result<(), String> {
        self.get()?;
        std::fs::write(&self.0, profile).map_err(|e| e.to_string())
    }
}

/// Where the profile is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Windows,
    File(PathBuf),
}

enum Msg {
    Want(Want),
    Sync(Sender<()>),
}

/// Waits until everything asked so far has been done.
pub struct Flush(Receiver<()>);

impl Flush {
    pub fn wait(&self, at_most: Duration) -> bool {
        self.0.recv_timeout(at_most).is_ok()
    }
}

/// Called with whether the last call worked, on the worker thread, when that changes.
pub type Report = Arc<dyn Fn(bool) + Send + Sync>;

pub struct Dnd {
    source: Source,
    marker: PathBuf,
    report: Report,
    last: Want,
    tx: Option<Sender<Msg>>,
}

impl Dnd {
    /// If the previous run died with Do not disturb on, it is put back now, whether or not the setting is on.
    pub fn new(source: Source, data_dir: &Path, report: Report) -> Dnd {
        let mut d = Dnd { source, marker: data_dir.join(MARKER), report, last: Want::Off, tx: None };
        if d.marker.exists() {
            d.start();
        }
        d
    }

    /// Does not wait. Asking for the same thing again does nothing.
    pub fn set(&mut self, want: Want) {
        if want == self.last {
            return;
        }
        self.last = want.clone();
        self.start();
        self.send(Msg::Want(want));
    }

    pub fn flush(&self) -> Option<Flush> {
        let (tx, rx) = channel();
        self.tx.as_ref()?.send(Msg::Sync(tx)).ok()?;
        Some(Flush(rx))
    }

    /// On quit: puts everything back. If Windows does not answer in time, the marker is left and the next start does it.
    pub fn close(&mut self, at_most: Duration) {
        self.set(Want::Off);
        if let Some(f) = self.flush() {
            f.wait(at_most);
        }
    }

    fn send(&self, m: Msg) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(m);
        }
    }

    fn start(&mut self) {
        if self.tx.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let (source, marker, report) = (self.source.clone(), self.marker.clone(), self.report.clone());
        let run = move || match source {
            Source::Windows => work(Keeper::new(win::Windows::default(), marker), rx, report),
            Source::File(f) => work(Keeper::new(FileQuiet(f), marker), rx, report),
        };
        if std::thread::Builder::new().name("takt-dnd".into()).stack_size(256 * 1024).spawn(run).is_ok() {
            self.tx = Some(tx);
        } else {
            (self.report)(false);
        }
    }
}

fn work<Q: Quiet>(mut k: Keeper<Q>, rx: Receiver<Msg>, report: Report) {
    let mut ok = true;
    let mut tell = |r: Result<(), String>| {
        if r.is_ok() != ok {
            ok = r.is_ok();
            report(ok);
        }
    };
    tell(k.recover());
    for m in rx {
        match m {
            Msg::Want(w) => tell(k.apply(w)),
            Msg::Sync(done) => {
                let _ = done.send(());
            }
        }
    }
}

#[cfg(windows)]
mod win {
    use super::Quiet;
    use std::ffi::c_void;

    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);

    const CLSID_QUIET_HOURS_SETTINGS: Guid = Guid(0xF533_21FA, 0x34F8, 0x4B7F, [0xB9, 0xA3, 0x36, 0x18, 0x77, 0xCB, 0x94, 0xCF]);
    const IID_IQUIET_HOURS_SETTINGS: Guid = Guid(0x6BFF_4732, 0x81EC, 0x4FFB, [0xAE, 0x67, 0xB6, 0xC1, 0xBC, 0x29, 0x63, 0x1F]);
    const CLSCTX_LOCAL_SERVER: u32 = 4;
    const COINIT_MULTITHREADED: u32 = 0;

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> i32;
        fn CoCreateInstance(class: *const Guid, outer: *mut c_void, context: u32, iid: *const Guid, out: *mut *mut c_void) -> i32;
        fn CoTaskMemFree(p: *mut c_void);
    }

    /// The start of the interface's method table. The methods after these are not used.
    #[repr(C)]
    struct Vtbl {
        query_interface: usize,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        /// The caller frees the string with `CoTaskMemFree`.
        get_user_selected_profile: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> i32,
        put_user_selected_profile: unsafe extern "system" fn(*mut c_void, *const u16) -> i32,
    }

    struct Settings(*mut c_void);

    impl Settings {
        fn open() -> Result<Settings, String> {
            let mut p = std::ptr::null_mut();
            let hr = unsafe { CoCreateInstance(&CLSID_QUIET_HOURS_SETTINGS, std::ptr::null_mut(), CLSCTX_LOCAL_SERVER, &IID_IQUIET_HOURS_SETTINGS, &mut p) };
            check("CoCreateInstance", hr)?;
            if p.is_null() {
                return Err("CoCreateInstance: null".into());
            }
            Ok(Settings(p))
        }
        fn table(&self) -> &Vtbl {
            unsafe { &**(self.0 as *const *const Vtbl) }
        }
    }

    impl Drop for Settings {
        fn drop(&mut self) {
            unsafe { (self.table().release)(self.0) };
        }
    }

    fn check(what: &str, hr: i32) -> Result<(), String> {
        if hr < 0 {
            return Err(format!("{}: {:#010x}", what, hr));
        }
        Ok(())
    }

    /// Opens the object for every call (about 10 ms): one kept for hours would break when the notification service restarts.
    #[derive(Default)]
    pub struct Windows {
        ready: bool,
    }

    impl Windows {
        fn open(&mut self) -> Result<Settings, String> {
            if !self.ready {
                // Only ever called on the worker thread, which lives as long as the process.
                check("CoInitializeEx", unsafe { CoInitializeEx(std::ptr::null_mut(), COINIT_MULTITHREADED) })?;
                self.ready = true;
            }
            Settings::open()
        }
    }

    impl Quiet for Windows {
        fn get(&mut self) -> Result<String, String> {
            let s = self.open()?;
            let mut p: *mut u16 = std::ptr::null_mut();
            unsafe {
                check("get_UserSelectedProfile", (s.table().get_user_selected_profile)(s.0, &mut p))?;
                if p.is_null() {
                    return Err("get_UserSelectedProfile: null".into());
                }
                let len = (0..).take_while(|i| *p.add(*i) != 0).count();
                let text = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
                CoTaskMemFree(p as *mut c_void);
                Ok(text)
            }
        }
        fn set(&mut self, profile: &str) -> Result<(), String> {
            let s = self.open()?;
            let w: Vec<u16> = profile.encode_utf16().chain([0]).collect();
            check("put_UserSelectedProfile", unsafe { (s.table().put_user_selected_profile)(s.0, w.as_ptr()) })
        }
    }
}

#[cfg(not(windows))]
mod win {
    #[derive(Default)]
    pub struct Windows;
    impl super::Quiet for Windows {
        fn get(&mut self) -> Result<String, String> {
            Err("Windows only".into())
        }
        fn set(&mut self, _: &str) -> Result<(), String> {
            Err("Windows only".into())
        }
    }
}
