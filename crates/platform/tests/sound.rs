//! Tests of the notification sound synthesis. Nothing is played (so that the tests make no sound).

use takt_core::SoundCue;
use takt_platform::sound::{click_synth, gain, synth, wav, ClickKey, Voice, CLICK_PEAK, CLICK_SECS, RATE};

#[test]
fn every_voice_and_cue_is_short_clean_and_deterministic() {
    for v in Voice::ALL {
        for cue in [SoundCue::FocusDone, SoundCue::BreakDone] {
            let a = synth(v, cue);
            let secs = a.len() as f32 / RATE as f32;
            assert!((0.3..=3.2).contains(&secs), "{:?} {:?}: {} s", v, cue, secs);
            let peak = a.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(peak > 0.5 && peak <= 0.701, "{:?} {:?}: peak {}", v, cue, peak);
            // the end is quiet (no click)
            assert!(a.last().unwrap().abs() < 1e-3, "{:?} {:?}: end {}", v, cue, a.last().unwrap());
            assert_eq!(a, synth(v, cue), "the same input gives the same sound");
        }
    }
}

#[test]
fn focus_and_break_sound_different_for_same_voice() {
    for v in Voice::ALL {
        assert_ne!(synth(v, SoundCue::FocusDone), synth(v, SoundCue::BreakDone), "{:?}", v);
    }
}

#[test]
fn voice_ids_round_trip() {
    for v in Voice::ALL {
        assert_eq!(Voice::from_id(v.id()), Some(v));
        assert!(!v.label().is_empty());
    }
    assert_eq!(Voice::from_id("없는 것"), None);
}

#[test]
fn wav_header_and_volume() {
    let s = synth(Voice::Wood, SoundCue::BreakDone);
    let b = wav(&s, 100);
    assert_eq!(&b[0..4], b"RIFF");
    assert_eq!(&b[8..16], b"WAVEfmt ");
    assert_eq!(u32::from_le_bytes(b[24..28].try_into().unwrap()), RATE);
    assert_eq!(b.len(), 44 + s.len() * 2);
    let max = |b: &[u8]| b[44..].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs()).max().unwrap();
    let loud = max(&b);
    let half = max(&wav(&s, 50));
    assert!(loud > 22_000 && loud <= 23_000, "100%: {}", loud);
    assert!((half as f32 / loud as f32 - 0.25).abs() < 0.01, "50% is 1/4 on the square curve: {}", half);
    assert_eq!(max(&wav(&s, 0)), 0);
    assert_eq!(gain(150), 1.0);
}

#[test]
fn click_is_short_quiet_clean_and_deterministic() {
    for key in [ClickKey::Start, ClickKey::Reset] {
        let a = click_synth(key);
        assert_eq!(a.len(), (CLICK_SECS * RATE as f32) as usize);
        let peak = a.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!((peak - CLICK_PEAK).abs() < 1e-4, "{:?}: peak {}", key, peak);
        // almost 6 dB quieter than the notification sounds (peak 0.70)
        assert!(peak < 0.70 / 1.9);
        assert_eq!(*a.last().unwrap(), 0.0, "the end is 0 (the sound is not cut off abruptly)");
        // the sound is concentrated in the first 50 ms (a short click)
        let head: f32 = a[..(0.05 * RATE as f32) as usize].iter().map(|x| x * x).sum();
        let all: f32 = a.iter().map(|x| x * x).sum();
        assert!(head / all > 0.97, "{:?}: energy in the first 50 ms {}", key, head / all);
        assert_eq!(a, click_synth(key), "the same input gives the same sound");
    }
    assert_ne!(click_synth(ClickKey::Start), click_synth(ClickKey::Reset), "reset is a slightly lower sound");
}
