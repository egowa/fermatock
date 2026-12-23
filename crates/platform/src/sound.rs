//! Notification sounds: short tones synthesized here, and their playback.
//!
//! - No audio files are shipped. This code makes the sound at run time (no licensing questions, docs/behavior.md, P-16).
//! - One of four timbres (`Voice`) is chosen for each of focus finished and break finished. Even with the same timbre,
//!   focus finished is three descending notes and break finished is two ascending notes, so the two can be told apart.
//! - Playback is Windows `PlaySoundW` (a WAV in memory, asynchronous). winmm.dll is loaded the first time a sound plays (no
//!   effect on startup or memory). A new sound stops the previous one (one at a time).
//! - Synthesis is a pure function, so the tests check length, level and determinism.

use takt_core::lang::pick;
use takt_core::SoundCue;

/// Sample rate (Hz). 16-bit mono.
pub const RATE: u32 = 44_100;
/// Normalized peak level (at 100% volume). About −3 dBFS.
const PEAK: f32 = 0.70;

/// Timbre. The stored value is [`Voice::id`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Voice {
    /// A short, round tone like a wooden xylophone.
    Wood,
    /// A clear, long-ringing tone like a glass bell.
    Glass,
    /// A soft tone like an electric piano.
    Soft,
    /// A short beep, like a kitchen timer made gentler.
    Beep,
}

impl Voice {
    pub const ALL: [Voice; 4] = [Voice::Wood, Voice::Glass, Voice::Soft, Voice::Beep];

    pub fn id(self) -> &'static str {
        match self {
            Voice::Wood => "wood",
            Voice::Glass => "glass",
            Voice::Soft => "soft",
            Voice::Beep => "beep",
        }
    }

    pub fn from_id(id: &str) -> Option<Voice> {
        Voice::ALL.into_iter().find(|v| v.id() == id)
    }

    /// The name shown in the interface.
    pub fn label(self) -> &'static str {
        match self {
            Voice::Wood => pick("나무", "Wood"),
            Voice::Glass => pick("유리 종", "Glass bell"),
            Voice::Soft => pick("부드러운 벨", "Soft bell"),
            Voice::Beep => pick("짧은 신호", "Short beep"),
        }
    }
}

/// One note: start (seconds), fundamental frequency (Hz), strength (0 to 1).
struct Note {
    at: f32,
    freq: f32,
    gain: f32,
}

/// One partial: frequency ratio, strength, decay time constant (seconds).
struct Partial {
    ratio: f32,
    amp: f32,
    tau: f32,
}

struct Spec {
    partials: &'static [Partial],
    attack: f32,
    /// Maximum length of one note (seconds).
    hold: f32,
    /// Length of the fade at the end (seconds). Prevents the sound from being cut off abruptly.
    release: f32,
    /// Whether it is a beep that sounds at a constant level instead of decaying.
    flat: bool,
}

const WOOD: &[Partial] = &[
    Partial { ratio: 1.0, amp: 1.0, tau: 0.22 },
    Partial { ratio: 4.0, amp: 0.28, tau: 0.05 },
    Partial { ratio: 9.9, amp: 0.06, tau: 0.02 },
];
const GLASS: &[Partial] = &[
    Partial { ratio: 1.0, amp: 1.0, tau: 1.10 },
    Partial { ratio: 2.76, amp: 0.45, tau: 0.55 },
    Partial { ratio: 5.40, amp: 0.20, tau: 0.25 },
    Partial { ratio: 8.93, amp: 0.08, tau: 0.12 },
];
const SOFT: &[Partial] = &[
    Partial { ratio: 1.0, amp: 1.0, tau: 0.60 },
    Partial { ratio: 1.004, amp: 0.5, tau: 0.60 },
    Partial { ratio: 2.0, amp: 0.30, tau: 0.35 },
    Partial { ratio: 3.0, amp: 0.10, tau: 0.20 },
];
// Odd harmonics (1, 3, 5), close to a triangle wave. Less harsh on the ear than a square wave.
const BEEP: &[Partial] = &[
    Partial { ratio: 1.0, amp: 1.0, tau: 0.0 },
    Partial { ratio: 3.0, amp: 1.0 / 9.0, tau: 0.0 },
    Partial { ratio: 5.0, amp: 1.0 / 25.0, tau: 0.0 },
];

fn spec(v: Voice) -> Spec {
    match v {
        Voice::Wood => Spec { partials: WOOD, attack: 0.003, hold: 0.9, release: 0.25, flat: false },
        Voice::Glass => Spec { partials: GLASS, attack: 0.002, hold: 2.2, release: 0.7, flat: false },
        Voice::Soft => Spec { partials: SOFT, attack: 0.015, hold: 1.4, release: 0.45, flat: false },
        Voice::Beep => Spec { partials: BEEP, attack: 0.006, hold: 0.11, release: 0.02, flat: true },
    }
}

