//! Üste binenler: bildirim, sürüklenen öğe, pencere, önizleme ve büyük resim.

use super::*;

pub(super) fn toast(ui: &mut Ui, p: &mut P, w: f32, h: f32) {
    let Some((lines, _, bad)) = &ui.toast else { return };
    let tw = lines.iter().enumerate().map(|(i, l)| p.fonts.width(l, 13.0, i == 0)).fold(0.0f32, f32::max).min(w * 0.6) + 32.0;
    let th = lines.len() as f32 * 20.0 + 16.0;
    let foot = if ui.job.is_some() || ui.pick.is_some() { BAR + GAP } else { 0.0 };
    let r = R::new(w - PAD - tw, h - PAD - foot - 8.0 - th, tw, th);
    p.round(r, 8.0, 0x1C1C22, 0.96);
    p.outline(r, 8.0, if *bad { RED } else { p.accent }, 0.7);
    for (i, l) in lines.iter().enumerate() {
        p.text(l, R::new(r.x + 14.0, r.y + 8.0 + i as f32 * 20.0, tw - 28.0, 20.0), 13.0, i == 0, if i > 0 && *bad { 0xFFB4B4 } else { TEXT }, 0.92, Align::Left);
    }
    p.hit(r, A::Nothing);
}

pub(super) fn ghost(ui: &mut Ui, p: &mut P, target: Option<(usize, Option<usize>)>) {
    let Some(n) = ui.dragging() else { return };
    let (x, y) = ui.drag_at;
    let to_zip = target.is_some_and(|(s, _)| matches!(ui.panels[s].loc, Loc::Zip(..)));
    let from_ro = ui.drag.as_ref().is_some_and(|d| ui.panels[d.side].read_only() || matches!(ui.panels[d.side].loc, Loc::Zip(..)));
    let side_by_side = alt();
    let copy = view::ctrl() || to_zip || from_ro;
    // Sol menüdeki bir klasörün (Masaüstü, İndirilenler…) üstünde.
    let to_side = !side_by_side && ui.side_target().is_some();
    let ok = target.is_some() || to_side || side_by_side;
    let (g, verb) = match target {
        _ if side_by_side => ('\u{E8A0}', t!("Yan yana aç", "Open side by side")),
        None if to_side && (view::ctrl() || from_ro) => ('\u{E8C8}', t!("Kopyala", "Copy")),
        None if to_side => ('\u{E8DE}', t!("Taşı", "Move")),
        None =>('\u{E711}', t!("Buraya bırakılamaz", "Can't drop here")),
        Some(_) if copy => ('\u{E8C8}', t!("Kopyala", "Copy")),
        Some(_) => ('\u{E8DE}', t!("Taşı", "Move")),
    };
    let label = t!(format!("{n} öğe · {verb}"), format!("{n} items · {verb}"));
    let wd = p.fonts.width(&label, 13.0, true) + 40.0;
    let r = R::new(x + 16.0, y + 14.0, wd, 28.0);
    p.round(r, 14.0, if ok { p.accent } else { 0x303036 }, 0.95);
    p.glyph(g, R::new(r.x + 8.0, r.y, 18.0, r.h), 12.0, if ok { 0x000000 } else { TEXT }, 0.9);
    p.text(&label, R::new(r.x + 30.0, r.y, wd - 34.0, r.h), 13.0, true, if ok { 0x000000 } else { TEXT }, 0.9, Align::Left);
}

