//! Üst çubuk, adres önerileri, kenar çubuğu ve alt çubuk.

use super::*;

/// Üst çubuk: geri/ileri/yukarı/yenile, adres, küçük arama kutusu ve
/// görünüm düğmeleri (Gezgin düzeni).
pub(super) fn top(ui: &mut Ui, p: &mut P, w: f32) {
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
        // Yazı kipi: yol düz metin olarak (kısayol ipucu yok, sade görünüm).
        Some(a) => {
            a.field.paint(p, ar, true, t!("Bir yol yazın (ör. C:\\Users, %APPDATA%, ~\\Desktop)", "Type a path (e.g. C:\\Users, %APPDATA%, ~\\Desktop)"), A::AddrField);
            if a.bad {
                p.outline(ar, 6.0, RED, 0.95);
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
    if crate::ui::show_hidden() {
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
pub(super) fn addr_list(ui: &Ui, p: &mut P) {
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
pub(super) fn sidebar(ui: &mut Ui, p: &mut P, r: R) {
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

pub(super) fn bottom_bar(ui: &mut Ui, p: &mut P, r: R) {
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
