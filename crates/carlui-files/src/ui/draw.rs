//! Çizim: üst çubuk (gezinme, adres, küçük arama), sol menü (hızlı erişim,
//! sürücüler), bir ya da iki panel, alt çubuk, bildirim, ad kutusu ve
//! sürükleme etiketi. Yalnızca görünen satırlar çizilir; simgeler kare
//! başına sınırlı sayıda okunur.

use super::{alt, icons, panel::Loc, panel::Panel, Focus, Geo, ModalKind, PickKind, Ui, A};
use crate::fsx::{self, Entry};
use carlui_ui::{
    paint::{Align, Painter, R, RED, TEXT},
    view,
};
use std::path::Path;
use windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR;

const PAD: f32 = 8.0;
/// Bölümler arası boşluk.
const GAP: f32 = 6.0;
const ROW: f32 = 26.0;
const BAR: f32 = 36.0;
/// Sol menünün varsayılan, en dar ve en geniş hâli.
pub const SIDE_W: f32 = 200.0;
pub const SIDE_MIN: f32 = 140.0;
pub const SIDE_MAX: f32 = 480.0;
const SEARCH_W: f32 = 250.0;

type P<'a, 'b> = Painter<'a, A>;

pub fn paint(ui: &mut Ui, p: &mut P, w: f32, h: f32) {
    ui.icons.frame(p.rt, 24);
    ui.hover_thumb = None;
    ui.win_w = w;
    ui.win_h = h;
    top(ui, p, w);
    let y0 = 8.0 + 34.0 + GAP;
    // Alt çubuk yalnız bir iş (kopyalama, silme…) sürerken görünür.
    let bottom = if ui.job.is_some() || ui.pick.is_some() { h - PAD - BAR - GAP } else { h - PAD };
    let ph = (bottom - y0).max(120.0);
    let side_w = if w < 760.0 { 0.0 } else { side_width(ui.side_w, w) };
    if side_w > 0.0 {
        sidebar(ui, p, R::new(PAD, y0, side_w, ph));
    } else {
        ui.side_rect = R::default();
        ui.side_hits.clear();
    }
    let x0 = PAD + if side_w > 0.0 { side_w + GAP } else { 0.0 };
    let aw = (w - PAD - x0).max(120.0);
    // Alt basılıyken bırakmak klasörü yan panelde açar: hedef gösterilmez.
    let target = if alt() { None } else { ui.drop_target() };
    if ui.split {
        let pw = ((aw - GAP) / 2.0).max(120.0);
        for side in 0..2 {
            panel(ui, p, side, R::new(x0 + side as f32 * (pw + GAP), y0, pw, ph), target);
        }
    } else {
        // Önizleme paneli yalnız yer varken (tek panelde) gösterilir.
        let vw = if ui.preview && aw >= 640.0 { (aw * 0.34).clamp(240.0, 380.0) } else { 0.0 };
        panel(ui, p, 0, R::new(x0, y0, aw - if vw > 0.0 { vw + GAP } else { 0.0 }, ph), target);
        ui.geo[1] = Geo::default();
        if vw > 0.0 {
            preview(ui, p, R::new(x0 + aw - vw, y0, vw, ph));
        }
    }
    if side_w > 0.0 {
        splitter(ui, p, R::new(PAD + side_w - 3.0, y0, GAP + 6.0, ph));
    }
    band(ui, p);
    bottom_bar(ui, p, R::new(PAD, h - PAD - BAR, w - PAD * 2.0, BAR));
    toast(ui, p, w, h);
    ghost(ui, p, target);
    addr_list(ui, p);
    hover_thumb(ui, p, w, h);
    modal(ui, p, w, h);
}

