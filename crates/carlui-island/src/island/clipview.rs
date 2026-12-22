//! Bu modül adadaki pano geçmişini çiziyor: üstte süzgeç kutusu, solda kayıt
//! listesi (resimler küçük resimle), sağda büyük önizleme.
//!
//! Önizleme "fareyle sağa sola / yukarı aşağı bakamıyorum" sorununu şöyle
//! çözüyor: içerik (resim ya da metin) bir kez tam boyutlu bir yüzeye çizilir,
//! kırpılmış bir pencerenin içinde durur. Tekerlek, Shift+tekerlek (ya da yatay
//! tekerlek), sürükleme ve ok tuşları yalnızca bu yüzeyin konumunu değiştirir;
//! Ctrl+tekerlek imlecin altındaki noktayı sabit tutarak yakınlaştırır. Yeniden
//! çizim yoktur, kaydırma compositor'de yumuşak bir spring ile akar.
//!
//! "Önizleme küçük, düzenleme ayrı pencerede kötü duruyor" sorununu da kartla
//! çözüyor: resimde göz düğmesine (ya da resme) basınca resim önizleme
//! kutusundan büyüyerek panelin üstüne çıkar; orada sürüklenir, yakınlaştırılır.
//! Metne tıklayınca önizleme kutusu panelin dışına taşarak genişler ve metin
//! orada, kartın içinde düzenlenir. Kart, hapın üstündeki kırpılmayan katmanda
//! (overlay) durduğu için panel sınırının dışına çıkabilir.
//!
//! Dosyalar:
//! - `preview`: Önizlemenin kaydırma, yakınlaştırma ve sürüklemesi
//! - `card`: Önizlemeden büyüyen kart: açma, kapama, düzenleme alanı ve silme onayı

use super::*;
use crate::clipper::{Act, ClipMode, ClipView, ROWS};
use carlui_clip::store::{ago, Clip, Kind};

mod card;
mod preview;

const W: f32 = 440.0;
const PAD: f32 = 10.0;
const FIELD: f32 = 36.0;
const ROW: f32 = 46.0;
const LIST_W: f32 = 172.0;
const GAP: f32 = 8.0;
const PV_HEAD: f32 = 32.0;
const HINT: f32 = 26.0;
/// Önizleme yüzeyinin en uzun kenarı (daha büyük resimler küçültülür).
const MAX_SURFACE: f32 = 4096.0;
/// Önizlemede gösterilen en fazla karakter.
const MAX_CHARS: usize = 40_000;
/// Kartın zemini (düzenleyicinin arka planı da aynı renk olmalı).
const CARD_BG: Rgba = Rgba(30, 30, 32, 255);
const CARD_HEAD: f32 = 36.0;
/// Kart gölgesi için tıklama bölgesine eklenen pay.
const CARD_SHADOW: f32 = 40.0;

pub struct Card {
    root: LayerVisual,
    /// Kaydet (0) ve X (1) düğmeleri (içerik koordinatı).
    buttons: Vec<(u8, RECT)>,
    /// Hedef dikdörtgen (panel içerik koordinatı; eksi olabilir, panelden taşar).
    to: (f32, f32, f32, f32),
    /// Düzenleyici gelene kadar görünen metin.
    ghost: Option<SpriteVisual>,
    /// Düzenleyici penceresinin yeri (içerik koordinatı).
    edit: (f32, f32, f32, f32),
}

/// Panelin boyutu (fiziksel piksel); pencere fareye göre buna bakılarak yerleştirilir.
pub fn panel_size(s: f32) -> (f32, f32) {
    let h = (10.0 * s).round() + (FIELD * s).round() + (8.0 * s).round() + ROWS as f32 * (ROW * s).round() + (8.0 * s).round() + (HINT * s).round();
    ((W * s).round(), (h + 4.0 * s).round())
}

