//! Bu modül "tablonun düzenlenmesi: hücre seçimi ve gezinme, hücre içi /
//! formül çubuğunda düzenleme, pano, geri al / yinele, biçim komutları ve
//! kaydetme" sorununu çözüyor. Çizim ve konum hesabı `grid.rs`te.

mod bar;
mod edit;
mod keys;
mod mouse;
mod select;
mod widen;

use super::{csv, formula, general, grid, tools, valid, xlsx, Book, Cell, Kind, Look, Undo, Val};
use crate::{
    app::{self, Act, Cmd, Keys, Mouse, View},
    clip,
    field::Field,
    rich::PAlign,
    ui,
};
use carlui_core::t;
use carlui_ui::{
    paint::{Painter, R},
};
use std::{collections::HashMap, path::Path};
use windows::Win32::{
    Foundation::POINT,
    Graphics::{Direct2D::ID2D1RenderTarget, Gdi::ClientToScreen},
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::GetCursorPos},
};


pub const MAX_R: u32 = 1_048_575;
pub const MAX_C: u32 = 16_383;

pub(super) struct Edit {
    pub field: Field,
    pub in_bar: bool,
    pub at: (u32, u32),
    /// Yazarak başladı: ok tuşları düzenlemeyi bitirip hücre değiştirir.
    pub typed: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Drag {
    None,
    Cells,
    Resize { col: u32, x0: f32, w0: f32 },
    Field,
    /// Doldurma tutamacı sürükleniyor; `to` farenin üstündeki hücre.
    Fill { to: (u32, u32) },
    /// Grafik taşınıyor ya da boyutlanıyor.
    Chart { i: usize, edges: u8, pt0: (f32, f32), from0: super::chart::Anchor, to0: super::chart::Anchor },
}

pub struct SheetView {
    /// Uygulama içi pano (formüller kayarak yapıştırılır).
    pub(super) clip: Option<super::Clip>,
    /// Sayfa adına göre dondurma / süzgeç.
    pub(super) panes: HashMap<String, super::tools::Pane>,
    pub(super) find: Option<super::tools::Find>,
    /// Değer isteyen panel (ör. koşullu biçim eşiği).
    pub(super) ask: Option<super::ask::Ask>,
    /// Adı değiştirilen sekme.
    pub(super) rename: Option<(usize, Field)>,
    pub(super) book: Book,
    pub(super) sh: usize,
    /// Etkin hücre.
    pub(super) act: (u32, u32),
    /// Seçimin öbür köşesi.
    pub(super) end: (u32, u32),
    pub(super) top: u32,
    pub(super) left: u32,
    pub(super) zoom: f32,
    pub(super) edit: Option<Edit>,
    pub(super) geo: grid::Geo,
    pub(super) undo: Vec<Undo>,
    pub(super) redo: Vec<Undo>,
    pub(super) dirty: bool,
    pub(super) drag: Drag,
    pub(super) rt: Option<ID2D1RenderTarget>,
    /// Seçili grafik (sayfa, sıra).
    pub(super) chart: Option<(usize, usize)>,
    /// Sürüklenen grafiğin önceki hâli.
    pub(super) chart_undo: Option<Undo>,
    /// Doğrulama kuralına uymayan hücreler daire içinde.
    pub(super) circles: bool,
    /// Yazdırma sürerken basılacak sayfalar.
    pub(super) plan: Option<Vec<super::page::Cut>>,
}

pub(super) fn cursor() -> (i32, i32) {
    let mut p = Default::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

impl SheetView {
    /// Etkin hücrenin sol altı (ekran pikseli): hücreye ait menüler burada açılır.
    /// Hücre görünmüyorsa farenin yeri.
    pub(super) fn under_cell(&self) -> (i32, i32) {
        let Some(r) = self.cell_rect(self.act.0, self.act.1) else { return cursor() };
        let h = app::hwnd();
        unsafe {
            let k = GetDpiForWindow(h).max(96) as f32 / 96.0;
            let mut p = POINT { x: (r.x * k) as i32, y: ((r.y + r.h) * k) as i32 + carlui_ui::caption::inset(h) as i32 };
            if !ClientToScreen(h, &mut p).as_bool() {
                return cursor();
            }
            (p.x, p.y)
        }
    }

    pub fn new(book: Book) -> Self {
        SheetView { clip: None, panes: HashMap::new(), find: None, ask: None, rename: None, book, sh: 0, act: (0, 0), end: (0, 0), top: 0, left: 0, zoom: 1.0, edit: None, geo: Default::default(), undo: Vec::new(), redo: Vec::new(), dirty: false, drag: Drag::None, rt: None, chart: None, chart_undo: None, circles: false, plan: None }
    }
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    app::write_atomic(path, bytes)
}

impl View for SheetView {
    fn toolbar(&mut self, p: &mut Painter<Act>, r: R) {
        self.on_toolbar(p, r);
    }

    fn paint(&mut self, p: &mut Painter<Act>, area: R) {
        if self.rt.is_none() {
            self.rt = Some(p.rt.clone());
        }
        self.paint_sheet(p, area);
    }

    fn status(&self) -> String {
        self.on_status()
    }

    fn cmd(&mut self, c: Cmd) {
        self.on_cmd(c);
    }

    fn key(&mut self, vk: u16, k: &Keys) -> bool {
        self.on_key(vk, k)
    }

    fn alt(&mut self, vk: u16, ctrl: bool) -> bool {
        self.on_alt(vk, ctrl)
    }

    fn char(&mut self, ch: char) -> bool {
        self.on_char(ch)
    }

    fn mouse(&mut self, m: Mouse, pt: (f32, f32), k: &Keys) {
        self.on_mouse(m, pt, k);
    }

    fn wheel(&mut self, d: f32, k: &Keys) {
        self.on_wheel(d, k);
    }

    fn dirty(&self) -> bool {
        self.dirty || self.edit.as_ref().is_some_and(|e| e.typed)
    }

    fn ext(&self) -> &'static str {
        match self.book.kind {
            Some(Kind::Csv) => "csv",
            _ => "xlsx",
        }
    }

    fn can_save(&self, ext: &str) -> bool {
        matches!(ext, "xlsx" | "xlsm" | "csv")
    }

    fn save(&mut self, path: &Path) -> Result<(), String> {
        if !self.commit() {
            return Err(t!("Hücredeki değer doğrulama kuralına uymuyor", "The value in the cell breaks its validation rule").into());
        }
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let bytes = if ext == "csv" { csv::save(&mut self.book) } else { xlsx::save(&mut self.book)? };
        write_file(path, &bytes)?;
        if ext != "csv" {
            self.book.kind = Some(Kind::Xlsx);
        }
        self.sh = self.sh.min(self.book.sheets.len().saturating_sub(1));
        self.dirty = false;
        Ok(())
    }

    fn reset_device(&mut self) {
        self.rt = None;
        self.plan = None;
    }

    fn print_pages(&mut self, _: &ID2D1RenderTarget) -> Result<Vec<(f32, f32)>, String> {
        if !self.commit() {
            return Err(t!("Önce düzenlenen hücreye geçerli bir değer girin.", "Enter a valid value in the cell being edited first.").into());
        }
        let cuts = self.cuts();
        if cuts.is_empty() {
            return Err(t!("Bu sayfa boş.", "This sheet is empty.").into());
        }
        let sizes = vec![self.book.sheets[self.sh].page.size(); cuts.len()];
        self.plan = Some(cuts);
        Ok(sizes)
    }

    fn print_page(&mut self, p: &mut Painter<Act>, i: usize) {
        self.print_cut(p, i);
    }

    fn paper(&self) -> bool {
        true
    }

    fn editing(&self) -> bool {
        self.edit.is_some()
    }
}
