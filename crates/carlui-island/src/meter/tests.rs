use super::{bands::Bands, pack, unpack};
use std::f32::consts::TAU;

const RATE: u32 = 48_000;

/// `hz` frekansında, `amp` genlikli 1 sn sinüs; 30 parçada okunur, son seviye döner.
fn run(hz: f32, amp: f32) -> [f32; 3] {
    let mut b = Bands::new(RATE);
    let mut last = [0.0; 3];
    let per = RATE as usize / 30;
    for k in 0..30 {
        for i in 0..per {
            let t = (k * per + i) as f32 / RATE as f32;
            b.push(amp * (TAU * hz * t).sin());
        }
        last = b.take(1.0 / 30.0);
    }
    last
}

#[test]
fn silence_is_zero() {
    assert_eq!(run(100.0, 0.0), [0.0; 3]);
}

#[test]
fn bass_lifts_first_bar() {
    let v = run(60.0, 0.5);
    assert!(v[0] > 0.8 && v[2] < 0.2, "{v:?}");
}

#[test]
fn treble_lifts_last_bar() {
    let v = run(9000.0, 0.5);
    assert!(v[2] > 0.8 && v[0] < 0.2, "{v:?}");
}

#[test]
fn quiet_noise_is_not_amplified() {
    let v = run(60.0, 0.0005);
    assert!(v.iter().all(|&x| x < 0.05), "{v:?}");
}

#[test]
fn levels_fall_after_sound_stops() {
    let mut b = Bands::new(RATE);
    for i in 0..RATE as usize / 2 {
        b.push(0.5 * (TAU * 60.0 * i as f32 / RATE as f32).sin());
    }
    let loud = b.take(0.5)[0];
    let mut v = 1.0;
    for _ in 0..10 {
        v = b.take(1.0 / 30.0)[0];
    }
    assert!(loud > 0.8 && v < 0.2, "{loud} → {v}");
}

#[test]
fn pack_round_trip() {
    let (v, live) = unpack(pack([0.0, 0.5, 1.0], true));
    assert!(live);
    assert!((v[0]).abs() < 0.01 && (v[1] - 0.5).abs() < 0.01 && (v[2] - 1.0).abs() < 0.01);
    assert!(!unpack(pack([1.0; 3], false)).1);
}