#[derive(Default)]
pub struct Preview {
    key: String,
    inner: Option<ContainerVisual>,
    vbar: Option<(ShapeVisual, CompositionRoundedRectangleGeometry)>,
    hbar: Option<(ShapeVisual, CompositionRoundedRectangleGeometry)>,
    /// İçerik boyutu (yakınlaştırma 1'de) ve görünen pencere.
    cw: f32,
    ch: f32,
    vw: f32,
    vh: f32,
    /// Görünen pencerenin hap içindeki sol üst köşesi.
    ox: f32,
    oy: f32,
    pub zoom: f32,
    fit: f32,
    pub x: f32,
    pub y: f32,
    pub image: bool,
    drag: Option<(i32, i32, f32, f32)>,
    surfaces: Vec<(String, CompositionDrawingSurface, f32, f32)>,
    thumbs: HashMap<String, Option<CompositionDrawingSurface>>,
    /// Kaydırma göstergelerinin bağlı olduğu katmanın içerik koordinatı
    /// (önizleme kutusunda 0, kartta kartın sol üstü).
    origin: (f32, f32),
    /// Önizleme kutusu (içerik koordinatı), içindeki yüzeyin anahtarı ve türü.
    pane: (f32, f32, f32, f32),
    pane_key: String,
    pub pane_image: bool,
    pub card: Option<Card>,
    card_old: Vec<LayerVisual>,
}

/// Resmi (gerekirse küçülterek) yüzeye çizer; (yüzey, genişlik, yükseklik).
fn picture(gfx: &Gfx, bytes: &[u8]) -> Option<(CompositionDrawingSurface, f32, f32)> {
    let (conv, w, h) = decode(gfx, bytes)?;
    let k = (MAX_SURFACE / w.max(h) as f32).min(1.0);
    let (sw, sh) = ((w as f32 * k).round().max(1.0), (h as f32 * k).round().max(1.0));
    let src: IWICBitmapSource = unsafe {
        if k < 1.0 {
            let sc = gfx.wic.CreateBitmapScaler().ok()?;
            sc.Initialize(&conv, sw as u32, sh as u32, WICBitmapInterpolationModeFant).ok()?;
            sc.cast().ok()?
        } else {
            conv.cast().ok()?
        }
    };
    let surf = gfx
        .surface(sw, sh, |dc| unsafe {
            let bmp = dc.CreateBitmapFromWicBitmap(&src, None)?;
            let dest = D2D_RECT_F { left: 0.0, top: 0.0, right: sw, bottom: sh };
            dc.DrawBitmap(&bmp, Some(&dest), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
            Ok(())
        })
        .ok()?;
    Some((surf, sw, sh))
}

/// Gizli kayıtların listede ve önizlemede görünen hâli.
const MASK: &str = "••••••••";

fn first_line(c: &Clip) -> String {
    if c.secret {
        return MASK.into();
    }
    match c.kind {
        Kind::Image => t!("Resim", "Image").into(),
        Kind::Files => {
            let n = c.text.lines().count();
            let first = c.text.lines().next().unwrap_or_default();
            let name = std::path::Path::new(first).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| first.to_string());
            if n > 1 { format!("{name} +{}", n - 1) } else { name }
        }
        Kind::Text => c.text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default().chars().take(200).collect(),
        Kind::Vault => c.text.clone(),
    }
}

fn describe(c: &Clip) -> String {
    if c.secret {
        return if c.pinned { t!("gizli · sabit", "hidden · pinned").into() } else { t!("gizli · kısa süre sonra silinir", "hidden · deleted soon").into() };
    }
    match c.kind {
        Kind::Image => format!("{}×{}", c.w, c.h),
        Kind::Files => t!(format!("{} dosya", c.text.lines().count()), format!("{} files", c.text.lines().count())),
        Kind::Text => {
            let n = c.text.chars().count();
            let lines = c.text.lines().count();
            if lines > 1 { t!(format!("{n} karakter · {lines} satır"), format!("{n} characters · {lines} lines")) } else { t!(format!("{n} karakter"), format!("{n} characters")) }
        }
        Kind::Vault => {
            let left = ((c.expires - carlui_clip::store::now_ms()) / 1000).max(0);
            t!(format!("tek kullanımlık · {left} sn"), format!("one-time · {left} s"))
        }
    }
}