/// Üst çubuk: geri/ileri/yukarı/yenile, adres, küçük arama kutusu ve
/// görünüm düğmeleri (Gezgin düzeni).
fn top(ui: &mut Ui, p: &mut P, w: f32) {
    let (y, bh) = (8.0, 34.0);
    let s = ui.side;
    let pn = &ui.panels[s];
    let mut x = PAD;
    let nav = [
        ('\u{E72B}', A::Back(s), !pn.back.is_empty()),
        ('\u{E72A}', A::Fwd(s), !pn.fwd.is_empty()),
        ('\u{E74A}', A::Up(s), pn.parent().is_some() || matches!(pn.loc, Loc::Search(..))),
        ('\u{E72C}', A::Refresh(s), true),
    ];
    for (g, a, en) in nav {
        p.button(R::new(x, y, 32.0, bh), Some(g), "", a, en, false);
        x += 35.0;
    }
    x += 4.0;
    let nb = if ui.split { 4.0 } else { 3.0 };
    let bx0 = w - PAD - nb * 37.0 + 3.0;
    let sw = SEARCH_W.min((w * 0.26).max(150.0));
    let sx = bx0 - 10.0 - sw - 37.0;
    // Adres kutusu.
    let ar = R::new(x, y, (sx - 10.0 - x).max(80.0), bh);
    ui.addr_rect = ar;
    let g = match pn.loc {
        Loc::Drives => '\u{EDA2}',
        Loc::Search(..) => '\u{E721}',
        Loc::Trash => '\u{E74D}',
        _ => '\u{E8B7}',
    };
    match ui.addr.as_ref().filter(|_| ui.focus == Focus::Address) {
        // Yazı kipi: yol düz metin olarak, sağda ne yapılacağı ipucu.
        Some(a) => {
            let hint = t!("Enter git · Tab tamamla · Esc", "Enter go · Tab complete · Esc");
            let hw = p.fonts.width(hint, 11.0, false) + 16.0;
            // İpucu yalnız yazının üstüne binmiyorsa görünür.
            let show_hint = p.fonts.width(&a.field.text, 13.0, false) + hw + 40.0 < ar.w;
            a.field.paint(p, ar, true, t!("Bir yol yazın (ör. C:\\Users, %APPDATA%, ~\\Desktop)", "Type a path (e.g. C:\\Users, %APPDATA%, ~\\Desktop)"), A::AddrField);
            if a.bad {
                p.outline(ar, 6.0, RED, 0.95);
            }
            if show_hint {
                let hr = R::new(ar.right() - hw - 4.0, ar.y + 7.0, hw, ar.h - 14.0);
                p.round(hr, 4.0, 0x000000, 0.55);
                p.text(hint, hr, 11.0, false, TEXT, 0.5, Align::Center);
            }
        }
        None => {
            let hot = p.hover(ar);
            p.round(ar, 6.0, 0xFFFFFF, if hot { 0.07 } else { 0.05 });
            p.outline(ar, 6.0, 0xFFFFFF, if hot { 0.16 } else { 0.10 });
            // Boş yere tıklamak yazı kipine geçer; parçalar üstte kalır.
            p.hit(ar, A::Address(s));
            p.glyph(g, R::new(ar.x + 6.0, y, 20.0, bh), 13.0, TEXT, 0.7);
            crumb_row(ui, p, s, R::new(ar.x + 28.0, y + 3.0, ar.w - 32.0, bh - 6.0));
        }
    }
    // Arama kapsamı düğmesi + küçük arama kutusu.
    let scope = ui.scope.min(1);
    p.button(R::new(sx, y, 34.0, bh), Some(if scope == 0 { '\u{E8B7}' } else { '\u{E774}' }), "", A::Scope(1 - scope), true, false);
    let here = match &ui.panels[s].loc {
        Loc::Drives => t!("Bu bilgisayar", "This PC").to_string(),
        Loc::Search(..) => t!("sonuçlar", "results").to_string(),
        _ => crumbs(&ui.panels[s]).pop().map(|c| c.0).unwrap_or_default(),
    };
    let hint = if scope == 0 { t!(format!("{here} içinde ara"), format!("Search {here}")) } else { t!("Her yerde ara", "Search everywhere").to_string() };
    let fr = R::new(sx + 37.0, y, sw, bh);
    ui.search.paint(p, fr, ui.focus == Focus::Search, &hint, A::Search);
    // Önizleme, gizli dosyalar, bölme, yer değiştir.
    let mut x = bx0;
    let pr = R::new(x, y, 34.0, bh);
    p.button(pr, Some('\u{E8FF}'), "", A::Preview, !ui.split, false);
    if ui.preview && !ui.split {
        p.outline(pr, 6.0, p.accent, 0.9);
    }
    x += 37.0;
    let hr = R::new(x, y, 34.0, bh);
    p.button(hr, Some('\u{E7B3}'), "", A::Hidden, true, false);
    if super::show_hidden() {
        p.outline(hr, 6.0, p.accent, 0.9);
    }
    x += 37.0;
    let spr = R::new(x, y, 34.0, bh);
    p.button(spr, Some('\u{E8A0}'), "", A::Split, true, false);
    if ui.split {
        p.outline(spr, 6.0, p.accent, 0.9);
        x += 37.0;
        p.button(R::new(x, y, 34.0, bh), Some('\u{E8AB}'), "", A::Swap, true, false);
    }
}