pub(super) fn modal(ui: &mut Ui, p: &mut P, w: f32, h: f32) {
    let Some(m) = &ui.modal else { return };
    p.fill(R::new(0.0, 0.0, w, h), 0x000000, 0.45);
    p.hit(R::new(0.0, 0.0, w, h), A::Nothing);
    let r = R::new((w - 440.0) / 2.0, (h - 178.0) / 2.0, 440.0, 178.0);
    p.round(r, 10.0, 0x1C1C22, 0.98);
    p.outline(r, 10.0, 0xFFFFFF, 0.12);
    let title = match m.kind {
        ModalKind::Rename => t!("Yeniden adlandır", "Rename"),
        ModalKind::NewDir => t!("Yeni klasör", "New folder"),
    };
    p.text(title, R::new(r.x + 18.0, r.y + 14.0, r.w - 36.0, 24.0), 15.0, true, TEXT, 0.95, Align::Left);
    let hint = if m.kind == ModalKind::NewDir { t!("Yeni klasör", "New folder") } else { "" };
    m.field.paint(p, R::new(r.x + 18.0, r.y + 50.0, r.w - 36.0, 34.0), true, hint, A::ModalField);
    if let Some(e) = &m.error {
        p.text(e, R::new(r.x + 18.0, r.y + 88.0, r.w - 36.0, 22.0), 12.0, false, RED, 0.9, Align::Left);
    }
    p.button(R::new(r.right() - 218.0, r.bottom() - 48.0, 100.0, 32.0), None, t!("Vazgeç", "Cancel"), A::ModalCancel, true, false);
    p.button(R::new(r.right() - 112.0, r.bottom() - 48.0, 94.0, 32.0), Some('\u{E8FB}'), t!("Tamam", "OK"), A::ModalOk, true, false);
}

/// Bitmap'i en-boy oranını koruyarak kutuya sığdırır (ortalar).
pub(super) fn fit(p: &P, b: &windows::Win32::Graphics::Direct2D::ID2D1Bitmap, r: R) -> R {
    let s = unsafe { b.GetSize() };
    let k = (r.w / s.width.max(1.0)).min(r.h / s.height.max(1.0));
    let (w, h) = (s.width * k, s.height * k);
    let fr = R::new(r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0, w, h);
    bitmap(p, b, fr);
    fr
}

/// Sağdaki önizleme paneli: seçili resmin büyük hâli (WIC ile, dosyayı hangi
/// uygulama açarsa açsın), değilse büyük simge; altında ad ve bilgiler.
pub(super) fn preview(ui: &mut Ui, p: &mut P, r: R) {
    p.card(r);
    let inner = r.inset(14.0);
    let pn = &ui.panels[0];
    let real = !matches!(pn.loc, Loc::Zip(..));
    let Some(e) = pn.current().cloned().filter(|_| !pn.view.is_empty()) else {
        p.glyph('\u{E8FF}', R::new(inner.x, inner.y + inner.h / 2.0 - 60.0, inner.w, 48.0), 32.0, TEXT, 0.25);
        p.text(t!("Önizlemek için bir öğe seçin", "Select an item to preview"), R::new(inner.x, inner.y + inner.h / 2.0, inner.w, 22.0), 13.0, false, TEXT, 0.5, Align::Center);
        return;
    };
    let img_h = (inner.h * 0.62).min(inner.w * 1.25).max(80.0);
    let ir = R::new(inner.x, inner.y, inner.w, img_h);
    let mut dims = None;
    // Resim yoksa simge için daha kısa bir kutu.
    let mut bottom = inner.y + 140.0;
    let thumb = if real && !e.dir && icons::is_image(&e.ext()) { ui.icons.thumb(p.rt, &e.path, e.mtime, 640) } else { None };
    if let Some((b, full)) = thumb {
        let s = unsafe { b.GetSize() };
        let k = (ir.w / s.width.max(1.0)).min(ir.h / s.height.max(1.0));
        let fr = R::new(ir.x + (ir.w - s.width * k) / 2.0, ir.y, s.width * k, s.height * k);
        bitmap(p, &b, fr);
        p.outline(fr, 2.0, 0xFFFFFF, 0.08);
        bottom = fr.bottom();
        dims = Some(full);
    } else if real && !e.dir && icons::is_image(&e.ext()) && ui.icons.missed {
        p.text(t!("Yükleniyor…", "Loading…"), R::new(ir.x, ir.y, ir.w, 140.0), 13.0, false, TEXT, 0.45, Align::Center);
    } else {
        let big = R::new(ir.x + ir.w / 2.0 - 32.0, ir.y + 38.0, 64.0, 64.0);
        match ui.icons.get(p.rt, &e, real) {
            Some(b) => {
                fit(p, &b, big);
            }
            None => p.glyph(if e.dir { '\u{E8B7}' } else { '\u{E7C3}' }, big, 44.0, TEXT, 0.6),
        }
    }
    let mut y = bottom + 14.0;
    let lines = carlui_ui::paint::wrap(&e.name, inner.w, |s| p.fonts.width(s, 14.0, true));
    for l in lines.iter().take(3) {
        p.text(l, R::new(inner.x, y, inner.w, 20.0), 14.0, true, TEXT, 0.95, Align::Left);
        y += 20.0;
    }
    y += 6.0;
    let mut info: Vec<(String, String)> = Vec::new();
    if let Some((w, h)) = dims {
        info.push((t!("Boyutlar", "Dimensions").into(), format!("{w} × {h}")));
    }
    if !e.dir {
        info.push((t!("Boyut", "Size").into(), fsx::human(e.size)));
        let ext = e.ext();
        if !ext.is_empty() {
            info.push((t!("Tür", "Type").into(), ext.to_uppercase()));
        }
    } else {
        info.push((t!("Tür", "Type").into(), t!("Klasör", "Folder").into()));
    }
    if e.mtime != 0 {
        info.push((t!("Değiştirilme", "Modified").into(), fsx::date(e.mtime)));
    }
    for (k, v) in info {
        if y + 20.0 > inner.bottom() {
            break;
        }
        p.text(&k, R::new(inner.x, y, 110.0, 20.0), 12.0, false, TEXT, 0.55, Align::Left);
        p.text(&v, R::new(inner.x + 110.0, y, inner.w - 110.0, 20.0), 12.0, false, TEXT, 0.85, Align::Left);
        y += 20.0;
    }
}

