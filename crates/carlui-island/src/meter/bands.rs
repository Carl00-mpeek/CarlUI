//! Bu modül "ekolayzırın yedi çubuğu sesin neresine bakacak?" sorununu çözüyor:
//! gelen örnekler logaritmik aralıklı yedi bant geçiren süzgeçle (biquad) bas,
//! alt orta, orta, üst orta ve tiz bölgelere ayrılır; böylece kick, vokal ve
//! hi-hat ayrı çubuklarda görünür. Her bandın enerjisi anında yükselen, bant
//! frekansına göre sönen bir zarfa dönüşür: bas biraz uzun kalır (vuruş
//! okunur), tiz hızlı söner (hi-hat'ler kesik kesik görünür).
//! Ses yüksekliği her bilgisayarda farklı olduğundan her bant kendi yakın
//! geçmişteki tepesine göre ölçeklenir (otomatik kazanç); böylece kısık sesle
//! de çubuklar aynı boyda oynar. Eşikler de sabit değil, o tepeye oranlıdır.
//! Yalnızca duyulmayacak kadar kısık ses (gürültü) büyütülmez.

use std::f64::consts::TAU;

/// Bant sayısı.
pub const N: usize = 7;
/// Bant merkezleri (Hz): kick, bas, alt orta, vokal, üst orta, zil, hava.
const CENTERS: [f32; N] = [60.0, 150.0, 400.0, 1000.0, 2500.0, 6000.0, 12000.0];
/// Bant genişliği (~1 oktav): komşu bantlar az örtüşür.
const Q: f64 = 1.4;
/// Zarfın sönme süresi (sn): ilk bantta (bas) uzun, sonda (tiz) kısa.
const RELEASE_LO_S: f32 = 0.12;
const RELEASE_HI_S: f32 = 0.05;
/// Tepenin unutulma süresi (sn).
const PEAK_S: f32 = 4.0;
/// Bandın tepesinin bu oranından kısığı sessiz sayılır.
const GATE: f32 = 0.03;
/// Tepe bundan aşağı inmez (RMS, ~-80 dB): kazanç en fazla buna göre büyütür.
/// Hoparlöre giden ses sayısaldır, gerçek sessizlikte gürültü yok denecek kadar
/// azdır; sınır bu yüzden çok düşük olabilir.
const FLOOR: f32 = 0.0001;
/// Ses kısıldı: genel seviye, tepenin bu oranının altında `DROP_S` sn kaldıysa
/// eski tepe hızla (`DROP_PEAK_S`) unutulur, çubuklar saniyelerce küçük kalmaz.
const DROP: f32 = 0.35;
const DROP_S: f32 = 0.5;
const DROP_PEAK_S: f32 = 0.4;
/// Hızlı unutma, seviye tepenin bu oranına ulaşınca biter.
const DROP_END: f32 = 0.8;
/// En güçlü bant tepesinin, diğer bantlara alt sınır olan payı.
const SHARED: f32 = 0.15;

/// Sabit tepe kazançlı bant geçiren biquad (RBJ), transpoze doğrudan biçim II.
#[derive(Clone, Copy)]
struct Biquad {
    b0: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    fn band(hz: f32, rate: u32) -> Self {
        let rate = rate.max(1) as f64;
        // Nyquist'e çok yakın merkez kararsızlaşır: örnekleme düşükse içeri çekilir.
        let w0 = TAU * (hz as f64).min(rate * 0.45) / rate;
        let alpha = w0.sin() / (2.0 * Q);
        let a0 = 1.0 + alpha;
        Self { b0: (alpha / a0) as f32, a1: (-2.0 * w0.cos() / a0) as f32, a2: ((1.0 - alpha) / a0) as f32, z1: 0.0, z2: 0.0 }
    }

    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        // b1 = 0, b2 = -b0.
        let y = self.b0 * x + self.z1;
        self.z1 = -self.a1 * y + self.z2;
        self.z2 = -self.b0 * x - self.a2 * y;
        y
    }
}

pub struct Bands {
    filters: [Biquad; N],
    release: [f32; N],
    sum: [f32; N],
    n: u32,
    env: [f32; N],
    peak: [f32; N],
    /// Genel seviyenin ne kadardır tepenin çok altında olduğu (sn).
    low: f32,
}

impl Bands {
    pub fn new(rate: u32) -> Self {
        let release = std::array::from_fn(|i| {
            let t = i as f32 / (N - 1) as f32;
            RELEASE_LO_S + (RELEASE_HI_S - RELEASE_LO_S) * t
        });
        Self { filters: CENTERS.map(|hz| Biquad::band(hz, rate)), release, sum: [0.0; N], n: 0, env: [0.0; N], peak: [FLOOR; N], low: 0.0 }
    }

    /// Tek (mono) örnek ekler.
    pub fn push(&mut self, x: f32) {
        for (f, s) in self.filters.iter_mut().zip(self.sum.iter_mut()) {
            let v = f.run(x);
            *s += v * v;
        }
        self.n += 1;
    }

    /// Son çağrıdan beri gelen örneklerin bant seviyeleri (0..1). `dt`: geçen süre (sn).
    pub fn take(&mut self, dt: f32) -> [f32; N] {
        let forget = (-dt / if self.low > DROP_S { DROP_PEAK_S } else { PEAK_S }).exp();
        for i in 0..N {
            let rms = if self.n == 0 { 0.0 } else { (self.sum[i] / self.n as f32).sqrt() };
            let e = &mut self.env[i];
            // Anında yükselir (vuruş kaçmaz), banda göre söner.
            *e = if rms > *e { rms } else { (*e * (-dt / self.release[i]).exp()).max(rms) };
            self.peak[i] = (self.peak[i] * forget).max(*e).max(FLOOR);
        }
        // Bir bandın sızıntısı tek başına "tam" sayılmasın: en güçlü bandın
        // tepesinin bir kısmı herkes için alt sınırdır.
        let max = |v: &[f32; N]| v.iter().fold(0.0f32, |a, &b| a.max(b));
        let top = max(&self.peak);
        let until = if self.low > DROP_S { DROP_END } else { DROP };
        self.low = if max(&self.env) < top * until { self.low + dt } else { 0.0 };
        let mut out = [0.0; N];
        for i in 0..N {
            let v = ((self.env[i] / self.peak[i].max(top * SHARED) - GATE) / (1.0 - GATE)).clamp(0.0, 1.0);
            // Kare: yüksek kısımlar ayrışsın, çubuklar hep tepede durmasın.
            out[i] = v * v;
        }
        self.sum = [0.0; N];
        self.n = 0;
        out
    }
}
