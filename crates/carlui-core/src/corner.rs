//! Bu modül "köşeler her yerde ayrı ayrı uyduruluyor" sorununu, yarıçapı
//! öğenin boyutundan seçen tek bir kuralla çözüyor. Çizim kodu kendi köşe
//! sayısını yazmaz; buradan ister.
//!
//! | Kısa kenar | Yarıçap | Minimal dock'ta | Örnek |
//! |---|---|---|---|
//! | 24 px'ten küçük | 3 | 4 | onay kutusu, rozet |
//! | 24-40 px | 4 | 6 | düğme, menü satırı |
//! | 40 px'ten büyük | 5 | 8 | menü, kart, pencere |
//! | masaüstünde tek başına duran | 7 | 10 | ada, dock, tepsi paneli |
//!
//! Minimal sütunu yalnız ada, dock ve tepside geçerlidir (`set_soft`);
//! pencereli uygulamalar her görünümde ilk sütunu kullanır.
//!
//! Daireler, anahtarlar ve ince çubuklar tam yuvarlak kalır; geniş haplar
//! kurala uyar. Ölçüler 96 DPI'dadır; `s` ekran ölçeğidir.

use std::sync::atomic::{AtomicBool, Ordering};

/// Küçük parça: onay kutusu, rozet, seçili yazı.
pub const SMALL: f32 = 3.0;
/// Düğme ve satır.
pub const CONTROL: f32 = 4.0;
/// Menü, kart, pencere.
pub const SURFACE: f32 = 5.0;
/// Masaüstünde tek başına duran yüzey: ada, dock, panel.
pub const FLOAT: f32 = 7.0;

/// Yarı kalınlığı buna kadar olan haplar (anahtar, çubuk) tam yuvarlak kalır.
const THIN: f32 = 9.5;

/// Küçük parça, düğme, yüzey ve tek başına duran öğenin köşesi.
type Steps = [f32; 4];
const NORMAL: Steps = [SMALL, CONTROL, SURFACE, FLOAT];
const SOFTER: Steps = [4.0, 6.0, 8.0, 10.0];

static SOFT: AtomicBool = AtomicBool::new(false);

/// Minimal dock görünümünde ada, dock ve tepsi biraz daha yuvarlak çizilir.
/// Çizimden önce çağrılır; süreç başına geçerlidir.
pub fn set_soft(on: bool) {
    SOFT.store(on, Ordering::Relaxed);
}

pub fn soft() -> bool {
    SOFT.load(Ordering::Relaxed)
}

fn steps() -> &'static Steps {
    if soft() {
        &SOFTER
    } else {
        &NORMAL
    }
}

fn step(steps: &Steps, w: f32, h: f32) -> f32 {
    let side = w.min(h);
    if side < 24.0 {
        steps[0]
    } else if side <= 40.0 {
        steps[1]
    } else {
        steps[2]
    }
}

/// Boyuta göre köşe (96 DPI ölçüsüyle).
pub fn of(w: f32, h: f32) -> f32 {
    step(steps(), w, h)
}

/// Masaüstünde tek başına duran yüzeyin köşesi (96 DPI ölçüsüyle).
pub fn float() -> f32 {
    steps()[3]
}

/// `of`un ekran pikseliyle hali.
pub fn at(w: f32, h: f32, s: f32) -> f32 {
    of(w / s, h / s) * s
}

/// İstenen yarıçapı kurala oturtur. Daire, ince çubuk ve 3 px'ten küçük
/// ayrıntılar olduğu gibi kalır. `k`: kullanıcının yuvarlaklık ayarı.
pub fn fit(w: f32, h: f32, rad: f32, s: f32, k: f32) -> f32 {
    let half = w.min(h) / 2.0;
    let pill = rad >= half - 0.6;
    let full = pill && (half <= THIN * s || (w - h).abs() < 1.0);
    if full || rad < SMALL * s {
        rad
    } else {
        at(w, h, s) * k
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_picks_the_corner() {
        assert_eq!(of(16.0, 16.0), SMALL);
        assert_eq!(of(200.0, 28.0), CONTROL);
        assert_eq!(of(200.0, 40.0), CONTROL);
        assert_eq!(of(900.0, 600.0), SURFACE);
        // Ölçek basamağı değiştirmez, yalnızca büyütür.
        assert_eq!(at(400.0, 56.0, 2.0), CONTROL * 2.0);
    }

    /// İçteki öğe, içinde durduğu yüzeyden daha yuvarlak olamaz.
    #[test]
    fn bigger_is_never_sharper() {
        for steps in [NORMAL, SOFTER] {
            assert!(steps.windows(2).all(|p| p[0] < p[1]));
            let mut last = 0.0;
            for side in 1..400 {
                let r = step(&steps, 500.0, side as f32);
                assert!(r >= last);
                last = r;
            }
        }
        // Minimal her basamakta normalden yuvarlaktır.
        assert!(NORMAL.iter().zip(SOFTER).all(|(n, s)| *n < s));
    }

    #[test]
    fn circles_and_thin_bars_stay_round() {
        assert_eq!(fit(44.0, 44.0, 22.0, 1.0, 1.0), 22.0); // daire
        assert_eq!(fit(36.0, 18.0, 9.0, 1.0, 1.0), 9.0); // anahtar
        assert_eq!(fit(200.0, 4.0, 2.0, 1.0, 1.0), 2.0); // çubuk
        assert_eq!(fit(120.0, 30.0, 15.0, 1.0, 1.0), CONTROL); // geniş hap
        assert_eq!(fit(300.0, 80.0, 14.0, 1.0, 1.5), SURFACE * 1.5); // ayar
        assert_eq!(fit(300.0, 80.0, 0.0, 1.0, 1.0), 0.0); // köşesiz
    }
}
