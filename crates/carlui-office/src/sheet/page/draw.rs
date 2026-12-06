//! Bu modül "bir baskı sayfasını çizmek" sorununu çözüyor: hücreler ekrandaki
//! çizimle aynı koddan geçer, üstüne grafikler, kenar boşluğuna üst ve alt
//! bilgi gelir.

use super::super::{
    chart::{self, Anchor},
    grid::{Geo, GRID},
    view::SheetView,
};
use super::Cut;
use crate::app::Act;
use carlui_ui::paint::{Align, Painter, R};
use windows::Win32::{Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED, System::SystemInformation::GetLocalTime};

const INK: u32 = 0x1F1F1F;

/// Üst / alt bilgi kodlarını açar: sol, orta, sağ metin.
pub(super) fn marks(src: &str, page: usize, pages: usize, sheet: &str) -> [String; 3] {
    let mut out = [String::new(), String::new(), String::new()];
    let mut k = 1;
    let mut it = src.chars().peekable();
    while let Some(c) = it.next() {
        if c != '&' {
            out[k].push(c);
            continue;
        }
        let Some(c) = it.next() else { break };
        match c.to_ascii_uppercase() {
            'L' => k = 0,
            'C' => k = 1,
            'R' => k = 2,
            'P' => out[k].push_str(&page.to_string()),
            'N' => out[k].push_str(&pages.to_string()),
            'A' => out[k].push_str(sheet),
            '&' => out[k].push('&'),
            'D' => {
                let t = unsafe { GetLocalTime() };
                out[k].push_str(&format!("{:02}.{:02}.{}", t.wDay, t.wMonth, t.wYear));
            }
            'T' => {
                let t = unsafe { GetLocalTime() };
                out[k].push_str(&format!("{:02}:{:02}", t.wHour, t.wMinute));
            }
            // Yazı tipi adı, rengi ve boyutu uygulanmaz; yalnızca atlanır.
            '"' => while it.next().is_some_and(|c| c != '"') {},
            'K' => {
                it.nth(5);
            }
            '0'..='9' => while it.next_if(|c| c.is_ascii_digit()).is_some() {},
            _ => {}
        }
    }
    out
}

/// `from` satırının / sütununun başından `to`nun başına uzaklık (geride ise eksi).
fn dist(from: u32, to: u32, px: impl Fn(u32) -> f32) -> f32 {
    if to >= from {
        (from..to).map(px).sum()
    } else {
        -(to..from).map(px).sum::<f32>()
    }
}

fn clipped(p: &mut Painter<Act>, r: R, f: impl FnOnce(&mut Painter<Act>)) {
    unsafe { p.rt.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) };
    f(p);
    unsafe { p.rt.PopAxisAlignedClip() };
}

impl SheetView {
    /// Yazdırma planındaki `i`. sayfayı çizer.
    pub(in crate::sheet) fn print_cut(&mut self, p: &mut Painter<Act>, i: usize) {
        let Some(plan) = self.plan.take() else { return };
        if let Some(cut) = plan.get(i) {
            let zoom = std::mem::replace(&mut self.zoom, cut.zoom);
            self.paint_cut(p, cut);
            self.paint_marks(p, i + 1, plan.len());
            self.zoom = zoom;
        }
        self.plan = Some(plan);
    }

    fn paint_cut(&self, p: &mut Painter<Act>, cut: &Cut) {
        let set = &self.book.sheets[self.sh].page;
        let (pw, ph) = set.size();
        let m = set.margins_px();
        let mut g = Geo::default();
        let (mut x, mut y) = (m[0], m[2]);
        for (c, w) in &cut.cols {
            g.cols.push((*c, x, *w));
            x += w;
        }
        for (r, h) in &cut.rows {
            g.rows.push((*r, y, *h));
            y += h;
        }
        g.grid = R::new(m[0], m[2], x - m[0], y - m[2]);
        // Kâğıttan büyük tek sütun / satır kenar boşluğuna taşmasın.
        let clip = R::new(m[0] - 1.0, m[2] - 1.0, g.grid.w.min(pw - m[0] - m[1]) + 2.0, g.grid.h.min(ph - m[2] - m[3]) + 2.0);
        clipped(p, clip, |p| {
            self.paint_cells(p, &g, set.lines);
            if set.lines {
                // Hücreler yalnız sağ ve alt çizgilerini çizer.
                p.fill(R::new(g.grid.x - 1.0, g.grid.y - 1.0, g.grid.w + 1.0, 1.0), GRID, 1.0);
                p.fill(R::new(g.grid.x - 1.0, g.grid.y - 1.0, 1.0, g.grid.h + 1.0), GRID, 1.0);
            }
            self.paint_cut_charts(p, &g, cut.head);
        });
    }

    /// Grafikler yalnız gövdede; yinelenen başlıklarla birlikte tekrarlanmaz.
    fn paint_cut_charts(&self, p: &mut Painter<Act>, g: &Geo, head: (usize, usize)) {
        let (Some(c0), Some(r0)) = (g.cols.get(head.0), g.rows.get(head.1)) else { return };
        let body = R::new(c0.1, r0.1, g.grid.right() - c0.1, g.grid.bottom() - r0.1);
        let px = |emu: i64| (emu as f64 / chart::EMU) as f32 * self.zoom;
        let at = |a: &Anchor| (c0.1 + dist(c0.0, a.c, |c| self.col_px(c)) + px(a.dx), r0.1 + dist(r0.0, a.r, |r| self.row_px(r)) + px(a.dy));
        clipped(p, body, |p| {
            for ch in &self.book.sheets[self.sh].charts {
                let (a, b) = (at(&ch.from), at(&ch.to));
                let r = R::new(a.0, a.1, (b.0 - a.0).max(1.0), (b.1 - a.1).max(1.0));
                if r.right() > body.x && r.x < body.right() && r.bottom() > body.y && r.y < body.bottom() {
                    chart::paint(p, r, &self.book, self.sh, ch, self.zoom);
                }
            }
        });
    }

    fn paint_marks(&self, p: &mut Painter<Act>, page: usize, pages: usize) {
        let s = &self.book.sheets[self.sh];
        let (pw, ph) = s.page.size();
        let m = s.page.margins_px();
        for (src, y) in [(&s.page.header, m[4]), (&s.page.footer, ph - m[5] - 18.0)] {
            for (t, al) in marks(src, page, pages, &s.name).iter().zip([Align::Left, Align::Center, Align::Right]) {
                if !t.is_empty() {
                    p.text(t, R::new(m[0], y, pw - m[0] - m[1], 18.0), 12.0, false, INK, 1.0, al);
                }
            }
        }
    }
}