/// Adres yazılırken altında açılan öneri listesi: yazılanla başlayan alt
/// klasörler; eşleşen baş vurgulu, ↑/↓ ile seçilir, Tab tamamlar.
fn addr_list(ui: &Ui, p: &mut P) {
    let Some(a) = ui.addr.as_ref().filter(|a| ui.focus == Focus::Address && !a.sugg.is_empty()) else { return };
    let ar = ui.addr_rect;
    let rh = 28.0;
    let r = R::new(ar.x, ar.bottom() + 4.0, ar.w.min(560.0), a.sugg.len() as f32 * rh + 8.0);
    p.round(r, 8.0, 0x1C1C20, 0.98);
    p.outline(r, 8.0, 0xFFFFFF, 0.12);
    let typed = a.field.text.rsplit(['\\', '/']).next().unwrap_or("").chars().count();
    for (i, path) in a.sugg.iter().enumerate() {
        let row = R::new(r.x + 4.0, r.y + 4.0 + i as f32 * rh, r.w - 8.0, rh);
        if a.pick == Some(i) {
            p.round(row, 5.0, p.accent, 0.35);
        } else if p.hover(row) {
            p.round(row, 5.0, 0xFFFFFF, 0.07);
        }
        p.glyph('\u{E8B7}', R::new(row.x + 6.0, row.y, 18.0, rh), 13.0, TEXT, 0.75);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let cut = name.char_indices().nth(typed).map_or(name.len(), |(i, _)| i);
        let (head, tail) = name.split_at(cut);
        let tx = row.x + 30.0;
        let hw = p.fonts.width(head, 13.0, true);
        p.text(head, R::new(tx, row.y, hw + 2.0, rh), 13.0, true, TEXT, 0.95, Align::Left);
        p.text(tail, R::new(tx + hw, row.y, (row.right() - tx - hw - 8.0).max(0.0), rh), 13.0, false, TEXT, 0.75, Align::Left);
        p.hit(row, A::AddrPick(i));
    }
}

