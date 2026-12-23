//! Do not disturb: the rules, on a fake Windows. None of these tests touches the real setting.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use takt_platform::dnd::{Dnd, Keeper, Quiet, Source, Want, MARKER, OFF, ON};

const ALARMS: &str = "Microsoft.QuietHoursProfile.AlarmsOnly";

struct Pc {
    profile: String,
    /// Every call fails.
    broken: bool,
    /// Setting is accepted but changes nothing.
    ignores: bool,
    sets: Vec<String>,
    marker: PathBuf,
    /// Whether the marker was there each time the profile was set.
    marked: Vec<bool>,
}

#[derive(Clone)]
struct Fake(Arc<Mutex<Pc>>);

impl Quiet for Fake {
    fn get(&mut self) -> Result<String, String> {
        let p = self.0.lock().unwrap();
        if p.broken { Err("broken".into()) } else { Ok(p.profile.clone()) }
    }
    fn set(&mut self, profile: &str) -> Result<(), String> {
        let mut p = self.0.lock().unwrap();
        if p.broken {
            return Err("broken".into());
        }
        p.sets.push(profile.into());
        let there = p.marker.exists();
        p.marked.push(there);
        if !p.ignores {
            p.profile = profile.into();
        }
        Ok(())
    }
}

fn folder() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!("takt-dnd-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct T {
    pc: Fake,
    marker: PathBuf,
    k: Keeper<Fake>,
}

impl T {
    fn new(profile: &str) -> T {
        let marker = folder().join(MARKER);
        let pc = Fake(Arc::new(Mutex::new(Pc { profile: profile.into(), broken: false, ignores: false, sets: vec![], marker: marker.clone(), marked: vec![] })));
        T { k: Keeper::new(pc.clone(), marker.clone()), pc, marker }
    }
    fn profile(&self) -> String {
        self.pc.0.lock().unwrap().profile.clone()
    }
    fn user_sets(&self, profile: &str) {
        self.pc.0.lock().unwrap().profile = profile.into();
    }
    fn sets(&self) -> usize {
        self.pc.0.lock().unwrap().sets.len()
    }
    fn focus(&mut self, id: &str) -> Result<(), String> {
        self.k.apply(Want::Focus(id.into()))
    }
}

impl Drop for T {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.marker.parent().unwrap());
    }
}

#[test]
fn on_only_while_a_focus_session_runs() {
    let mut t = T::new(OFF);
    t.k.apply(Want::Rest).unwrap();
    assert_eq!((t.profile().as_str(), t.sets()), (OFF, 0), "nothing changes until a session runs");
    t.focus("a").unwrap();
    assert_eq!(t.profile(), ON);
    assert!(t.marker.exists());
    t.focus("a").unwrap();
    assert_eq!(t.sets(), 1, "asking again does nothing");
    t.k.apply(Want::Rest).unwrap(); // paused
    assert_eq!(t.profile(), OFF);
    assert!(!t.marker.exists());
    t.focus("a").unwrap(); // resumed
    assert_eq!(t.profile(), ON);
    t.k.apply(Want::Off).unwrap(); // the setting turned off, or quit
    assert_eq!(t.profile(), OFF);
    assert!(!t.marker.exists());
}

#[test]
fn the_marker_is_written_before_turning_it_on() {
    let mut t = T::new(OFF);
    t.focus("a").unwrap();
    t.k.apply(Want::Rest).unwrap();
    // On, then back: in both cases the marker is there while the profile changes
    assert_eq!(t.pc.0.lock().unwrap().marked, [true, true]);
}

#[test]
fn left_alone_if_it_was_already_on() {
    for profile in [ON, ALARMS, "Something.Newer"] {
        let mut t = T::new(profile);
        t.focus("a").unwrap();
        assert!(!t.marker.exists());
        t.k.apply(Want::Rest).unwrap();
        t.k.apply(Want::Off).unwrap();
        assert_eq!((t.profile().as_str(), t.sets()), (profile, 0));
    }
}

#[test]
fn a_change_by_the_user_wins() {
    // Turned off during the session: not turned on again for the rest of it, but the next session is new
    let mut t = T::new(OFF);
    t.focus("a").unwrap();
    t.user_sets(OFF);
    t.k.apply(Want::Rest).unwrap();
    t.focus("a").unwrap();
    assert_eq!(t.profile(), OFF);
    t.k.apply(Want::Rest).unwrap();
    t.focus("b").unwrap();
    assert_eq!(t.profile(), ON);
    // Changed to alarms only: stays at the end
    t.user_sets(ALARMS);
    t.k.apply(Want::Rest).unwrap();
    assert_eq!(t.profile(), ALARMS);
    assert!(!t.marker.exists());

    // It was on before the session and the user turned it off during it: the app does not turn it on after a pause
    let mut t = T::new(ON);
    t.focus("a").unwrap();
    t.user_sets(OFF);
    t.k.apply(Want::Rest).unwrap();
    t.focus("a").unwrap();
    assert_eq!((t.profile().as_str(), t.sets()), (OFF, 0));
}

