//! Bu modül "ekolayzırın üç çubuğu sesin neresine bakacak?" sorununu çözüyor:
//! gelen örnekler iki tek kutuplu alçak geçiren süzgeçle bas, orta ve tiz
//! bantlarına ayrılır; her bandın enerjisi hızlı yükselen, yavaş sönen bir
//! zarfa dönüşür. Ses yüksekliği her bilgisayarda farklı olduğundan her bant
//! kendi yakın geçmişteki tepesine göre ölçeklenir (otomatik kazanç); böylece
//! kısık sesle de çubuklar aynı boyda oynar. Eşikler de sabit değil, o tepeye
//! oranlıdır: kısık müziğin zayıf orta ve tiz bantları eşiğin altında kalmaz.
//! Yalnızca duyulmayacak kadar kısık ses (gürültü) büyütülmez.

use std::f32::consts::TAU;

/// Bas/orta ve orta/tiz sınırları (Hz).
const LOW_HZ: f32 = 220.0;
const HIGH_HZ: f32 = 2400.0;
/// Zarfın sönme ve tepenin unutulma süreleri (sn).
const RELEASE_S: f32 = 0.14;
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

pub struct Bands {
    a_lo: f32,
    a_hi: f32,
    lp_lo: f32,
    lp_hi: f32,
    sum: [f32; 3],
    n: u32,
    env: [f32; 3],
    peak: [f32; 3],
    /// Genel seviyenin ne kadardır tepenin çok altında olduğu (sn).
    low: f32,
}

fn coef(hz: f32, rate: u32) -> f32 {
    1.0 - (-TAU * hz / rate.max(1) as f32).exp()
}

impl Bands {
    pub fn new(rate: u32) -> Self {
        Self { a_lo: coef(LOW_HZ, rate), a_hi: coef(HIGH_HZ, rate), lp_lo: 0.0, lp_hi: 0.0, sum: [0.0; 3], n: 0, env: [0.0; 3], peak: [FLOOR; 3], low: 0.0 }
    }

    /// Tek (mono) örnek ekler.
    pub fn push(&mut self, x: f32) {
        self.lp_lo += self.a_lo * (x - self.lp_lo);
        self.lp_hi += self.a_hi * (x - self.lp_hi);
        let v = [self.lp_lo, self.lp_hi - self.lp_lo, x - self.lp_hi];
        for (s, v) in self.sum.iter_mut().zip(v) {
            *s += v * v;
        }
        self.n += 1;
    }

    /// Son çağrıdan beri gelen örneklerin bant seviyeleri (0..1). `dt`: geçen süre (sn).
    pub fn take(&mut self, dt: f32) -> [f32; 3] {
        let release = (-dt / RELEASE_S).exp();
        let forget = (-dt / if self.low > DROP_S { DROP_PEAK_S } else { PEAK_S }).exp();
        for i in 0..3 {
            let rms = if self.n == 0 { 0.0 } else { (self.sum[i] / self.n as f32).sqrt() };
            let e = &mut self.env[i];
            *e = if rms > *e { *e + (rms - *e) * 0.7 } else { (*e * release).max(rms) };
            self.peak[i] = (self.peak[i] * forget).max(*e).max(FLOOR);
        }
        // Bir bandın sızıntısı tek başına "tam" sayılmasın: en güçlü bandın
        // tepesinin bir kısmı herkes için alt sınırdır.
        let max = |v: &[f32; 3]| v.iter().fold(0.0f32, |a, &b| a.max(b));
        let top = max(&self.peak);
        let until = if self.low > DROP_S { DROP_END } else { DROP };
        self.low = if max(&self.env) < top * until { self.low + dt } else { 0.0 };
        let mut out = [0.0; 3];
        for i in 0..3 {
            let v = ((self.env[i] / self.peak[i].max(top * SHARED) - GATE) / (1.0 - GATE)).clamp(0.0, 1.0);
            // Kare: yüksek kısımlar ayrışsın, çubuklar hep tepede durmasın.
            out[i] = v * v;
        }
        self.sum = [0.0; 3];
        self.n = 0;
        out
    }
}