/// Sol menü: hızlı erişim (bilinen klasörler + sabitlenenler) ve sürücüler.
fn sidebar(ui: &mut Ui, p: &mut P, r: R) {
    enum It {
        Head(String),
        Link(String, char, Loc, f32, bool),
    }
    p.card(r);
    ui.side_rect = r;
    let mut v = vec![It::Head(t!("Hızlı erişim", "Quick access").into())];
    v.push(It::Link(t!("Ev", "Home").into(), '\u{E80F}', Loc::Dir(fsx::home()), 0.0, false));
    for (n, g, pth) in &ui.places {
        v.push(It::Link(n.clone(), *g, Loc::Dir(pth.clone()), 0.0, false));
    }
    for pin in &ui.pins {
        if ui.places.iter().any(|(_, _, q)| fsx::same(q, pin)) {
            continue;
        }
        let name = pin.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| pin.display().to_string());
        v.push(It::Link(name, '\u{E8B7}', Loc::Dir(pin.clone()), 0.0, true));
    }
    v.push(It::Head(String::new()));
    v.push(It::Link(t!("Bu bilgisayar", "This PC").into(), '\u{EC4E}', Loc::Drives, 0.0, false));
    for d in &ui.drives {
        v.push(It::Link(d.name.clone(), '\u{EDA2}', Loc::Dir(d.path.clone()), 14.0, false));
    }
    v.push(It::Head(String::new()));
    v.push(It::Link(t!("Geri Dönüşüm Kutusu", "Recycle Bin").into(), '\u{E74D}', Loc::Trash, 0.0, false));
    let hgt = |it: &It| match it {
        It::Head(s) if s.is_empty() => 12.0,
        It::Head(_) => 30.0,
        It::Link(..) => 28.0,
    };
    let content: f32 = v.iter().map(hgt).sum::<f32>() + 12.0;
    ui.side_scroll = ui.side_scroll.clamp(0.0, (content - r.h).max(0.0));
    let cur = ui.panels[ui.side].loc.clone();
    // Sürüklenenler bırakılırsa gidecekleri klasör (önceki çizimin satırlarıyla).
    let drop = ui.side_target();
    ui.side_hits.clear();
    let mut y = r.y + 6.0 - ui.side_scroll;
    for it in &v {
        let ih = hgt(it);
        let visible = y >= r.y + 2.0 && y + ih <= r.bottom() - 2.0;
        if visible {
            match it {
                It::Head(s) if s.is_empty() => p.fill(R::new(r.x + 12.0, y + 5.0, r.w - 24.0, 1.0), 0xFFFFFF, 0.08),
                It::Head(s) => p.text(s, R::new(r.x + 14.0, y + 4.0, r.w - 28.0, 24.0), 12.0, true, TEXT, 0.55, Align::Left),
                It::Link(name, g, loc, ind, pinned) => {
                    let row = R::new(r.x + 6.0, y, r.w - 12.0, 28.0);
                    let on = match (&cur, loc) {
                        (Loc::Dir(a), Loc::Dir(b)) => fsx::same(a, b),
                        (a, b) => a == b,
                    };
                    let drop_here = matches!((loc, &drop), (Loc::Dir(a), Some(b)) if fsx::same(a, b)) && row.contains(ui.drag_at);
                    if let Loc::Dir(d) = loc {
                        ui.side_hits.push((row, d.clone()));
                    }
                    if drop_here {
                        p.round(row, 5.0, p.accent, 0.55);
                        p.outline(row, 5.0, p.accent, 0.95);
                    } else if on {
                        p.round(row, 5.0, p.accent, 0.28);
                    } else if p.hover(row) && ui.dragging().is_none() {
                        p.round(row, 5.0, 0xFFFFFF, 0.07);
                    }
                    p.glyph(*g, R::new(row.x + 8.0 + ind, y, 18.0, 28.0), 13.0, TEXT, 0.8);
                    let tw = row.w - 34.0 - ind - if *pinned { 20.0 } else { 0.0 };
                    p.text(name, R::new(row.x + 32.0 + ind, y, tw, 28.0), 13.0, false, TEXT, 0.9, Align::Left);
                    if *pinned {
                        p.glyph('\u{E718}', R::new(row.right() - 22.0, y, 16.0, 28.0), 10.0, TEXT, 0.4);
                    }
                    p.hit(row, A::Nav(loc.clone()));
                }
            }
        }
        y += ih;
    }
}

/// Yol parçalarını bir satıra sığdırır (sığmayan baş "…" olur).
fn crumb_row(ui: &Ui, p: &mut P, side: usize, r: R) {
    let pn = &ui.panels[side];
    let cr = crumbs(pn);
    let widths: Vec<f32> = cr.iter().enumerate().map(|(i, (s, _))| p.fonts.width(s, 13.0, i + 1 == cr.len()) + 16.0).collect();
    let sep = 14.0;
    let mut first = 0;
    while first + 1 < cr.len() && widths[first..].iter().sum::<f32>() + sep * (cr.len() - first) as f32 + 20.0 > r.w {
        first += 1;
    }
    let mut cx = r.x;
    if first > 0 {
        p.text("…", R::new(cx, r.y, 14.0, r.h), 13.0, false, TEXT, 0.5, Align::Left);
        cx += 16.0;
    }
    let last = cr.len().saturating_sub(1);
    for (i, ((s, loc), wd)) in cr.iter().zip(&widths).enumerate().skip(first) {
        let wd = wd.min(r.right() - cx).max(0.0);
        let cell = R::new(cx, r.y, wd, r.h);
        if p.hover(cell) {
            p.round(cell, 5.0, 0xFFFFFF, 0.08);
        }
        p.text(s, R::new(cx + 7.0, r.y, wd - 10.0, r.h), 13.0, i == last, TEXT, if i == last { 0.95 } else { 0.65 }, Align::Left);
        p.hit(cell, A::Go(side, loc.clone()));
        cx += wd;
        if i != last {
            p.glyph('\u{E76C}', R::new(cx, r.y, sep, r.h), 9.0, TEXT, 0.4);
            cx += sep;
        }
    }
}

