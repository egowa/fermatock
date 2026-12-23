//! 알림음(5-4): 직접 합성한 짧은 음과 재생.
//!
//! - 음원 파일을 싣지 않는다. 실행할 때 이 코드가 소리를 만든다(라이선스 문제 없음, 01 문서 5.4절, P-16).
//! - 음색(`Voice`) 넷 중에서 집중 완료·휴식 완료에 각각 하나를 고른다(FR-N01). 같은 음색이라도
//!   집중 완료는 내려가는 세 음, 휴식 완료는 올라가는 두 음이라 둘이 구별된다.
//! - 재생은 Windows `PlaySoundW`(메모리의 WAV, 비동기). winmm.dll은 처음 울릴 때 불러온다(기동·메모리에 영향 없음).
//!   새로 울리면 앞의 소리는 멈춘다(한 번에 하나).
//! - 합성은 순수 함수라 시험에서 길이·크기·결정성을 확인한다.

use takt_core::lang::pick;
use takt_core::SoundCue;

/// 표본 빈도(Hz). 16비트 모노.
pub const RATE: u32 = 44_100;
/// 정규화한 최고 크기(음량 100%일 때). 약 −3 dBFS.
const PEAK: f32 = 0.70;

/// 음색. 저장 값은 [`Voice::id`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Voice {
    /// 나무 실로폰처럼 짧고 둥근 음.
    Wood,
    /// 유리 종처럼 맑고 길게 남는 음.
    Glass,
    /// 전자 피아노처럼 부드러운 음.
    Soft,
    /// 부엌 타이머를 순하게 만든 짧은 신호음.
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

    /// 화면 이름.
    pub fn label(self) -> &'static str {
        match self {
            Voice::Wood => pick("나무", "Wood"),
            Voice::Glass => pick("유리 종", "Glass bell"),
            Voice::Soft => pick("부드러운 벨", "Soft bell"),
            Voice::Beep => pick("짧은 신호", "Short beep"),
        }
    }
}

/// 음 하나: 시작(초), 기본 주파수(Hz), 세기(0~1).
struct Note {
    at: f32,
    freq: f32,
    gain: f32,
}

/// 배음 하나: 주파수 배수, 세기, 감쇠 시간 상수(초).
struct Partial {
    ratio: f32,
    amp: f32,
    tau: f32,
}

struct Spec {
    partials: &'static [Partial],
    attack: f32,
    /// 음 하나의 최대 길이(초).
    hold: f32,
    /// 끝을 부드럽게 줄이는 길이(초). 뚝 끊기는 소리를 막는다.
    release: f32,
    /// 감쇠 대신 일정한 크기로 울리는 신호음인지.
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
// 삼각파에 가까운 홀수 배음(1, 3, 5). 사각파보다 귀가 덜 따갑다.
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

// 음 높이(Hz)
const C5: f32 = 523.25;
const E5: f32 = 659.26;
const G5: f32 = 783.99;
const C6: f32 = 1046.50;
const E6: f32 = 1318.51;
const G6: f32 = 1567.98;
const A5: f32 = 880.0;
const D6: f32 = 1174.66;

/// 음색과 사건 → 음 배열. 집중 완료는 내려가는 세 음(쉬자), 휴식 완료는 올라가는 두 음(시작하자).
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

/// 합성(음량 100% 기준, −1~1). 같은 입력이면 늘 같은 결과.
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

/// 음량(0~100) → 곱할 값. 귀에 고르게 들리도록 제곱 곡선(50% ≈ −12 dB).
pub fn gain(volume: u32) -> f32 {
    let v = volume.min(100) as f32 / 100.0;
    v * v
}

/// 16비트 모노 WAV 파일 바이트.
pub fn wav(samples: &[f32], volume: u32) -> Vec<u8> {
    let g = gain(volume);
    let data_len = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // 모노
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

// ---------------- 단추 클릭음 ----------------
//
// 시작·초기화 단추를 누를 때 나는 짧은 "딸깍".
// 알림음처럼 직접 합성한다(외부 음원 없음). 기계식 스위치처럼 누름·걸림 두 번이 34 ms 간격으로 붙는다.
// 한 번은 짧은 잡음 터짐(접점) + 빨리 사라지는 공명 몇 개(플라스틱 몸통). 잡음은 고정 씨앗이라 늘 같은 소리.

/// 어느 단추인지. 초기화는 같은 소리를 조금 낮게(귀로 구별).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClickKey {
    Start,
    Reset,
}

/// 클릭음 길이(초).
pub const CLICK_SECS: f32 = 0.11;
/// 클릭음 최고 크기(음량 100%). 알림음(−3 dBFS)보다 약 6 dB 작다: 자주 듣는 소리라 거슬리지 않게.
pub const CLICK_PEAK: f32 = 0.35;

/// 한 번의 타격: 시작(초), 세기, 공명들(주파수, 세기, 감쇠 시간 상수), 잡음 세기·감쇠.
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

/// 클릭음 합성(음량 100% 기준). 0.11초, 끝은 0으로 줄어든다. 같은 입력이면 늘 같은 결과.
pub fn click_synth(key: ClickKey) -> Vec<f32> {
    let pitch = match key {
        ClickKey::Start => 1.0,
        ClickKey::Reset => 0.82,
    };
    let rate = RATE as f32;
    let len = (CLICK_SECS * rate) as usize;
    let mut out = vec![0f32; len];
    // 잡음: 고정 씨앗 xorshift(결정적). 앞 표본과의 차이로 낮은 소리를 덜어 "칙" 소리만 남긴다.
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
            // 첫 0.3 ms는 부드럽게 올린다(디지털 "틱" 방지)
            let attack = (t / 0.0003).min(1.0);
            out[start + i] += s * h.gain * attack;
        }
    }
    // 끝 20 ms는 0으로 줄인다.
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

/// 클릭음 한 번(비동기). 울리던 알림음은 멈춘다(`PlaySoundW`는 한 번에 하나): 단추를 눌렀다면 이미 들은 것이다.
pub fn play_click(key: ClickKey, volume: u32) -> bool {
    if volume == 0 {
        return false;
    }
    imp::play(wav(&click_synth(key), volume))
}

/// 소리 한 번(비동기). 앞의 소리는 멈춘다. 실패해도 조용히 넘어간다(소리 장치가 없을 수 있음).
/// 돌려준 값은 재생을 시작했는지.
pub fn play(v: Voice, cue: SoundCue, volume: u32) -> bool {
    if volume == 0 {
        stop();
        return false;
    }
    imp::play(wav(&synth(v, cue), volume))
}

/// 울리고 있는 소리를 멈춘다.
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

    /// 울리는 동안 WAV 바이트를 살려 둔다(SND_MEMORY + SND_ASYNC의 조건).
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
            // 앞의 소리를 멈춘 뒤에 버퍼를 바꾼다.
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
