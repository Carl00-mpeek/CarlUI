use super::{bands::Bands, pack, unpack, BANDS};
use std::f32::consts::TAU;

const RATE: u32 = 48_000;
const LAST: usize = BANDS - 1;

/// `hz` frekansında, `amp` genlikli 1 sn sinüs; 30 parçada okunur, son seviye döner.
fn run(hz: f32, amp: f32) -> [f32; BANDS] {
    let mut b = Bands::new(RATE);
    let mut last = [0.0; BANDS];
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
    assert_eq!(run(100.0, 0.0), [0.0; BANDS]);
}

#[test]
fn bass_lifts_first_bar() {
    let v = run(60.0, 0.5);
    assert!(v[0] > 0.8 && v[LAST] < 0.2 && v[3] < 0.2, "{v:?}");
}

#[test]
fn treble_lifts_last_bar() {
    let v = run(12000.0, 0.5);
    assert!(v[LAST] > 0.8 && v[0] < 0.2 && v[3] < 0.2, "{v:?}");
}

#[test]
fn voice_lifts_middle_bar() {
    let v = run(1000.0, 0.5);
    assert!(v[3] > 0.8 && v[0] < 0.2 && v[LAST] < 0.2, "{v:?}");
}

#[test]
fn far_bands_do_not_leak() {
    // Bas tonu tiz yarısını, tiz tonu bas yarısını kıpırdatmamalı.
    let lo = run(60.0, 0.5);
    let hi = run(12000.0, 0.5);
    assert!(lo[4..].iter().all(|&x| x < 0.05), "{lo:?}");
    assert!(hi[..3].iter().all(|&x| x < 0.05), "{hi:?}");
}

#[test]
fn hihat_falls_faster_than_kick() {
    // Ses kesilince tiz çubuk bastan önce iner.
    let fall = |hz: f32, band: usize| {
        let mut b = Bands::new(RATE);
        for i in 0..RATE as usize / 2 {
            b.push(0.5 * (TAU * hz * i as f32 / RATE as f32).sin());
        }
        b.take(0.5);
        b.take(0.066)[band]
    };
    let (kick, hat) = (fall(60.0, 0), fall(12000.0, LAST));
    assert!(hat < kick, "{kick} / {hat}");
}

#[test]
fn quiet_noise_is_not_amplified() {
    let v = run(60.0, 0.00003);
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
    let want = [0.0, 0.5, 1.0, 0.25, 0.75, 0.1, 1.0];
    let (v, live) = unpack(pack(want, true));
    assert!(live);
    assert!(v.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.01), "{v:?}");
    let (v, live) = unpack(pack([1.0; BANDS], false));
    assert!(!live && v.iter().all(|&x| x > 0.99), "{v:?}");
}

#[test]
fn quiet_music_still_fills_bars() {
    // Uygulama sesi kısıkken (~-50 dB) de çubuklar tam oynamalı.
    let v = run(60.0, 0.004);
    assert!(v[0] > 0.8, "{v:?}");
}

/// Müzik gibi karışım (güçlü bas, zayıf orta, daha zayıf tiz; saniyede 2 vuruş).
fn song(b: &mut Bands, amp: f32, steps: usize) -> Vec<[f32; BANDS]> {
    let per = RATE as usize / 30;
    (0..steps)
        .map(|k| {
            for i in 0..per {
                let t = (k * per + i) as f32 / RATE as f32;
                let beat = (-(t * 2.0).fract() * 4.0).exp();
                let s = |hz: f32| (TAU * hz * t).sin();
                b.push(amp * beat * (s(60.0) + 0.3 * s(800.0) + 0.1 * s(7000.0)));
            }
            b.take(1.0 / 30.0)
        })
        .collect()
}

#[test]
fn bars_do_not_depend_on_volume() {
    // Oynatıcının kendi ses düğmesi %100 ile %1 arasında aynı çubuklar.
    let loud = song(&mut Bands::new(RATE), 0.5, 90);
    let low = song(&mut Bands::new(RATE), 0.005, 90);
    for (a, b) in loud.iter().zip(&low) {
        for i in 0..BANDS {
            assert!((a[i] - b[i]).abs() < 0.05, "{a:?} / {b:?}");
        }
    }
    let top = low.iter().fold([0.0f32; BANDS], |m, v| std::array::from_fn(|i| m[i].max(v[i])));
    // Şarkının sesi olan bantlar (60, 800, 7000 Hz) tam oynar.
    assert!([0, 3, 5].iter().all(|&i| top[i] > 0.5), "{top:?}");
}