#[test]
fn the_next_run_puts_it_back_after_a_crash() {
    let mut t = T::new(OFF);
    t.focus("a").unwrap();
    let mut next = Keeper::new(t.pc.clone(), t.marker.clone());
    next.recover().unwrap();
    assert_eq!(t.profile(), OFF);
    assert!(!t.marker.exists());

    // The user turned it off meanwhile, or chose another profile: that stays
    for chosen in [OFF, ALARMS] {
        let mut t = T::new(OFF);
        t.focus("a").unwrap();
        t.user_sets(chosen);
        Keeper::new(t.pc.clone(), t.marker.clone()).recover().unwrap();
        assert_eq!(t.profile(), chosen);
        assert!(!t.marker.exists());
    }

    // Without a marker nothing is changed, even if it is on
    let t = T::new(ON);
    Keeper::new(t.pc.clone(), t.marker.clone()).recover().unwrap();
    assert_eq!((t.profile().as_str(), t.sets()), (ON, 0));

    // An empty marker (the power went off while it was written)
    let t = T::new(ON);
    std::fs::write(&t.marker, "").unwrap();
    Keeper::new(t.pc.clone(), t.marker.clone()).recover().unwrap();
    assert_eq!(t.profile(), OFF);
}

#[test]
fn failures_are_reported_and_leave_nothing_behind() {
    let mut t = T::new(OFF);
    t.pc.0.lock().unwrap().broken = true;
    assert!(t.k.apply(Want::Rest).is_err(), "Settings can say so before a session starts");
    assert!(t.focus("a").is_err());
    assert!(!t.marker.exists());
    // Accepted but without effect
    let mut t = T::new(OFF);
    t.pc.0.lock().unwrap().ignores = true;
    assert!(t.focus("a").is_err());
    assert!(!t.marker.exists());
    // It breaks while on: the marker stays, and it is put back once it works again
    let mut t = T::new(OFF);
    t.focus("a").unwrap();
    t.pc.0.lock().unwrap().broken = true;
    assert!(t.k.apply(Want::Rest).is_err());
    assert!(t.marker.exists());
    t.pc.0.lock().unwrap().broken = false;
    t.k.apply(Want::Off).unwrap();
    assert_eq!(t.profile(), OFF);
    assert!(!t.marker.exists());
}

#[test]
fn the_worker_does_it_in_order_and_quitting_waits_for_it() {
    let dir = folder();
    let file = dir.join("windows.txt");
    std::fs::write(&file, OFF).unwrap();
    let said = Arc::new(Mutex::new(Vec::new()));
    let new = || {
        let said = said.clone();
        Dnd::new(Source::File(file.clone()), &dir, Arc::new(move |ok| said.lock().unwrap().push(ok)))
    };
    let read = || std::fs::read_to_string(&file).unwrap();
    let long = Duration::from_secs(10);

    let mut d = new();
    assert!(d.flush().is_none(), "no thread while there is nothing to do");
    d.set(Want::Off);
    assert!(d.flush().is_none(), "the setting is off");
    d.set(Want::Focus("a".into()));
    assert!(d.flush().unwrap().wait(long));
    assert_eq!(read(), ON);
    d.close(long);
    assert_eq!(read(), OFF);

    // Dies while it is on; the next run puts it back even though it asks for nothing
    let mut d = new();
    d.set(Want::Focus("a".into()));
    assert!(d.flush().unwrap().wait(long));
    drop(d);
    assert_eq!(read(), ON);
    let d = new();
    assert!(d.flush().unwrap().wait(long));
    assert_eq!(read(), OFF);
    assert!(said.lock().unwrap().is_empty(), "nothing failed");

    // Failure, then working again: reported once each
    std::fs::remove_file(&file).unwrap();
    let mut d = new();
    d.set(Want::Rest);
    d.set(Want::Focus("a".into()));
    assert!(d.flush().unwrap().wait(long));
    std::fs::write(&file, OFF).unwrap();
    d.close(long);
    assert_eq!(*said.lock().unwrap(), [false, true]);
    let _ = std::fs::remove_dir_all(&dir);
}
