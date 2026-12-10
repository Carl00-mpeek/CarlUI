//! Adadaki bildirim göstergesi: yuvarlak içinde sayı yerine bildirim gelen
//! uygulamaların küçük logoları (Claude, WhatsApp…) ve en sağda gri, sade
//! toplam sayı (en çok "9+"). Logo arttıkça hap biraz uzar, logolar da
//! hafifçe üst üste biner.

use super::*;

/// Logo çapı.
const LOGO: f32 = 16.0;
/// En çok bu kadar logo gösterilir (en yeniler).
pub const MAX_LOGOS: usize = 4;
/// Logo sayısına göre iki logo arasındaki adım: arttıkça sıkışır.
fn step(n: usize) -> f32 {
    match n {
        0 | 1 => LOGO,
        2 => LOGO - 3.0,
        _ => LOGO - 6.0,
    }
}

/// Bildirimlerden, her uygulamadan bir tane olmak üzere en yeni logolar.
pub fn distinct(notes: &[Note]) -> Vec<&Note> {
    let mut out: Vec<&Note> = Vec::new();
    for n in notes.iter().rev() {
        let key = |x: &Note| if x.aumid.is_empty() { x.app.clone() } else { x.aumid.clone() };
        if !out.iter().any(|o| key(o) == key(n)) {
            out.push(n);
        }
        if out.len() == MAX_LOGOS {
            break;
        }
    }
    out
}

/// Sayı metni: 9'dan fazlası "9+".
pub fn count_text(n: usize) -> String {
    if n > 9 { "9+".into() } else { n.to_string() }
}

impl Island {
    /// Göstergeyi kendi kabında kurar; kabı ve genişliğini döndürür. Kab,
    /// hap yüksekliği `h` içinde dikey ortalanmış olarak yerleştirilmelidir.
    pub(super) fn badge(&mut self, gfx: &Gfx, apps: &[&Note], total: usize, h: f32) -> Result<(ContainerVisual, f32)> {
        let s = self.s;
        let c = self.comp.CreateContainerVisual()?;
        let kids = c.Children()?;
        let px = (LOGO * s).round();
        let y = ((h - px) / 2.0).round();
        let st = (step(apps.len()) * s).round();
        // Eskiler altta, en yeni en üstte ve en solda.
        let mut x = 0.0;
        let mut placed = Vec::new();
        for n in apps {
            let v = self.hub_icon(gfx, n, px)?;
            v.SetOffset(v3(x, y))?;
            placed.push(v);
            x += st;
        }
        for v in placed.iter().rev() {
            kids.InsertAtTop(v)?;
        }
        let logos_w = if apps.is_empty() { 0.0 } else { x - st + px };
        let txt = count_text(total);
        let (t, tw, th) = carlui_ui::tone::literal(|| self.label(gfx, &txt, 11.0, true, 30.0 * s, 0.5))?;
        let tx = if apps.is_empty() { 0.0 } else { logos_w + 5.0 * s };
        let (_, cy) = self.text.ink(&txt, 11.0 * s, true, 30.0 * s).map_or((tw / 2.0, th / 2.0), |i| (i.mid_x(), i.mid_y()));
        Self::place(&t, tx.round(), (h / 2.0 - cy).round())?;
        kids.InsertAtTop(&t)?;
        let w = (tx + tw).round();
        c.SetSize(v2(w, h))?;
        Ok((c, w))
    }
}