/// Fareyle çizilen seçim çerçevesi.
fn band(ui: &Ui, p: &mut P) {
    let Some(b) = ui.band.as_ref().filter(|b| b.moved) else { return };
    let g = ui.geo[b.side];
    let l = g.list;
    let ay = l.y + (b.anchor - ui.panels[b.side].scroll as f32) * g.row_h;
    let (x0, y0) = (b.start.0.clamp(l.x, l.right()), ay.clamp(l.y, l.bottom()));
    let (x1, y1) = (ui.drag_at.0.clamp(l.x, l.right()), ui.drag_at.1.clamp(l.y, l.bottom()));
    let rr = R::new(x0.min(x1), y0.min(y1), (x1 - x0).abs().max(1.0), (y1 - y0).abs().max(1.0));
    p.fill(rr, p.accent, 0.16);
    p.outline(rr, 2.0, p.accent, 0.85);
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
        Loc::Search(..) | Loc::Trash => v = vec![(pn.title(), pn.loc.clone())],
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
    if ui.split && ui.side == side {
        p.outline(r, 8.0, p.accent, if active { 0.55 } else { 0.25 });
    }
    let whole_drop = target == Some((side, None));
    if whole_drop {
        p.round(r, 8.0, p.accent, 0.10);
        p.outline(r.inset(1.0), 8.0, p.accent, 0.95);
    }
    // Panelin boş yerine tıklamak onu etkinleştirir.
    p.hit(r, A::List(side));

    // Yan yanayken her panel kendi yolunu gösterir; tekken yol üst çubukta.
    let mut hy = r.y + 6.0;
    if ui.split {
        crumb_row(ui, p, side, R::new(r.x + 8.0, hy, r.w - 16.0, 28.0));
        hy += 32.0;
    }
    let hy2 = hy;

    // Sütun başlıkları.
    let pn = &ui.panels[side];
    let searching = matches!(pn.loc, Loc::Search(..));
    let trash = matches!(pn.loc, Loc::Trash);
    let drives = matches!(pn.loc, Loc::Drives);
    let inner = R::new(r.x + 6.0, hy2, r.w - 12.0, 22.0);
    let size_w = if drives { 170.0 } else { 86.0 };
    let date_w = if inner.w < 460.0 { 0.0 } else if searching || trash { (inner.w * 0.34).min(260.0) } else { 128.0 };
    let name_w = inner.w - size_w - date_w - 34.0;
    let cols: [(u8, &str, R, Align); 3] = [
        (0, t!("Ad", "Name"), R::new(inner.x + 30.0, hy2, name_w, 22.0), Align::Left),
        (1, if drives { t!("Boş / Toplam", "Free / Total") } else { t!("Boyut", "Size") }, R::new(inner.x + 30.0 + name_w, hy2, size_w - 8.0, 22.0), Align::Right),
        (
            2,
            if searching {
                t!("Konum", "Location")
            } else if trash {
                t!("Eski konum · silinme", "Original location · deleted")
            } else {
                t!("Değişme", "Modified")
            },
            R::new(inner.right() - date_w + 8.0, hy2, date_w - 12.0, 22.0),
            Align::Left,
        ),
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
    let mut ends = Vec::with_capacity(rows);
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
        let thumb = if real && !e.dir && icons::is_image(&e.ext()) { ui.icons.thumb(p.rt, &e.path, e.mtime, 40) } else { None };
        if let Some((b, _)) = thumb {
            fit(p, &b, ir);
            if ui.dragging().is_none() && ui.band.is_none() && p.hover(R::new(rr.x, rr.y, 30.0, ROW)) {
                ui.hover_thumb = Some((e.path.clone(), e.mtime, ir));
            }
        } else {
            match ui.icons.get(p.rt, &e, real) {
                Some(b) => bitmap(p, &b, ir),
                None => p.glyph(if e.dir { '\u{E8B7}' } else { '\u{E7C3}' }, ir, 14.0, TEXT, 0.6),
            }
        }
        let dim = if e.hidden { 0.55 } else { 0.92 };
        p.text(&e.name, R::new(rr.x + 30.0, rr.y, name_w - 4.0, ROW), 13.0, false, TEXT, dim, Align::Left);
        let nw = p.fonts.width(&e.name, 13.0, false).min(name_w - 4.0);
        let mut end = 30.0 + nw + 8.0;
        if e.inside {
            // Ad değil içerik eşleşti.
            let label = t!("içerikte", "in contents");
            let bw = p.fonts.width(label, 11.0, false) + 14.0;
            if 30.0 + nw + 8.0 + bw < name_w {
                let br = R::new(rr.x + 30.0 + nw + 8.0, rr.y + 5.0, bw, ROW - 10.0);
                p.round(br, 8.0, p.accent, 0.22);
                p.text(label, br, 11.0, false, TEXT, 0.8, Align::Center);
                end += bw + 4.0;
            }
        }
        ends.push(end);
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
                let s = if searching {
                    tail_fit(p, &e.path.parent().map(|d| d.display().to_string()).unwrap_or_default(), dr.w, 12.0)
                } else if let Some(o) = e.orig.as_ref().filter(|_| trash) {
                    // Tarih sona sabit; yer kalanına sığdırılır.
                    let when = format!("  ·  {}", fsx::date(e.mtime));
                    let ww = p.fonts.width(&when, 12.0, false);
                    format!("{}{when}", tail_fit(p, &o.parent().map(|d| d.display().to_string()).unwrap_or_default(), (dr.w - ww).max(0.0), 12.0))
                } else {
                    fsx::date(e.mtime)
                };
                p.text(&s, dr, 12.0, false, TEXT, 0.55, Align::Left);
            }
        }
        p.hit(rr, A::Row(side, pos));
    }
    ui.panels[side].name_end = ends;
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
        } else if trash {
            t!("Geri Dönüşüm Kutusu boş", "The Recycle Bin is empty").to_string()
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
    } else if ui.pick.is_some() {
        // Seçici kip: Aç/Kaydet kutusu için dosya ya da klasör seçilir.
        // Kutunun türüne göre: klasör seç, dosya aç ya da kaydet.
        p.card(r);
        let info = &ui.pick_info;
        let pn = &ui.panels[ui.side];
        let here = pn.loc.dir().is_some() && pn.unpacked.is_none();
        let (glyph, hint, dir_label, sel_label) = match info.kind {
            PickKind::Folder => ('\u{E8B7}', t!("Klasör seçin: çift tıklayınca içine girer, Seç seçili klasörü verir.", "Pick a folder: double-click to enter, Pick uses the selected one."), t!("Bu klasörü seç", "Select this folder"), t!("Seç", "Pick")),
            PickKind::Save => ('\u{E74E}', t!("Kaydedilecek yeri seçin (ya da üzerine yazılacak dosyaya çift tıklayın).", "Choose where to save (or double-click a file to replace it)."), t!("Buraya kaydet", "Save here"), t!("Bunun üstüne", "Replace")),
            PickKind::Open => ('\u{E8E5}', t!("Dosyaya çift tıklayın. Ctrl+Enter bu klasörü verir.", "Double-click a file. Ctrl+Enter uses this folder."), t!("Bu klasörü kullan", "Use this folder"), t!("Seç", "Pick")),
        };
        let any = match info.kind {
            PickKind::Folder => here,
            _ => pn.selected().any(|e| !e.dir),
        };
        let fw = |p: &P, s: &str| p.fonts.width(s, 13.0, false) + 46.0;
        let mut x = r.right() - 6.0;
        let mut put = |p: &mut P, w: f32, g: char, s: &str, a: A, en: bool, primary: bool| {
            x -= w;
            p.button(R::new(x, r.y + 4.0, w, r.h - 8.0), Some(g), s, a, en, primary);
            x -= 6.0;
        };
        let (wc, wd, ws, wn) = (fw(p, t!("Vazgeç", "Cancel")), fw(p, dir_label), fw(p, sel_label), fw(p, t!("Windows kutusu", "Windows dialog")));
        put(p, wc, '\u{E711}', t!("Vazgeç", "Cancel"), A::PickCancel, true, false);
        // Klasör ve kaydetmede asıl iş "bu klasör"; açmada seçili dosya.
        let dir_first = info.kind != PickKind::Open;
        put(p, wd, '\u{E8B7}', dir_label, A::PickDir, here, dir_first);
        put(p, ws, '\u{E73E}', sel_label, A::PickSel, any, !dir_first);
        put(p, wn, '\u{E737}', t!("Windows kutusu", "Windows dialog"), A::PickNative, true, false);
        // Dosya türü süzgeci: kutudakiyle aynı; tıklayınca tüm dosyalar.
        if !info.exts.is_empty() {
            let shown: Vec<String> = info.exts.iter().take(4).map(|e| format!(".{e}")).collect();
            let more = if info.exts.len() > 4 { " …" } else { "" };
            let label = if ui.pick_all { t!("Tüm dosyalar", "All files").to_string() } else { format!("{}{more}", shown.join(" ")) };
            let w = fw(p, &label).min(220.0);
            put(p, w, '\u{E71C}', &label, A::PickAll, true, false);
            if !ui.pick_all {
                p.outline(R::new(x + 6.0, r.y + 4.0, w, r.h - 8.0), 6.0, p.accent, 0.8);
            }
        }
        let right = x;
        p.glyph(glyph, R::new(r.x + 10.0, r.y, 20.0, r.h), 14.0, p.accent, 1.0);
        p.text(hint, R::new(r.x + 36.0, r.y, (right - r.x - 40.0).max(0.0), r.h), 12.5, false, TEXT, 0.75, Align::Left);
    }
}

