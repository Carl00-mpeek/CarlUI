//! Dosya paneli: yol satırı, sütunlar ve öğeler.

use super::*;

/// Yol parçalarını bir satıra sığdırır (sığmayan baş "…" olur).
pub(super) fn crumb_row(ui: &Ui, p: &mut P, side: usize, r: R) {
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

/// Yol parçaları (tıklanınca oraya gidilir).
pub(super) fn crumbs(pn: &Panel) -> Vec<(String, Loc)> {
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
pub(super) fn tail_fit(p: &P, s: &str, w: f32, size: f32) -> String {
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

pub(super) fn panel(ui: &mut Ui, p: &mut P, side: usize, r: R, target: Option<(usize, Option<usize>)>) {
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