#[test]
fn bars_recover_soon_after_volume_drops() {
    let mut b = Bands::new(RATE);
    song(&mut b, 0.5, 90);
    song(&mut b, 0.025, 60);
    let top = song(&mut b, 0.025, 30).iter().fold(0.0f32, |m, v| m.max(v[0]));
    assert!(top > 0.8, "{top}");
}

#[test]
fn voice_only_gives_no_share() {
    use super::mix::share;
    assert_eq!(share(0.0, 0.6), 0.0);
    assert_eq!(share(0.0, 0.0), 0.0);
    assert_eq!(share(0.5, 0.0), 1.0);
    assert!((share(0.3, 0.3) - 0.5).abs() < 1e-6);
}

#[test]
fn loopback_listeners_are_not_other_sound() {
    use super::mix::{other, share};
    // Yalnızca şarkı: Discord hoparlörü dinlediği için aynı tepeyi gösterir.
    assert_eq!(share(0.012, other(0.012, 0.012, &[0.012, 0.0])), 1.0);
    // Yalnızca arkadaşlar konuşuyor.
    assert_eq!(share(0.0, other(0.0, 0.3, &[0.3])), 0.0);
    // İkisi birden: konuşma karışımın medyayı aşan kısmında görünür.
    assert!(share(0.012, other(0.012, 0.3, &[0.3])) < 0.05);
    // Dinlemeyen uygulamanın kendi ölçeri doğrudan sayılır.
    assert!((share(0.2, other(0.2, 0.3, &[0.2])) - 0.5).abs() < 1e-6);
    // Karışım bilinmiyorsa ölçerler olduğu gibi toplanır.
    assert!((other(0.2, 0.0, &[0.1, 0.1]) - 0.2).abs() < 1e-6);
}

#[test]
fn low_app_volume_is_compensated() {
    use super::mix::gain;
    assert!((gain(1.0, 0.25) - 4.0).abs() < 1e-6);
    assert!((gain(1.0, 0.0) - 20.0).abs() < 1e-3, "kısık sınırı");
    assert_eq!(gain(0.0, 0.25), 0.0);
}

#[test]
fn share_is_smoothed() {
    let mut s = super::mix::Smooth::default();
    assert_eq!(s.update(1.0), 1.0);
    let v = s.update(0.0);
    assert!(v > 0.0 && v < 1.0);
}

#[test]
fn voice_apps_are_recognized() {
    use super::sessions::is_voice;
    assert!(is_voice(r"C:\Users\x\AppData\Local\Discord\app-1.0.9271\Discord.exe"));
    assert!(is_voice("ts3client_win64.exe"));
    assert!(!is_voice(r"C:\Program Files\Spotify\Spotify.exe"));
    assert!(!is_voice("chrome.exe"));
}

#[test]
fn source_follows_the_sounding_process() {
    use super::source::pick;
    assert_eq!(pick(None, &[]), None);
    assert_eq!(pick(None, &[(1, 0.0), (2, 0.3)]), Some(2));
    // Şimdikinin sesi çıkıyorsa ya da herkes sessizse değişmez.
    assert_eq!(pick(Some(1), &[(1, 0.1), (2, 0.3)]), Some(1));
    assert_eq!(pick(Some(1), &[(1, 0.0), (2, 0.0)]), Some(1));
    assert_eq!(pick(Some(1), &[(1, 0.0), (2, 0.3)]), Some(2));
    // Süreç kapandı.
    assert_eq!(pick(Some(1), &[(2, 0.0)]), Some(2));
}

/// Elle: çalan sesi dinleyip ölçümleri yazar.
/// `EQ_APP=firefox.exe cargo test -p carlui-island live_levels -- --ignored --nocapture`
#[test]
#[ignore]
fn live_levels() {
    use super::source::Source;
    use windows::Win32::System::Com::*;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut s = Source::open(&std::env::var("EQ_APP").unwrap_or_default()).unwrap();
    let mut b = Bands::new(s.rate());
    println!("yalnız uygulama: {}", s.alone());
    for k in 0..180 {
        std::thread::sleep(std::time::Duration::from_millis(33));
        let (mut raw, mut n) = (0.0f32, 0);
        s.read(|x| {
            raw = raw.max(x.abs());
            n += 1;
            b.push(x);
        })
        .unwrap();
        let v = b.take(0.033);
        if k % 6 == 0 {
            println!("ham {raw:.5} ({n}) → {}", v.map(|x| format!("{x:.2}")).join(" "));
        }
    }
}
