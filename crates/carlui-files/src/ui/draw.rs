//! Çizim: üst çubuk (arama), iki panel, alt çubuk (işlev tuşları ya da
//! ilerleme), bildirim, ad kutusu ve sürükleme etiketi. Yalnızca görünen
//! satırlar çizilir; simgeler kare başına sınırlı sayıda okunur.

use super::{panel::Loc, panel::Panel, Focus, Geo, ModalKind, Ui, A};
use crate::fsx::{self, Entry};
use carlui_ui::{
    paint::{Align, Painter, R, RED, TEXT},
    view,
};
use std::path::Path;
use windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR;

const PAD: f32 = 12.0;
const ROW: f32 = 26.0;
const BAR: f32 = 36.0;

type P<'a, 'b> = Painter<'a, A>;

pub fn paint(ui: &mut Ui, p: &mut P, w: f32, h: f32) {
    ui.icons.frame(p.rt, 24);
    top(ui, p, w);
    let y0 = 56.0;
    let bottom = h - PAD - BAR - 8.0;
    let pw = ((w - PAD * 2.0 - 10.0) / 2.0).max(120.0);
    let target = ui.drop_target();
    for side in 0..2 {
        let r = R::new(PAD + side as f32 * (pw + 10.0), y0, pw, (bottom - y0).max(120.0));
        panel(ui, p, side, r, target);
    }
    bottom_bar(ui, p, R::new(PAD, h - PAD - BAR, w - PAD * 2.0, BAR));
    toast(ui, p, w, h);
    ghost(ui, p, target);
    modal(ui, p, w, h);
}

fn top(ui: &mut Ui, p: &mut P, w: f32) {
    let y = 12.0;
    let seg_w = 230.0;
    let tog_w = 36.0 + 10.0 + p.fonts.width(t!("Gizli dosyalar", "Hidden files"), 13.0, false) + 4.0;
    let fw = (w - PAD * 2.0 - seg_w - tog_w - 36.0 - 36.0).max(160.0);
    let fr = R::new(PAD, y, fw, 34.0);
    ui.search.paint(p, fr, ui.focus == Focus::Search, t!("Ara: ad, *.pdf, rapor 2024… ya da bir yol yazıp Enter  (Ctrl+F)", "Search: name, *.pdf, report 2024… or type a path and Enter  (Ctrl+F)"), A::Search);
    let mut x = fr.right() + 12.0;
    p.segments(R::new(x, y, seg_w, 34.0), &[(t!("Bu klasörde", "This folder"), A::Scope(0)), (t!("Her yerde", "Everywhere"), A::Scope(1))], ui.scope as usize);
    x += seg_w + 12.0;
    p.toggle(x, y + 4.0, t!("Gizli dosyalar", "Hidden files"), super::show_hidden(), A::Hidden);
    x += tog_w + 12.0;
    p.button(R::new(x, y, 34.0, 34.0), Some('\u{E8AB}'), "", A::Swap, true, false);
}

/// Yol parçaları (tıklanınca oraya gidilir).
fn crumbs(pn: &Panel) -> Vec<(String, Loc)> {
    fn chain(d: &Path, v: &mut Vec<(String, Loc)>) {
        let mut all: Vec<&Path> = d.ancestors().collect();
        all.reverse();
        for a in all {
            let name = a.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| a.display().to_string().trim_end_matches('\\').to_string());
            v.push((name, Loc::Dir(a.to_path_buf())));
        }
    }
    let mut v = vec![(t!("Bu bilgisayar", "This PC").to_string(), Loc::Drives)];
    match &pn.loc {
        Loc::Drives => {}
        Loc::Dir(d) => match &pn.unpacked {
            Some(u) => {
                if let Some(par) = u.archive.parent() {
                    chain(par, &mut v);
                }
                v.push((u.archive.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), Loc::Dir(u.root.clone())));
                if let Ok(rel) = d.strip_prefix(&u.root) {
                    let mut acc = u.root.clone();
                    for c in rel.components() {
                        acc.push(c);
                        v.push((c.as_os_str().to_string_lossy().into_owned(), Loc::Dir(acc.clone())));
                    }
                }
            }
            None => chain(d, &mut v),
        },
        Loc::Zip(f, inner) => {
            if let Some(par) = f.parent() {
                chain(par, &mut v);
            }
            v.push((f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), Loc::Zip(f.clone(), String::new())));
            let mut acc = String::new();
            for part in inner.split('/').filter(|s| !s.is_empty()) {
                if !acc.is_empty() {
                    acc.push('/');
                }
                acc.push_str(part);
                v.push((part.to_string(), Loc::Zip(f.clone(), acc.clone())));
            }
        }
        Loc::Search(..) => v = vec![(pn.title(), pn.loc.clone())],
    }
    v
}

