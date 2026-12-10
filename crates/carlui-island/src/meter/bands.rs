//! Bu modül "ekolayzırın üç çubuğu sesin neresine bakacak?" sorununu çözüyor:
//! gelen örnekler iki tek kutuplu alçak geçiren süzgeçle bas, orta ve tiz
//! bantlarına ayrılır; her bandın enerjisi hızlı yükselen, yavaş sönen bir
//! zarfa dönüşür. Ses yüksekliği her bilgisayarda farklı olduğundan her bant
//! kendi yakın geçmişteki tepesine göre ölçeklenir (otomatik kazanç); böylece
//! kısık sesle de çubuklar oynar. Çok kısık ses (gürültü) büyütülmez.

use std::f32::consts::TAU;

/// Bas/orta ve orta/tiz sınırları (Hz).
const LOW_HZ: f32 = 220.0;
const HIGH_HZ: f32 = 2400.0;
/// Zarfın sönme ve tepenin unutulma süreleri (sn).
const RELEASE_S: f32 = 0.14;
const PEAK_S: f32 = 4.0;
/// Bundan kısık bant (RMS, ~-66 dB) sessiz sayılır (gürültü büyütülmez).
const GATE: f32 = 0.0005;
/// Tepe bundan aşağı inmez: kazanç en fazla buna göre büyütür. Kısık sesle
/// (uygulama ya da sistem sesi düşükken) de çubuklar tam oynasın diye düşük.
const FLOOR: f32 = 0.0015;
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
}

fn coef(hz: f32, rate: u32) -> f32 {
    1.0 - (-TAU * hz / rate.max(1) as f32).exp()
}

impl Bands {
    pub fn new(rate: u32) -> Self {
        Self { a_lo: coef(LOW_HZ, rate), a_hi: coef(HIGH_HZ, rate), lp_lo: 0.0, lp_hi: 0.0, sum: [0.0; 3], n: 0, env: [0.0; 3], peak: [FLOOR; 3] }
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
        let forget = (-dt / PEAK_S).exp();
        for i in 0..3 {
            let rms = if self.n == 0 { 0.0 } else { (self.sum[i] / self.n as f32).sqrt() };
            let e = &mut self.env[i];
            *e = if rms > *e { *e + (rms - *e) * 0.7 } else { (*e * release).max(rms) };
            self.peak[i] = (self.peak[i] * forget).max(*e).max(FLOOR);
        }
        // Bir bandın sızıntısı tek başına "tam" sayılmasın: en güçlü bandın
        // tepesinin bir kısmı herkes için alt sınırdır.
        let shared = self.peak.iter().fold(0.0f32, |a, &b| a.max(b)) * SHARED;
        let mut out = [0.0; 3];
        for i in 0..3 {
            let v = ((self.env[i] - GATE).max(0.0) / (self.peak[i].max(shared) - GATE)).clamp(0.0, 1.0);
            // Kare: yüksek kısımlar ayrışsın, çubuklar hep tepede durmasın.
            out[i] = v * v;
        }
        self.sum = [0.0; 3];
        self.n = 0;
        out
    }
}