/// Sol menünün pencereye göre sınırlanmış genişliği.
pub fn side_width(want: f32, win_w: f32) -> f32 {
    want.clamp(SIDE_MIN, SIDE_MAX.min(win_w * 0.45).max(SIDE_MIN))
}

/// Sol menü ile liste arasındaki ayırıcı: sürüklenince menü genişler/daralır.
fn splitter(ui: &mut Ui, p: &mut P, r: R) {
    if ui.side_drag.is_some() || p.hover(r) {
        p.round(R::new(r.x + r.w / 2.0 - 1.5, r.y + 10.0, 3.0, (r.h - 20.0).max(0.0)), 1.5, p.accent, 0.8);
    }
    p.hit(r, A::Splitter);
}

fn toast(ui: &mut Ui, p: &mut P, w: f32, h: f32) {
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

fn ghost(ui: &mut Ui, p: &mut P, target: Option<(usize, Option<usize>)>) {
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

/// Bitmap'i en-boy oranını koruyarak kutuya sığdırır (ortalar).
fn fit(p: &P, b: &windows::Win32::Graphics::Direct2D::ID2D1Bitmap, r: R) -> R {
    let s = unsafe { b.GetSize() };
    let k = (r.w / s.width.max(1.0)).min(r.h / s.height.max(1.0));
    let (w, h) = (s.width * k, s.height * k);
    let fr = R::new(r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0, w, h);
    bitmap(p, b, fr);
    fr
}

/// Sağdaki önizleme paneli: seçili resmin büyük hâli (WIC ile, dosyayı hangi
/// uygulama açarsa açsın), değilse büyük simge; altında ad ve bilgiler.
fn preview(ui: &mut Ui, p: &mut P, r: R) {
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
fn hover_thumb(ui: &mut Ui, p: &mut P, w: f32, h: f32) {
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