/// Satırdaki küçük resmin üstüne gelince yanında büyük hâli açılır.
pub(super) fn hover_thumb(ui: &mut Ui, p: &mut P, w: f32, h: f32) {
    /// Büyük önizlemenin gelmesi için farenin beklemesi gereken süre.
    const DELAY: f32 = 1.3;
    /// Büyüme animasyonunun süresi.
    const ANIM: f32 = 0.14;
    let Some((path, mtime, ir)) = ui.hover_thumb.take() else {
        ui.hover_since = None;
        return;
    };
    let since = match &ui.hover_since {
        Some((p0, t)) if *p0 == path => *t,
        _ => {
            let t = std::time::Instant::now();
            ui.hover_since = Some((path.clone(), t));
            t
        }
    };
    let el = since.elapsed().as_secs_f32();
    // Beklerken büyük hâli şimdiden çözülsün.
    let thumb = ui.icons.thumb(p.rt, &path, mtime, 440);
    if el < DELAY + ANIM {
        ui.icons.missed = true; // süre dolana dek çizim sürsün
    }
    let Some((b, _)) = thumb.filter(|_| el >= DELAY) else { return };
    let t = ((el - DELAY) / ANIM).clamp(0.0, 1.0);
    let k = 1.0 - (1.0 - t).powi(3);
    let s = unsafe { b.GetSize() };
    let f = (220.0 / s.width.max(1.0)).min(220.0 / s.height.max(1.0));
    let (bw, bh) = (s.width * f, s.height * f);
    let x = (ir.right() + 12.0).min(w - bw - 20.0);
    let y = (ir.y + ir.h / 2.0 - bh / 2.0).clamp(8.0, (h - bh - 20.0).max(8.0));
    // Küçük resmin yerinden büyüyerek gelir.
    let lerp = |a: f32, b: f32| a + (b - a) * k;
    let r = R::new(lerp(ir.x, x), lerp(ir.y, y), lerp(ir.w, bw), lerp(ir.h, bh));
    let card = R::new(r.x - 6.0, r.y - 6.0, r.w + 12.0, r.h + 12.0);
    p.round(card, 8.0, 0x000000, 0.35 * k);
    p.card(card);
    unsafe { p.rt.DrawBitmap(&b, Some(&r.d2d()), 0.25 + 0.75 * k, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
}
