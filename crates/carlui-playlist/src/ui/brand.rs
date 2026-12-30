//! Servislerin küçük tanıtıcı işaretleri: kendi renginde zemin ve sade bir
//! şekil. Renkler temaya göre değişmez.

use crate::model::Service;
use carlui_ui::{
    paint::{Painter, R},
    tone,
};

const WHITE: u32 = 0xFFFFFF;

/// Yay noktaları: merkez, yarıçap, derece aralığı.
fn arc(cx: f32, cy: f32, rad: f32, from: f32, to: f32) -> Vec<(f32, f32)> {
    (0..=16)
        .map(|i| {
            let a = (from + (to - from) * i as f32 / 16.0).to_radians();
            (cx + rad * a.cos(), cy + rad * a.sin())
        })
        .collect()
}

/// `r` kare olmalı.
pub fn draw<A: Clone>(p: &Painter<A>, s: Service, r: R) {
    let u = r.w;
    let at = |x: f32, y: f32| (r.x + x * u, r.y + y * u);
    tone::literal(|| match s {
        Service::Spotify => {
            p.round_exact(r, u / 2.0, 0x1DB954, 1.0);
            for (rad, w, y) in [(0.62, 0.085, 0.95), (0.47, 0.072, 0.97), (0.33, 0.06, 1.0)] {
                let (cx, cy) = at(0.46, y);
                p.poly(&arc(cx, cy, rad * u, -118.0, -57.0), false, None, Some((0x10151A, 1.0, w * u)));
            }
        }
        Service::YouTube => {
            p.round_exact(R::new(r.x, r.y + 0.15 * u, u, 0.7 * u), 0.18 * u, 0xFF0033, 1.0);
            p.poly(&[at(0.40, 0.35), at(0.67, 0.50), at(0.40, 0.65)], true, Some((WHITE, 1.0)), None);
        }
        Service::Apple => {
            p.round_exact(r, 0.23 * u, 0xFA2D48, 1.0);
            note(p, r, WHITE);
        }
        Service::Deezer => {
            p.round_exact(r, 0.23 * u, 0xA238FF, 1.0);
            for (i, h) in [0.22, 0.42, 0.56, 0.34, 0.48].into_iter().enumerate() {
                let (x, y) = at(0.19 + i as f32 * 0.13, 0.78 - h);
                p.fill(R::new(x, y, 0.09 * u, h * u), WHITE, 1.0);
            }
        }
        Service::Itunes => {
            p.round_exact(r, u / 2.0, 0xEA4CC0, 1.0);
            p.round_exact(r.inset(0.07 * u), 0.43 * u, WHITE, 1.0);
            note(p, r.inset(0.08 * u), 0xD93BB0);
        }
    });
}

/// İki başlı nota.
fn note<A: Clone>(p: &Painter<A>, r: R, c: u32) {
    let u = r.w;
    let at = |x: f32, y: f32| (r.x + x * u, r.y + y * u);
    p.poly(&[at(0.37, 0.30), at(0.71, 0.22), at(0.71, 0.33), at(0.37, 0.41)], true, Some((c, 1.0)), None);
    for (x, y) in [(0.37, 0.70), (0.67, 0.62)] {
        let (sx, sy) = at(x, 0.27);
        p.fill(R::new(sx, sy, 0.05 * u, (y - 0.27) * u), c, 1.0);
        let (hx, hy) = at(x - 0.12, y - 0.07);
        p.round_exact(R::new(hx, hy, 0.17 * u, 0.14 * u), 0.07 * u, c, 1.0);
    }
}