// Pitches (Hz)
const C5: f32 = 523.25;
const E5: f32 = 659.26;
const G5: f32 = 783.99;
const C6: f32 = 1046.50;
const E6: f32 = 1318.51;
const G6: f32 = 1567.98;
const A5: f32 = 880.0;
const D6: f32 = 1174.66;

/// Timbre and event → sequence of notes. Focus finished is three descending notes (time to rest), break finished is two
/// ascending notes (time to start).
fn notes(v: Voice, cue: SoundCue) -> Vec<Note> {
    let n = |at: f32, freq: f32, gain: f32| Note { at, freq, gain };
    match (v, cue) {
        (Voice::Wood, SoundCue::FocusDone) => vec![n(0.0, G5, 1.0), n(0.16, E5, 0.9), n(0.32, C5, 1.0)],
        (Voice::Wood, SoundCue::BreakDone) => vec![n(0.0, C5, 0.9), n(0.16, G5, 1.0)],
        (Voice::Glass, SoundCue::FocusDone) => vec![n(0.0, G6, 0.8), n(0.30, E6, 0.8), n(0.60, C6, 1.0)],
        (Voice::Glass, SoundCue::BreakDone) => vec![n(0.0, C6, 0.8), n(0.30, G6, 1.0)],
        (Voice::Soft, SoundCue::FocusDone) => vec![n(0.0, G5, 0.9), n(0.24, E5, 0.9), n(0.48, C5, 1.0)],
        (Voice::Soft, SoundCue::BreakDone) => vec![n(0.0, C5, 0.9), n(0.24, G5, 1.0)],
        (Voice::Beep, SoundCue::FocusDone) => vec![n(0.0, A5, 1.0), n(0.20, A5, 1.0), n(0.40, A5, 1.0)],
        (Voice::Beep, SoundCue::BreakDone) => vec![n(0.0, D6, 1.0), n(0.20, D6, 1.0)],
    }
}

/// Synthesis (at 100% volume, −1 to 1). The same input always gives the same result.
pub fn synth(v: Voice, cue: SoundCue) -> Vec<f32> {
    let sp = spec(v);
    let ns = notes(v, cue);
    let end = ns.iter().map(|n| n.at).fold(0.0, f32::max) + sp.hold + 0.05;
    let len = (end * RATE as f32) as usize;
    let mut out = vec![0f32; len];
    let rate = RATE as f32;
    for n in &ns {
        let start = (n.at * rate) as usize;
        let count = ((sp.hold * rate) as usize).min(len - start);
        for i in 0..count {
            let t = i as f32 / rate;
            let mut s = 0.0;
            for p in sp.partials {
                let decay = if sp.flat || p.tau <= 0.0 { 1.0 } else { (-t / p.tau).exp() };
                s += p.amp * decay * (std::f32::consts::TAU * n.freq * p.ratio * t).sin();
            }
            let attack = (t / sp.attack).min(1.0);
            let tail = ((sp.hold - t) / sp.release).clamp(0.0, 1.0);
            out[start + i] += s * n.gain * attack * tail;
        }
    }
    let peak = out.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    if peak > 0.0 {
        let k = PEAK / peak;
        out.iter_mut().for_each(|x| *x *= k);
    }
    out
}

/// Volume (0 to 100) → multiplier. A square curve, so that the steps sound even to the ear (50% ≈ −12 dB).
pub fn gain(volume: u32) -> f32 {
    let v = volume.min(100) as f32 / 100.0;
    v * v
}

/// The bytes of a 16-bit mono WAV file.
pub fn wav(samples: &[f32], volume: u32) -> Vec<u8> {
    let g = gain(volume);
    let data_len = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        let v = (s * g).clamp(-1.0, 1.0);
        b.extend_from_slice(&((v * 32767.0).round() as i16).to_le_bytes());
    }
    b
}

// ---------------- Button click sound ----------------
//
// The short "click" heard when the start or reset button is pressed.
// Synthesized here like the notification sounds (no external audio). Like a mechanical switch, it is two hits, press and catch,
// 34 ms apart. One hit is a short burst of noise (the contact) + a few resonances that die away quickly (the plastic body).
// The noise has a fixed seed, so the sound is always the same.

/// Which button. Reset is the same sound a little lower (told apart by ear).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClickKey {
    Start,
    Reset,
}

/// Length of the click sound (seconds).
pub const CLICK_SECS: f32 = 0.11;
/// Peak level of the click sound (at 100% volume). About 6 dB quieter than the notification sounds (−3 dBFS): it is heard often,
/// so it should not grate.
pub const CLICK_PEAK: f32 = 0.35;

/// One hit: start (seconds), strength, resonances (frequency, strength, decay time constant), noise strength and decay.
struct Hit {
    at: f32,
    gain: f32,
    modes: &'static [(f32, f32, f32)],
    noise: f32,
    noise_tau: f32,
}