impl Island {
    fn caret(&self, kids: &VisualCollection, x: f32, y: f32, h: f32) -> Result<()> {
        let (caret, _) = self.rrect((2.0 * self.s).round(), h, 1.0 * self.s, &self.accent_brush()?)?;
        Self::place(&caret, x, y)?;
        let blink = self.comp.CreateScalarKeyFrameAnimation()?;
        let step = self.comp.CreateStepEasingFunction()?;
        blink.InsertKeyFrame(0.0, 1.0)?;
        blink.InsertKeyFrameWithEasingFunction(0.5, 0.0, &step)?;
        blink.InsertKeyFrameWithEasingFunction(1.0, 1.0, &step)?;
        blink.SetDuration(ts(1060))?;
        blink.SetDelayTime(ts(500))?;
        blink.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        caret.StartAnimation(h!("Opacity"), &blink)?;
        kids.InsertAtTop(&caret)
    }

    fn glyph_box(&self, gfx: &Gfx, glyph: char, px: f32) -> Result<Visual> {
        let c = self.comp.CreateContainerVisual()?;
        let (bg, _) = self.rrect(px, px, self.theme.corner(px, px, self.s), &self.solid(Rgba(255, 255, 255, 0x16))?)?;
        c.Children()?.InsertAtTop(&bg)?;
        let g = self.text.glyph(gfx, glyph, (px * 0.5).round(), 0.85)?;
        c.Children()?.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, (px - g.width) / 2.0, (px - g.height) / 2.0)?)?;
        c.cast()
    }

    /// Satır simgesi: resimde küçük resim, diğerlerinde simge.
    fn clip_icon(&mut self, gfx: &Gfx, v: &ClipView, c: &Clip, px: f32) -> Result<Visual> {
        if c.kind == Kind::Image {
            if !self.clip_pv.thumbs.contains_key(&c.id) {
                let bytes = std::fs::read(v.store.thumb_path(c)).or_else(|_| std::fs::read(v.store.image_path(c))).ok();
                let surf = bytes.and_then(|b| image_surface(gfx, &b, px, false));
                if self.clip_pv.thumbs.len() > 300 {
                    self.clip_pv.thumbs.clear();
                }
                self.clip_pv.thumbs.insert(c.id.clone(), surf);
            }
            if let Some(Some(surf)) = self.clip_pv.thumbs.get(&c.id) {
                let sp = self.sprite(surf, px, px, 0.0, 0.0)?;
                let g = self.comp.CreateRoundedRectangleGeometry()?;
                g.SetSize(v2(px, px))?;
                let r = self.theme.corner(px, px, self.s);
                g.SetCornerRadius(v2(r, r))?;
                sp.SetClip(&self.comp.CreateGeometricClipWithGeometry(&g)?)?;
                return sp.cast();
            }
            return self.glyph_box(gfx, '\u{EB9F}', px);
        }
        let glyph = match c.kind {
            _ if c.secret => '\u{E72E}',
            Kind::Vault => '\u{E72E}',
            Kind::Files => '\u{E8B7}',
            _ => '\u{E8A5}',
        };
        self.glyph_box(gfx, glyph, px)
    }

    /// Önizleme içeriğinin yüzeyi (son birkaç tanesi saklanır).
    fn preview_surface(&mut self, gfx: &Gfx, v: &ClipView, c: &Clip, key: &str, wrap_w: f32) -> Option<(CompositionDrawingSurface, f32, f32)> {
        if let Some((_, s, w, h)) = self.clip_pv.surfaces.iter().find(|x| x.0 == key) {
            return Some((s.clone(), *w, *h));
        }
        let made = match c.kind {
            Kind::Image => std::fs::read(v.store.image_path(c)).ok().and_then(|b| picture(gfx, &b)),
            Kind::Vault => {
                let note = format!(
                    "{MASK}{MASK}\n\n{}",
                    t!(
                        "Carl Vault kaydı. Değer panoda değil, kasada.\nEnter: kasa değeri bu panodan önceki pencereye yazar.\nTek kullanımlık; 60 sn içinde geçersiz olur ve geçmişe kaydedilmez.",
                        "Carl Vault item. The value is in the vault, not on the clipboard.\nEnter: the vault types it into the window you came from.\nOne-time; it expires within 60 s and isn't saved to history."
                    )
                );
                self.text.render_block(gfx, &note, 13.0 * self.s, Some(wrap_w), 8192.0, 0.6).ok().map(|r| (r.surface, r.width, r.height))
            }
            _ if c.secret => {
                let note = format!(
                    "{MASK}{MASK}\n\n{}\n{}",
                    t!("Şifre ya da anahtar gibi göründüğü için gizli.\nEnter ile yine yapıştırabilirsin.", "Hidden because it looks like a password or key.\nYou can still paste it with Enter."),
                    if c.pinned { t!("Sabitlendiği için silinmez.", "Pinned, so it won't be deleted.") } else { t!("Sabitlemezsen kısa süre sonra geçmişten silinir.", "Unless pinned, it is removed from history soon.") }
                );
                self.text.render_block(gfx, &note, 13.0 * self.s, Some(wrap_w), 8192.0, 0.6).ok().map(|r| (r.surface, r.width, r.height))
            }
            _ => {
                let mut t: String = c.text.chars().take(MAX_CHARS).collect();
                if c.text.chars().count() > MAX_CHARS {
                    t.push_str("\n…");
                }
                let t = t.replace('\t', "    ");
                self.text
                    .render_block(gfx, &t, 13.5 * self.s, (v.wrap || c.kind == Kind::Files).then_some(wrap_w), 8192.0, 0.92)
                    .ok()
                    .map(|r| (r.surface, r.width, r.height))
            }
        }?;
        if self.clip_pv.surfaces.len() >= 4 {
            self.clip_pv.surfaces.remove(0);
        }
        self.clip_pv.surfaces.push((key.to_string(), made.0.clone(), made.1, made.2));
        Some(made)
    }

    pub(super) fn build_clip(&mut self, gfx: &Gfx, kids: &VisualCollection, m: &Model) -> Result<(f32, f32)> {
        let s = self.s;
        let w = (W * s).round();
        let pad = (PAD * s).round();
        let fw = w - 2.0 * pad;
        let Some(v) = m.clip.as_ref() else { return Ok((w, (36.0 * s).round())) };

        // ---- Süzgeç kutusu ----
        let fy = (10.0 * s).round();
        let fh = (FIELD * s).round();
        let (field, _) = self.rrect(fw, fh, self.theme.corner(fw, fh, s), &self.solid(Rgba(255, 255, 255, 0x12))?)?;
        Self::place(&field, pad, fy)?;
        kids.InsertAtTop(&field)?;
        let g = self.text.glyph(gfx, '\u{E77F}', (16.0 * s).round(), 0.6)?;
        kids.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, pad + 14.0 * s, fy + (fh - g.height) / 2.0)?)?;
        let total = v.store.items.len();
        let count = if v.filter.is_empty() { t!(format!("{total} kayıt"), format!("{total} items")) } else { format!("{} / {total}", v.items.len()) };
        let (cl, cw, ch) = self.label(gfx, &count, 11.5, false, 120.0 * s, 0.45)?;
        Self::place(&cl, pad + fw - 14.0 * s - cw, fy + (fh - ch) / 2.0)?;
        kids.InsertAtTop(&cl)?;
        let tx = (pad + 42.0 * s).round();
        let tmax = fw - 42.0 * s - cw - 30.0 * s;
        let size = 14.0;
        if v.filter.is_empty() {
            let (p, _, ph) = self.label(gfx, t!("Panoda ara…", "Search clipboard…"), size, false, tmax, 0.4)?;
            Self::place(&p, tx, fy + (fh - ph) / 2.0)?;
            kids.InsertAtTop(&p)?;
        } else {
            if v.all {
                let Rgba(r, g, b, _) = self.accent_colors().0;
                let h = (22.0 * s).round();
                let w = self.text.measure(v.filter, size * s, false).min(tmax).round();
                let (mark, _) = self.rrect(w, h, 3.0 * s, &self.solid(Rgba(r, g, b, 115))?)?;
                Self::place(&mark, tx, fy + (fh - h) / 2.0)?;
                kids.InsertAtTop(&mark)?;
            }
            let (q, _, qh) = self.label(gfx, v.filter, size, false, tmax, 0.96)?;
            Self::place(&q, tx, fy + (fh - qh) / 2.0)?;
            kids.InsertAtTop(&q)?;
        }
        let cx = tx + self.text.measure(v.filter, size * s, false).min(tmax);
        if !v.all {
            self.caret(kids, cx.round(), fy + (fh - 20.0 * s) / 2.0, (20.0 * s).round())?;
        }

        // ---- Liste ----
        let by = fy + fh + (8.0 * s).round();
        let rh = (ROW * s).round();
        let bh = ROWS as f32 * rh;
        let lw = (LIST_W * s).round();
        let n = match v.mode {
            ClipMode::List => v.items.len(),
            ClipMode::Actions => v.actions.len(),
        };
        let shown = n.saturating_sub(v.scroll).min(ROWS);
        let sel = if v.mode == ClipMode::List { v.sel } else { v.act_sel };
        if sel >= v.scroll && sel < v.scroll + shown {
            self.highlight(kids, pad, by + (sel - v.scroll) as f32 * rh, lw, rh, (12.0 * s).round())?;
        }
        for r in 0..shown {
            let i = v.scroll + r;
            let ry = by + r as f32 * rh;
            let ipx = (28.0 * s).round();
            let x = pad + 10.0 * s + ipx + 10.0 * s;
            let tmax = pad + lw - x - 10.0 * s;
            match v.mode {
                ClipMode::List => {
                    let c = v.items[i];
                    let icon = self.clip_icon(gfx, v, c, ipx)?;
                    Self::place(&icon, pad + 10.0 * s, ry + (rh - ipx) / 2.0)?;
                    kids.InsertAtTop(&icon)?;
                    let pin_w = if c.pinned { 18.0 * s } else { 0.0 };
                    let (t, _, th) = self.label(gfx, &first_line(c), 13.0, true, tmax - pin_w, 0.95)?;
                    let sub = format!("{} · {}", ago(c.time), describe(c));
                    let (st, _, sh) = self.label(gfx, &sub, 11.0, false, tmax, 0.5)?;
                    let top = ry + (rh - th - sh) / 2.0;
                    Self::place(&t, x, top)?;
                    Self::place(&st, x, top + th)?;
                    kids.InsertAtTop(&t)?;
                    kids.InsertAtTop(&st)?;
                    if c.pinned {
                        let g = self.text.glyph(gfx, '\u{E718}', (12.0 * s).round(), 0.8)?;
                        kids.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, pad + lw - 10.0 * s - g.width, top + (th - g.height) / 2.0)?)?;
                    }
                }
                ClipMode::Actions => {
                    let a = &v.actions[i];
                    let g = self.text.glyph(gfx, a.glyph, (15.0 * s).round(), 0.85)?;
                    kids.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, pad + 10.0 * s + (ipx - g.width) / 2.0, ry + (rh - g.height) / 2.0)?)?;
                    let confirm = v.confirm_clear && a.act == Act::Clear && i == v.act_sel;
                    let (k, kw, kh) = if a.key.is_empty() { (None, 0.0, 0.0) } else {
                        let (l, lw2, lh) = self.label(gfx, a.key, 10.5, false, 90.0 * s, 0.4)?;
                        (Some(l), lw2, lh)
                    };
                    let label = if confirm { t!("Onaylamak için tekrar Enter", "Press Enter again to confirm") } else { a.label.as_str() };
                    let (t, _, th) = self.label(gfx, label, 12.5, false, tmax - kw - 6.0 * s, if confirm { 1.0 } else { 0.92 })?;
                    Self::place(&t, x, ry + (rh - th) / 2.0)?;
                    kids.InsertAtTop(&t)?;
                    if let Some(k) = k {
                        Self::place(&k, pad + lw - 10.0 * s - kw, ry + (rh - kh) / 2.0)?;
                        kids.InsertAtTop(&k)?;
                    }
                }
            }
            self.hits.push((Hit::ClipRow(i), RECT { left: pad as i32, top: ry as i32, right: (pad + lw) as i32, bottom: (ry + rh) as i32 }));
        }
        if n == 0 {
            let msg = if v.filter.is_empty() { t!("Pano geçmişi boş.\nBir şey kopyalayınca burada görünür.", "Clipboard history is empty.\nCopied items will appear here.") } else { t!("Eşleşen kayıt yok.", "No matching items.") };
            let r = self.text.render_block(gfx, msg, 12.5 * s, Some(lw - 20.0 * s), 400.0 * s, 0.5)?;
            kids.InsertAtTop(&self.sprite(&r.surface, r.width, r.height, pad + 10.0 * s, by + 14.0 * s)?)?;
        }
        if n > ROWS {
            let track = bh - 8.0 * s;
            let th = (track * ROWS as f32 / n as f32).max(18.0 * s);
            let top = (track - th) * v.scroll as f32 / (n - ROWS) as f32;
            let (sb, _) = self.rrect((3.0 * s).round(), th.round(), 1.5 * s, &self.solid(Rgba(255, 255, 255, 0x40))?)?;
            Self::place(&sb, pad + lw + 2.0 * s, by + 4.0 * s + top)?;
            kids.InsertAtTop(&sb)?;
        }

        // ---- Önizleme ----
        let px0 = pad + lw + (GAP * s).round();
        let pw = pad + fw - px0;
        let (pbg, _) = self.rrect(pw, bh, self.theme.corner(pw, bh, s), &self.solid(Rgba(255, 255, 255, 0x0C))?)?;
        Self::place(&pbg, px0, by)?;
        kids.InsertAtTop(&pbg)?;
        let current = v.items.get(v.sel).copied();
        let ph = (PV_HEAD * s).round();
        let (vx, vy, vw, vh) = (px0 + 6.0 * s, by + ph, pw - 12.0 * s, bh - ph - 6.0 * s);
        // Kart açıkken kaydırma durumu karta aittir; önizleme yalnızca çizilir.
        let card_open = self.clip_pv.card.is_some();
        if !card_open {
            self.clip_pv.inner = None;
            self.clip_pv.vbar = None;
            self.clip_pv.hbar = None;
            self.clip_pv.origin = (0.0, 0.0);
        }
        self.clip_pv.pane = (px0, by, pw, bh);
        self.clip_pv.pane_image = current.is_some_and(|c| c.kind == Kind::Image);
        if let Some(c) = current {
            // Başlık şeridi: tür + boyut solda, düğmeler sağda.
            let kind = match c.kind {
                Kind::Text => t!("Metin", "Text"),
                Kind::Image => t!("Resim", "Image"),
                Kind::Files => t!("Dosyalar", "Files"),
                Kind::Vault => "Carl Vault",
            };
            let mut buttons: Vec<(u8, char, f32)> = Vec::new();
            if c.kind == Kind::Text {
                buttons.push((0, '\u{E70F}', 0.85));
            }
            if c.kind == Kind::Image {
                buttons.push((3, '\u{E890}', 0.9));
            }
            // Kasa belirteci sabitlenemez.
            if c.kind != Kind::Vault {
                buttons.push((1, '\u{E718}', if c.pinned { 1.0 } else { 0.55 }));
            }
            buttons.push((2, '\u{E74D}', 0.7));
            let bs = (26.0 * s).round();
            let mut bx = px0 + pw - 6.0 * s;
            for (id, glyph, alpha) in buttons.iter().rev() {
                bx -= bs;
                // Silme sorusu açıkken çöp kutusu kırmızımsı yanar.
                let fill = if *id == 1 && c.pinned {
                    self.accent_brush()?
                } else if *id == 2 && v.confirm_delete {
                    self.solid(Rgba(232, 72, 72, 0x55))?
                } else {
                    self.solid(Rgba(255, 255, 255, 0x10))?
                };
                let (bg, _) = self.rrect(bs, bs, 8.0 * s, &fill)?;
                Self::place(&bg, bx, by + (ph - bs) / 2.0 + 1.0 * s)?;
                kids.InsertAtTop(&bg)?;
                let g = carlui_ui::tone::literal_if(*id == 1 && c.pinned, || self.text.glyph(gfx, *glyph, (13.0 * s).round(), *alpha))?;
                kids.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, bx + (bs - g.width) / 2.0, by + (ph - g.height) / 2.0 + 1.0 * s)?)?;
                self.hits.push((Hit::ClipBtn(*id), RECT { left: bx as i32, top: by as i32, right: (bx + bs) as i32, bottom: (by + ph) as i32 }));
                bx -= 4.0 * s;
            }
            let info = format!("{kind} · {}", describe(c));
            let (il, _, ih) = self.label(gfx, &info, 11.5, false, bx - px0 - 20.0 * s, 0.55)?;
            Self::place(&il, px0 + 12.0 * s, by + (ph - ih) / 2.0 + 1.0 * s)?;
            kids.InsertAtTop(&il)?;

            // İçerik: kırpılmış pencere içinde kaydırılan yüzey.
            let inset = if c.kind == Kind::Image { 0.0 } else { (8.0 * s).round() };
            let key = format!("{}:{}:{}:{}:{}", c.id, c.hash, v.wrap, vw as i32, c.secret as u8 + c.pinned as u8 * 2);
            if let Some((surf, sw, sh)) = self.preview_surface(gfx, v, c, &key, vw - 2.0 * inset) {
                let vp = self.comp.CreateContainerVisual()?;
                vp.SetSize(v2(vw, vh))?;
                Self::place(&vp, vx, vy)?;
                let g = self.comp.CreateRoundedRectangleGeometry()?;
                g.SetSize(v2(vw, vh))?;
                let r = self.theme.corner(vw, vh, s);
                g.SetCornerRadius(v2(r, r))?;
                vp.SetClip(&self.comp.CreateGeometricClipWithGeometry(&g)?)?;
                let inner = self.comp.CreateContainerVisual()?;
                let (cw, ch) = (sw + 2.0 * inset, sh + 2.0 * inset);
                inner.SetSize(v2(cw, ch))?;
                inner.Children()?.InsertAtTop(&self.sprite(&surf, sw, sh, inset, inset)?)?;
                vp.Children()?.InsertAtTop(&inner)?;
                kids.InsertAtTop(&vp)?;
                self.clip_pv.pane_key = key.clone();
                if c.kind == Kind::Image {
                    // Resim burada sabit, sığdırılmış durur; büyütmek için göz düğmesi.
                    let fit = (vw / cw).min(vh / ch).min(1.0);
                    inner.SetScale(Vector3 { X: fit, Y: fit, Z: 1.0 })?;
                    inner.SetOffset(v3(((vw - cw * fit) / 2.0).round(), ((vh - ch * fit) / 2.0).round()))?;
                } else if card_open {
                    let p = &self.clip_pv;
                    inner.SetOffset(v3(-p.x.max(0.0), -p.y.max(0.0)))?;
                } else {
                    let bar = |me: &Self| me.rrect((4.0 * s).round(), (4.0 * s).round(), 2.0 * s, &me.solid(Rgba(255, 255, 255, 0x55))?);
                    let vb = bar(self)?;
                    let hb = bar(self)?;
                    kids.InsertAtTop(&vb.0)?;
                    kids.InsertAtTop(&hb.0)?;
                    let p = &mut self.clip_pv;
                    if p.key != key {
                        p.key = key;
                        p.zoom = 1.0;
                        p.x = 0.0;
                        p.y = 0.0;
                    }
                    (p.cw, p.ch, p.vw, p.vh, p.ox, p.oy, p.fit, p.image) = (cw, ch, vw, vh, vx, vy, 1.0, false);
                    p.zoom = 1.0;
                    p.inner = Some(inner);
                    p.vbar = Some(vb);
                    p.hbar = Some(hb);
                    self.pv_apply(false);
                }
            } else {
                let (l, lw2, lh) = self.label(gfx, t!("Önizleme yüklenemedi", "Preview could not be loaded"), 12.5, false, vw, 0.5)?;
                Self::place(&l, vx + (vw - lw2) / 2.0, vy + (vh - lh) / 2.0)?;
                kids.InsertAtTop(&l)?;
            }
            if v.confirm_delete {
                self.delete_confirm(gfx, kids, px0 + pw - 6.0 * s, by + ph + 2.0 * s)?;
            }
            self.hits.push((Hit::Preview, RECT { left: vx as i32, top: vy as i32, right: (vx + vw) as i32, bottom: (vy + vh) as i32 }));
        }

        // ---- İpucu satırı ----
        let mut y = by + bh + (8.0 * s).round();
        let hh = (HINT * s).round();
        let (sep, _) = self.rrect(fw, 1.0, 0.0, &self.solid(Rgba(255, 255, 255, 0x14))?)?;
        Self::place(&sep, pad, y)?;
        kids.InsertAtTop(&sep)?;
        if v.undo {
            // "Kayıt silindi   Ctrl+Z  [↶ Geri al]": birkaç saniye açık kalır.
            let g = self.text.glyph(gfx, '\u{E74D}', (11.0 * s).round(), 0.6)?;
            kids.InsertAtTop(&self.sprite(&g.surface, g.width, g.height, pad + 8.0 * s, y + (hh - g.height) / 2.0)?)?;
            let (l, _, lh) = self.label(gfx, v.hint, 11.0, false, fw * 0.5, 0.75)?;
            Self::place(&l, pad + 14.0 * s + g.width, y + (hh - lh) / 2.0)?;
            kids.InsertAtTop(&l)?;
            let (bl, blw, blh) = carlui_ui::tone::literal(|| self.label(gfx, t!("Geri al", "Undo"), 11.0, true, 100.0 * s, 1.0))?;
            let ug = carlui_ui::tone::literal(|| self.text.glyph(gfx, '\u{E7A7}', (11.0 * s).round(), 1.0))?;
            let bh2 = (20.0 * s).round();
            let bw = (blw + ug.width + 22.0 * s).round();
            let bx = pad + fw - 4.0 * s - bw;
            let bty = y + (hh - bh2) / 2.0;
            let (bg, _) = self.rrect(bw, bh2, bh2 / 2.0, &self.accent_brush()?)?;
            Self::place(&bg, bx, bty)?;
            kids.InsertAtTop(&bg)?;
            kids.InsertAtTop(&self.sprite(&ug.surface, ug.width, ug.height, bx + 8.0 * s, bty + (bh2 - ug.height) / 2.0)?)?;
            Self::place(&bl, bx + 12.0 * s + ug.width, bty + (bh2 - blh) / 2.0)?;
            kids.InsertAtTop(&bl)?;
            let (kl, klw, klh) = self.label(gfx, "Ctrl+Z", 10.5, false, 80.0 * s, 0.42)?;
            Self::place(&kl, bx - 8.0 * s - klw, y + (hh - klh) / 2.0)?;
            kids.InsertAtTop(&kl)?;
            self.hits.push((Hit::ClipBtn(6), RECT { left: (bx - 4.0 * s) as i32, top: y as i32, right: (bx + bw + 4.0 * s) as i32, bottom: (y + hh) as i32 }));
        } else {
            // Sağda "Tümünü temizle": ilk tık kırmızı "Emin misin?" olur, ikinci tık siler.
            let mut hint_w = fw - 16.0 * s;
            if v.mode == ClipMode::List && v.store.items.iter().any(|c| !c.pinned) {
                let sure = v.confirm_clear;
                let text = if sure { t!("Emin misin? Tekrar bas", "Sure? Click again") } else { t!("Tümünü temizle", "Clear all") };
                let (bl, blw, blh) = carlui_ui::tone::literal(|| self.label(gfx, text, 11.0, sure, 160.0 * s, if sure { 1.0 } else { 0.8 }))?;
                let tg = carlui_ui::tone::literal(|| self.text.glyph(gfx, '\u{E74D}', (11.0 * s).round(), if sure { 1.0 } else { 0.8 }))?;
                let bh2 = (20.0 * s).round();
                let bw = (blw + tg.width + 22.0 * s).round();
                let bx = pad + fw - 4.0 * s - bw;
                let bty = y + (hh - bh2) / 2.0;
                let fill = if sure { Rgba(232, 72, 72, 0xE0) } else { Rgba(255, 255, 255, 0x14) };
                let (bg, _) = self.rrect(bw, bh2, bh2 / 2.0, &self.solid(fill)?)?;
                Self::place(&bg, bx, bty)?;
                kids.InsertAtTop(&bg)?;
                kids.InsertAtTop(&self.sprite(&tg.surface, tg.width, tg.height, bx + 8.0 * s, bty + (bh2 - tg.height) / 2.0)?)?;
                Self::place(&bl, bx + 12.0 * s + tg.width, bty + (bh2 - blh) / 2.0)?;
                kids.InsertAtTop(&bl)?;
                self.hits.push((Hit::ClipBtn(7), RECT { left: (bx - 4.0 * s) as i32, top: y as i32, right: (bx + bw + 4.0 * s) as i32, bottom: (y + hh) as i32 }));
                hint_w = (bx - pad - 16.0 * s).max(0.0);
            }
            if !v.hint.is_empty() {
                let (l, _, lh) = self.label(gfx, v.hint, 10.5, false, hint_w, 0.42)?;
                Self::place(&l, pad + 8.0 * s, y + (hh - lh) / 2.0)?;
                kids.InsertAtTop(&l)?;
            }
        }
        y += hh;
        Ok((w, (y + 4.0 * s).round()))
    }
}