/// Sığmayan yolun sonunu gösterir: "…\Proje\rapor".
fn tail_fit(p: &P, s: &str, w: f32, size: f32) -> String {
    if p.fonts.width(s, size, false) <= w {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let mut start = 0;
    while start < chars.len() {
        let t: String = std::iter::once('…').chain(chars[start..].iter().copied()).collect();
        if p.fonts.width(&t, size, false) <= w {
            return t;
        }
        start += 1;
    }
    String::new()
}

fn bitmap(p: &P, b: &windows::Win32::Graphics::Direct2D::ID2D1Bitmap, r: R) {
    unsafe { p.rt.DrawBitmap(b, Some(&r.d2d()), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
}

fn panel(ui: &mut Ui, p: &mut P, side: usize, r: R, target: Option<(usize, Option<usize>)>) {
    let active = ui.side == side && ui.focus == Focus::Panel;
    p.card(r);
    if ui.side == side {
        p.outline(r, 8.0, p.accent, if active { 0.55 } else { 0.25 });
    }
    let whole_drop = target == Some((side, None));
    if whole_drop {
        p.round(r, 8.0, p.accent, 0.10);
        p.outline(r.inset(1.0), 8.0, p.accent, 0.95);
    }
    // Panelin boş yerine tıklamak onu etkinleştirir.
    p.hit(r, A::List(side));

    // Üst sıra: geri, yukarı, yenile, yol.
    let hy = r.y + 8.0;
    let pn = &ui.panels[side];
    let mut x = r.x + 8.0;
    for (g, a, en) in [('\u{E72B}', A::Back(side), !pn.back.is_empty()), ('\u{E74A}', A::Up(side), pn.parent().is_some() || matches!(pn.loc, Loc::Search(..))), ('\u{E72C}', A::Refresh(side), true)] {
        p.button(R::new(x, hy, 30.0, 28.0), Some(g), "", a, en, false);
        x += 34.0;
    }
    let cr = crumbs(pn);
    let avail = r.right() - 10.0 - x - 4.0;
    let widths: Vec<f32> = cr.iter().enumerate().map(|(i, (s, _))| p.fonts.width(s, 13.0, i + 1 == cr.len()) + 16.0).collect();
    let sep = 14.0;
    let mut first = 0;
    while first + 1 < cr.len() && widths[first..].iter().sum::<f32>() + sep * (cr.len() - first) as f32 + 20.0 > avail {
        first += 1;
    }
    let mut cx = x + 4.0;
    if first > 0 {
        p.text("…", R::new(cx, hy, 14.0, 28.0), 13.0, false, TEXT, 0.5, Align::Left);
        cx += 16.0;
    }
    let last = cr.len().saturating_sub(1);
    for (i, ((s, loc), wd)) in cr.iter().zip(&widths).enumerate().skip(first) {
        let wd = wd.min(r.right() - 10.0 - cx).max(0.0);
        let cell = R::new(cx, hy, wd, 28.0);
        if p.hover(cell) {
            p.round(cell, 5.0, 0xFFFFFF, 0.08);
        }
        p.text(s, R::new(cx + 7.0, hy, wd - 10.0, 28.0), 13.0, i == last, TEXT, if i == last { 0.95 } else { 0.65 }, Align::Left);
        p.hit(cell, A::Go(side, loc.clone()));
        cx += wd;
        if i != last {
            p.glyph('\u{E76C}', R::new(cx, hy, sep, 28.0), 9.0, TEXT, 0.4);
            cx += sep;
        }
    }

    // Hızlı erişim.
    let cy = hy + 34.0;
    let mut chips: Vec<(String, char, Loc)> = vec![(t!("Bu bilgisayar", "This PC").into(), '\u{EDA2}', Loc::Drives), (t!("Ev", "Home").into(), '\u{E80F}', Loc::Dir(fsx::home()))];
    chips.extend(ui.places.iter().map(|(n, g, pth)| (n.clone(), *g, Loc::Dir(pth.clone()))));
    let mut x = r.x + 8.0;
    for (name, g, loc) in chips {
        let cw = p.fonts.width(&name, 12.0, false) + 34.0;
        if x + cw > r.right() - 8.0 {
            break;
        }
        let c = R::new(x, cy, cw, 24.0);
        let on = ui.panels[side].loc == loc;
        p.round(c, 12.0, if on { p.accent } else { 0xFFFFFF }, if on { 0.30 } else if p.hover(c) { 0.12 } else { 0.06 });
        p.glyph(g, R::new(x + 6.0, cy, 18.0, 24.0), 11.0, TEXT, 0.8);
        p.text(&name, R::new(x + 26.0, cy, cw - 28.0, 24.0), 12.0, false, TEXT, 0.85, Align::Left);
        p.hit(c, A::Go(side, loc));
        x += cw + 6.0;
    }

    // Sütun başlıkları.
    let pn = &ui.panels[side];
    let searching = matches!(pn.loc, Loc::Search(..));
    let drives = matches!(pn.loc, Loc::Drives);
    let hy2 = cy + 32.0;
    let inner = R::new(r.x + 6.0, hy2, r.w - 12.0, 22.0);
    let size_w = if drives { 170.0 } else { 86.0 };
    let date_w = if inner.w < 460.0 { 0.0 } else if searching { (inner.w * 0.34).min(260.0) } else { 128.0 };
    let name_w = inner.w - size_w - date_w - 34.0;
    let cols: [(u8, &str, R, Align); 3] = [
        (0, t!("Ad", "Name"), R::new(inner.x + 30.0, hy2, name_w, 22.0), Align::Left),
        (1, if drives { t!("Boş / Toplam", "Free / Total") } else { t!("Boyut", "Size") }, R::new(inner.x + 30.0 + name_w, hy2, size_w - 8.0, 22.0), Align::Right),
        (2, if searching { t!("Konum", "Location") } else { t!("Değişme", "Modified") }, R::new(inner.right() - date_w + 8.0, hy2, date_w - 12.0, 22.0), Align::Left),
    ];
    for (c, label, cr, al) in cols {
        if cr.w <= 4.0 {
            continue;
        }
        let on = pn.sort.0 == c && !drives;
        p.text(label, cr, 12.0, on, TEXT, if on { 0.85 } else { 0.5 }, al);
        if on {
            let lw = p.fonts.width(label, 12.0, true);
            let gx = if al == Align::Right { cr.right() - lw - 14.0 } else { cr.x + lw + 4.0 };
            p.glyph(if pn.sort.1 { '\u{E70D}' } else { '\u{E70E}' }, R::new(gx, hy2, 12.0, 22.0), 8.0, TEXT, 0.6);
        }
        if !drives && !(searching && c == 2) {
            p.hit(cr, A::Col(side, c));
        }
    }
    p.fill(R::new(inner.x, hy2 + 23.0, inner.w, 1.0), 0xFFFFFF, 0.07);

    // Satırlar.
    let list = R::new(inner.x, hy2 + 26.0, inner.w, (r.bottom() - 28.0 - (hy2 + 26.0)).max(ROW));
    let rows = (list.h / ROW).floor().max(1.0) as usize;
    ui.geo[side] = Geo { card: r, list, row_h: ROW };
    {
        let pn = &mut ui.panels[side];
        pn.rows = rows;
        pn.clamp_scroll();
    }
    p.hit(list, A::List(side));
    let real = !matches!(ui.panels[side].loc, Loc::Zip(..));
    let (scroll, n) = (ui.panels[side].scroll, ui.panels[side].view.len());
    for pos in scroll..(scroll + rows).min(n) {
        let pn = &ui.panels[side];
        let i = pn.view[pos];
        let e: Entry = pn.all[i].clone();
        let selected = pn.is_selected(i);
        let cursor = pos == pn.cursor;
        let rr = R::new(list.x, list.y + (pos - scroll) as f32 * ROW, list.w, ROW);
        let drop_here = target == Some((side, Some(pos)));
        if drop_here {
            p.round(rr, 5.0, p.accent, 0.35);
            p.outline(rr, 5.0, p.accent, 1.0);
        } else if selected {
            p.round(rr, 5.0, p.accent, if ui.side == side { 0.30 } else { 0.16 });
        } else if p.hover(rr) && ui.dragging().is_none() {
            p.round(rr, 5.0, 0xFFFFFF, 0.06);
        }
        if cursor && active {
            p.outline(rr, 5.0, 0xFFFFFF, 0.35);
        }
        let ir = R::new(rr.x + 6.0, rr.y + 4.0, 18.0, 18.0);
        match ui.icons.get(p.rt, &e, real) {
            Some(b) => bitmap(p, &b, ir),
            None => p.glyph(if e.dir { '\u{E8B7}' } else { '\u{E7C3}' }, ir, 14.0, TEXT, 0.6),
        }
        let dim = if e.hidden { 0.55 } else { 0.92 };
        p.text(&e.name, R::new(rr.x + 30.0, rr.y, name_w - 4.0, ROW), 13.0, false, TEXT, dim, Align::Left);
        let sr = R::new(rr.x + 30.0 + name_w, rr.y, size_w - 8.0, ROW);
        if drives {
            if e.size > 0 {
                p.text(&format!("{} / {}", fsx::human(e.free), fsx::human(e.size)), sr, 12.0, false, TEXT, 0.7, Align::Right);
                if date_w > 0.0 {
                    let used = 1.0 - e.free as f32 / e.size as f32;
                    p.bar(R::new(rr.right() - date_w + 8.0, rr.y + 10.0, date_w - 20.0, 6.0), used, if used > 0.9 { RED } else { p.accent });
                }
            }
        } else {
            if !e.dir {
                p.text(&fsx::human(e.size), sr, 12.0, false, TEXT, 0.65, Align::Right);
            }
            if date_w > 0.0 {
                let dr = R::new(rr.right() - date_w + 8.0, rr.y, date_w - 12.0, ROW);
                let s = if searching { tail_fit(p, &e.path.parent().map(|d| d.display().to_string()).unwrap_or_default(), dr.w, 12.0) } else { fsx::date(e.mtime) };
                p.text(&s, dr, 12.0, false, TEXT, 0.55, Align::Left);
            }
        }
        p.hit(rr, A::Row(side, pos));
    }
    let pn = &ui.panels[side];
    // Kaydırma göstergesi.
    if n > rows {
        let th = (list.h * rows as f32 / n as f32).max(24.0);
        let ty = list.y + (list.h - th) * (pn.scroll as f32 / (n - rows) as f32);
        p.round(R::new(list.right() - 3.0, ty, 3.0, th), 1.5, 0xFFFFFF, 0.25);
    }
    let msg = if pn.loading && pn.all.is_empty() {
        Some(t!("Yükleniyor…", "Loading…").to_string())
    } else if let Some(e) = &pn.error {
        Some(e.clone())
    } else if n == 0 && !pn.loading {
        Some(if !pn.filter.is_empty() {
            t!("Süzgece uyan öğe yok", "Nothing matches the filter").to_string()
        } else if searching {
            if pn.search_done { t!("Sonuç yok", "No results") } else { t!("Aranıyor…", "Searching…") }.to_string()
        } else {
            t!("Bu klasör boş", "This folder is empty").to_string()
        })
    } else {
        None
    };
    if let Some(m) = msg {
        p.text(&m, R::new(list.x, list.y + 20.0, list.w, 40.0), 13.0, false, if pn.error.is_some() { RED } else { TEXT }, 0.6, Align::Center);
    }

    // Alt bilgi: sayılar, seçim, süzgeç.
    let fy = r.bottom() - 26.0;
    let dirs = pn.view.iter().filter(|&&i| pn.all[i].dir).count();
    let files = n - dirs;
    let mut info = if drives { t!(format!("{n} sürücü"), format!("{n} drives")) } else { t!(format!("{dirs} klasör, {files} dosya"), format!("{dirs} folders, {files} files")) };
    if !pn.sel.is_empty() {
        let size: u64 = pn.sel.iter().map(|&i| pn.all[i].size).sum();
        info.push_str(&t!(format!(" · {} seçili ({})", pn.sel.len(), fsx::human(size)), format!(" · {} selected ({})", pn.sel.len(), fsx::human(size))));
    }
    if searching && !pn.search_done {
        info.push_str(t!(" · aranıyor…", " · searching…"));
    } else if searching && n >= crate::search::LIMIT {
        info.push_str(t!(" · ilk 5000 sonuç", " · first 5000 results"));
    }
    if pn.unpacked.is_some() || matches!(pn.loc, Loc::Zip(..)) {
        info.push_str(if pn.unpacked.is_some() { t!(" · arşiv (salt okunur)", " · archive (read-only)") } else { t!(" · zip arşivi", " · zip archive") });
    }
    p.text(&info, R::new(r.x + 12.0, fy, r.w - 24.0, 22.0), 12.0, false, TEXT, 0.55, Align::Left);
    if !pn.filter.is_empty() {
        let label = t!(format!("Süzgeç: {}  ✕", pn.filter), format!("Filter: {}  ✕", pn.filter));
        let fw = p.fonts.width(&label, 12.0, true) + 16.0;
        let fr = R::new(r.right() - fw - 10.0, fy + 1.0, fw, 20.0);
        p.round(fr, 10.0, p.accent, 0.35);
        p.text(&label, fr, 12.0, true, TEXT, 0.95, Align::Center);
        p.hit(fr, A::ClearFilter(side));
    }
}

fn bottom_bar(ui: &mut Ui, p: &mut P, r: R) {
    if let Some(j) = &ui.job {
        p.card(r);
        let cur = j.prog.current.lock().map(|s| s.clone()).unwrap_or_default();
        let frac = j.prog.frac();
        let tw = p.fonts.width(&j.title, 13.0, true);
        p.text(&j.title, R::new(r.x + 12.0, r.y, tw + 4.0, r.h), 13.0, true, TEXT, 0.95, Align::Left);
        let bx = r.x + 24.0 + tw;
        let bw = (r.w * 0.30).min(320.0);
        let total = j.prog.total.load(std::sync::atomic::Ordering::Relaxed);
        if total > 0 {
            p.bar(R::new(bx, r.y + r.h / 2.0 - 3.0, bw, 6.0), frac, p.accent);
        } else {
            // Boyut bilinmiyor: ileri geri kayan parça.
            let t = (j.started.elapsed().as_millis() % 1600) as f32 / 1600.0;
            let k = if t < 0.5 { t * 2.0 } else { 2.0 - t * 2.0 };
            p.round(R::new(bx, r.y + r.h / 2.0 - 3.0, bw, 6.0), 3.0, 0xFFFFFF, 0.08);
            p.round(R::new(bx + (bw - 60.0) * k, r.y + r.h / 2.0 - 3.0, 60.0, 6.0), 3.0, p.accent, 0.9);
        }
        let pct = if total > 0 { format!("%{:.0}", frac * 100.0) } else { String::new() };
        p.text(&pct, R::new(bx + bw + 8.0, r.y, 48.0, r.h), 12.0, false, TEXT, 0.8, Align::Left);
        p.text(&cur, R::new(bx + bw + 58.0, r.y, r.right() - (bx + bw + 58.0) - 110.0, r.h), 12.0, false, TEXT, 0.55, Align::Left);
        p.button(R::new(r.right() - 100.0, r.y + 4.0, 94.0, r.h - 8.0), Some('\u{E711}'), t!("İptal", "Cancel"), A::Cancel, !j.prog.cancelled(), true);
        return;
    }
    let keys: [(&str, u16); 6] = [
        (t!("F2 Ad değiştir", "F2 Rename"), 0x71),
        (t!("F5 Kopyala", "F5 Copy"), 0x74),
        (t!("F6 Taşı", "F6 Move"), 0x75),
        (t!("F7 Yeni klasör", "F7 New folder"), 0x76),
        (t!("Del Sil", "Del Delete"), 0x2E),
        (t!("Ctrl+F Ara", "Ctrl+F Search"), 0),
    ];
    let mut x = r.x;
    for (label, vk) in keys {
        let bw = p.fonts.width(label, 13.0, false) + 24.0;
        let a = if vk == 0 { A::Search } else { A::Key(vk) };
        p.button(R::new(x, r.y + 2.0, bw, r.h - 4.0), None, label, a, true, vk == 0x2E);
        x += bw + 6.0;
    }
    let hint = t!("Sürükle: taşı · Ctrl+sürükle: kopyala · Tab: panel değiştir", "Drag: move · Ctrl+drag: copy · Tab: switch panel");
    p.text(hint, R::new(x + 8.0, r.y, (r.right() - x - 8.0).max(0.0), r.h), 12.0, false, TEXT, 0.45, Align::Right);
}

fn toast(ui: &mut Ui, p: &mut P, w: f32, h: f32) {
    let Some((lines, _, bad)) = &ui.toast else { return };
    let tw = lines.iter().enumerate().map(|(i, l)| p.fonts.width(l, 13.0, i == 0)).fold(0.0f32, f32::max).min(w * 0.6) + 32.0;
    let th = lines.len() as f32 * 20.0 + 16.0;
    let r = R::new(w - PAD - tw, h - PAD - BAR - 14.0 - th, tw, th);
    p.round(r, 8.0, 0x1C1C22, 0.96);
    p.outline(r, 8.0, if *bad { RED } else { p.accent }, 0.7);
    for (i, l) in lines.iter().enumerate() {
        p.text(l, R::new(r.x + 14.0, r.y + 8.0 + i as f32 * 20.0, tw - 28.0, 20.0), 13.0, i == 0, if i > 0 && *bad { 0xFFB4B4 } else { TEXT }, 0.92, Align::Left);
    }
    p.hit(r, A::Nothing);
}

fn ghost(ui: &mut Ui, p: &mut P, target: Option<(usize, Option<usize>)>) {
    let Some(n) = ui.dragging() else { return };
    let (x, y) = ui.drag_at;
    let to_zip = target.is_some_and(|(s, _)| matches!(ui.panels[s].loc, Loc::Zip(..)));
    let from_ro = ui.drag.as_ref().is_some_and(|d| ui.panels[d.side].read_only() || matches!(ui.panels[d.side].loc, Loc::Zip(..)));
    let copy = view::ctrl() || to_zip || from_ro;
    let (g, verb) = match target {
        None => ('\u{E711}', t!("Buraya bırakılamaz", "Can't drop here")),
        Some(_) if copy => ('\u{E8C8}', t!("Kopyala", "Copy")),
        Some(_) => ('\u{E8DE}', t!("Taşı", "Move")),
    };
    let label = t!(format!("{n} öğe · {verb}"), format!("{n} items · {verb}"));
    let wd = p.fonts.width(&label, 13.0, true) + 40.0;
    let r = R::new(x + 16.0, y + 14.0, wd, 28.0);
    p.round(r, 14.0, if target.is_some() { p.accent } else { 0x303036 }, 0.95);
    p.glyph(g, R::new(r.x + 8.0, r.y, 18.0, r.h), 12.0, if target.is_some() { 0x000000 } else { TEXT }, 0.9);
    p.text(&label, R::new(r.x + 30.0, r.y, wd - 34.0, r.h), 13.0, true, if target.is_some() { 0x000000 } else { TEXT }, 0.9, Align::Left);
}

fn modal(ui: &mut Ui, p: &mut P, w: f32, h: f32) {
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