const PRESS: &[(f32, f32, f32)] = &[(1850.0, 1.0, 0.006), (430.0, 0.45, 0.016), (4100.0, 0.25, 0.002)];
const CATCH: &[(f32, f32, f32)] = &[(3100.0, 1.0, 0.0035), (1250.0, 0.35, 0.008)];
const HITS: [Hit; 2] = [
    Hit { at: 0.0, gain: 1.0, modes: PRESS, noise: 0.3, noise_tau: 0.0007 },
    Hit { at: 0.034, gain: 0.7, modes: CATCH, noise: 0.25, noise_tau: 0.0004 },
];

/// Click sound synthesis (at 100% volume). 0.11 seconds, fading to 0 at the end. The same input always gives the same result.
pub fn click_synth(key: ClickKey) -> Vec<f32> {
    let pitch = match key {
        ClickKey::Start => 1.0,
        ClickKey::Reset => 0.82,
    };
    let rate = RATE as f32;
    let len = (CLICK_SECS * rate) as usize;
    let mut out = vec![0f32; len];
    // Noise: xorshift with a fixed seed (deterministic). Taking the difference from the previous sample removes the low end and
    // leaves only the hiss.
    let mut seed: u32 = 0x9e37_79b9;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed as f32 / u32::MAX as f32) * 2.0 - 1.0
    };
    for h in &HITS {
        let start = (h.at * rate) as usize;
        let mut prev = 0.0f32;
        for i in 0..len.saturating_sub(start) {
            let t = i as f32 / rate;
            let mut s = 0.0;
            for &(f, a, tau) in h.modes {
                s += a * (-t / tau).exp() * (std::f32::consts::TAU * f * pitch * t).sin();
            }
            let n = rnd();
            s += h.noise * (-t / h.noise_tau).exp() * (n - prev);
            prev = n;
            // ramp up smoothly over the first 0.3 ms (prevents a digital "tick")
            let attack = (t / 0.0003).min(1.0);
            out[start + i] += s * h.gain * attack;
        }
    }
    // Fade the last 20 ms to 0.
    let fade = (0.02 * rate) as usize;
    for i in 0..fade {
        out[len - 1 - i] *= i as f32 / fade as f32;
    }
    let peak = out.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    if peak > 0.0 {
        let k = CLICK_PEAK / peak;
        out.iter_mut().for_each(|x| *x *= k);
    }
    out
}

/// One click sound (asynchronous). A notification sound that is playing stops (`PlaySoundW` plays one at a time): if a button
/// was pressed, the user has already heard it.
pub fn play_click(key: ClickKey, volume: u32) -> bool {
    if volume == 0 {
        return false;
    }
    imp::play(wav(&click_synth(key), volume))
}

/// One sound (asynchronous). The previous sound stops. A failure is passed over silently (there may be no sound device).
/// Returns whether playback started.
pub fn play(v: Voice, cue: SoundCue, volume: u32) -> bool {
    if volume == 0 {
        stop();
        return false;
    }
    imp::play(wav(&synth(v, cue), volume))
}

/// Stops the sound that is playing.
pub fn stop() {
    imp::stop();
}

#[cfg(windows)]
#[allow(non_snake_case)]
mod imp {
    use std::sync::Mutex;

    type PlaySoundFn = unsafe extern "system" fn(sound: *const u16, hmod: isize, flags: u32) -> i32;

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryW(name: *const u16) -> isize;
        fn GetProcAddress(module: isize, name: *const u8) -> *const core::ffi::c_void;
    }

    const SND_ASYNC: u32 = 0x0001;
    const SND_NODEFAULT: u32 = 0x0002;
    const SND_MEMORY: u32 = 0x0004;

    /// Keeps the WAV bytes alive while the sound plays (required by SND_MEMORY + SND_ASYNC).
    static PLAYING: Mutex<Option<Vec<u8>>> = Mutex::new(None);

    fn play_sound() -> Option<PlaySoundFn> {
        static F: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        let p = *F.get_or_init(|| unsafe {
            let name: Vec<u16> = "winmm.dll".encode_utf16().chain(std::iter::once(0)).collect();
            let m = LoadLibraryW(name.as_ptr());
            if m == 0 {
                return 0;
            }
            GetProcAddress(m, c"PlaySoundW".as_ptr() as *const u8) as usize
        });
        (p != 0).then(|| unsafe { std::mem::transmute::<usize, PlaySoundFn>(p) })
    }

    pub fn play(bytes: Vec<u8>) -> bool {
        let Some(f) = play_sound() else { return false };
        let mut slot = PLAYING.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            // Change the buffer only after the previous sound has been stopped.
            f(std::ptr::null(), 0, 0);
        }
        *slot = Some(bytes);
        let ptr = slot.as_ref().map(|b| b.as_ptr()).unwrap_or(std::ptr::null());
        unsafe { f(ptr as *const u16, 0, SND_MEMORY | SND_ASYNC | SND_NODEFAULT) != 0 }
    }

    pub fn stop() {
        if let Some(f) = play_sound() {
            let mut slot = PLAYING.lock().unwrap_or_else(|e| e.into_inner());
            unsafe {
                f(std::ptr::null(), 0, 0);
            }
            *slot = None;
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn play(_: Vec<u8>) -> bool {
        false
    }
    pub fn stop() {}
}
