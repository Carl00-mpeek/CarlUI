//! Sığmayan metni ortadan kısaltma (dosya adının sonu görünür kalır).

use carlui_ui::paint::Painter;

/// `max` genişliğe sığmayan metni ortadan "…" ile kısaltır; karakter sayar.
pub fn shorten<A: Clone>(p: &Painter<A>, s: &str, size: f32, max: f32) -> String {
    let w = p.fonts.width(s, size, false);
    if w <= max {
        return s.to_string();
    }
    cut(s, ((s.chars().count() as f32 * max / w) as usize).saturating_sub(2))
}

/// En çok `keep` karakter: baştan %40, kalanı sondan.
pub fn cut(s: &str, keep: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    if c.len() <= keep {
        return s.to_string();
    }
    let head = keep * 2 / 5;
    let mut out: String = c[..head].iter().collect();
    out.push('…');
    out.extend(&c[c.len() - (keep - head)..]);
    out
}
