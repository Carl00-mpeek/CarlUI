//! Bu modül "sunuyu PowerPoint gibi gösterip üzerinde çalışalım" sorununu
//! çözüyor: solda slayt küçük resimleri, ortada etkin slayt; şekle tıklayınca
//! metni yazılır, kenarından sürükleyince taşınır, tutamaçlarından boyutlanır.
//! Slaytlar bitmap olarak önbelleğe çizilir; fare her kıpırdadığında yeniden
//! dizilmez (boşta işlemci harcamaz). Sunu kipi (F5) tam ekrandır.
//! Biçim komutları, geri al ve menüler `edit.rs`te.

mod draw;
mod keys;
mod nav;
mod pick;

use super::{
    render::{self, ShapeLay},
    save, Deck, Slide,
};
use crate::{
    app::{self, Act, Cmd, Keys, Mouse, View},
    img,
    rich::{self, Cursor, Pos},
    richedit::{self, Editor, Nav, Out},
};
use carlui_core::t;
use carlui_ui::paint::{Align, Painter, R, TEXT};
use std::path::Path;
use windows::{
    core::Interface,
    Win32::Graphics::Direct2D::{Common::*, *},
};
pub(super) use draw::*;

/// Sol küçük resim şeridinin genişliği.
pub(super) const RAIL: f32 = 184.0;

#[derive(Clone)]
pub(super) struct Snap {
    pub slides: Vec<Slide>,
    pub cur: usize,
    pub sel: Option<usize>,
    pub edit: bool,
    pub ed: Cursor,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Last {
    Other,
    Typing,
    Deleting,
}

pub(super) enum Drag {
    None,
    Text,
    /// Şekli taşı (`h` = None) ya da tutamaçla boyutla.
    Shape { h: Option<u8>, start: (f32, f32), orig: (f32, f32, f32, f32), snap: Option<Box<Snap>> },
}

pub struct SlideView {
    pub(super) d: Deck,
    pub(super) cur: usize,
    pub(super) sel: Option<usize>,
    pub(super) edit: bool,
    pub(super) ed: Editor,
    pub(super) zoom: f32,
    pub(super) area: R,
    /// Slaytın ekrandaki sol üstü ve punto başına piksel.
    pub(super) ox: f32,
    pub(super) oy: f32,
    pub(super) k: f32,
    pub(super) rail_scroll: f32,
    pub(super) reveal_thumb: bool,
    pub(super) mouse: (f32, f32),
    pub(super) scale: f32,
    pub(super) rt: Option<ID2D1RenderTarget>,
    pub(super) imgs: img::Cache,
    pub(super) thumbs: Vec<Option<ID2D1Bitmap>>,
    pub(super) main: Option<(MainKey, ID2D1Bitmap)>,
    pub(super) ver: u64,
    pub(super) undo: Vec<Snap>,
    pub(super) redo: Vec<Snap>,
    pub(super) last: Last,
    pub(super) dirty: bool,
    pub(super) drag: Drag,
    /// Sunu kipinde gösterilen slayt (slayt sayısı = "sunu bitti" ekranı).
    pub(super) present: Option<usize>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct MainKey {
    pub(super) cur: usize,
    pub(super) ver: u64,
    pub(super) w: i32,
    pub(super) editing: Option<usize>,
}

impl SlideView {
    pub fn new(d: Deck) -> Self {
        SlideView {
            d,
            cur: 0,
            sel: None,
            edit: false,
            ed: Editor::default(),
            zoom: 1.0,
            area: R::new(0.0, 0.0, 800.0, 600.0),
            ox: 0.0,
            oy: 0.0,
            k: 1.0,
            rail_scroll: 0.0,
            reveal_thumb: false,
            mouse: (-1.0, -1.0),
            scale: 1.0,
            rt: None,
            imgs: img::Cache::default(),
            thumbs: Vec::new(),
            main: None,
            ver: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            last: Last::Other,
            dirty: false,
            drag: Drag::None,
            present: None,
        }
    }

    pub(super) fn snapshot(&self) -> Snap {
        Snap { slides: self.d.slides.clone(), cur: self.cur, sel: self.sel, edit: self.edit, ed: self.ed.cur.clone() }
    }

    /// Etkin slaytın içeriği değişti.
    pub(super) fn touched(&mut self) {
        self.dirty = true;
        self.ver += 1;
        if let Some(t) = self.thumbs.get_mut(self.cur) {
            *t = None;
        }
        self.redo.clear();
    }

    /// Slayt sırası / sayısı değişti.
    pub(super) fn restructured(&mut self) {
        self.dirty = true;
        self.ver += 1;
        self.thumbs.clear();
        self.cur = self.cur.min(self.d.slides.len().saturating_sub(1));
        self.reveal_thumb = true;
        self.redo.clear();
    }

    /// Metin değişti: madde numaraları ve kirli bayrağı.
    pub(super) fn text_changed(&mut self, si: usize) {
        if let Some(s) = self.d.slides.get_mut(self.cur).and_then(|s| s.shapes.get_mut(si)) {
            s.dirty = true;
            s.renumber();
        }
        self.touched();
    }

    pub(super) fn go(&mut self, i: usize) {
        let i = i.min(self.d.slides.len().saturating_sub(1));
        if i != self.cur {
            self.cur = i;
            self.sel = None;
            self.edit = false;
            self.last = Last::Other;
            self.reveal_thumb = true;
        }
    }
}

impl View for SlideView {
    fn toolbar(&mut self, p: &mut Painter<Act>, r: R) {
        self.toolbar_ui(p, r);
    }

    fn paint(&mut self, p: &mut Painter<Act>, area: R) {
        if self.rt.is_none() {
            self.rt = Some(p.rt.clone());
        }
        unsafe {
            let mut m = Default::default();
            p.rt.GetTransform(&mut m);
            let s = m.M11;
            if (s - self.scale).abs() > 0.001 && s > 0.0 {
                self.scale = s;
                self.thumbs.clear();
                self.main = None;
            }
        }
        self.mouse = p.mouse;
        if let Some(i) = self.present {
            carlui_ui::tone::literal(|| self.paint_present(p, area, i));
            return;
        }
        self.area = area;
        if self.d.slides.is_empty() {
            p.text(t!("Sunuda slayt yok.", "The presentation has no slides."), area, 14.0, false, TEXT, 0.6, Align::Center);
            return;
        }
        self.paint_rail(p, R::new(area.x, area.y, RAIL, area.h));
        self.paint_canvas(p, R::new(area.x + RAIL, area.y, area.w - RAIL, area.h));
    }

    fn status(&self) -> String {
        let n = self.d.slides.len();
        let pct = (self.k / (96.0 / 72.0) * 100.0).round();
        format!("{} {} / {n} · %{pct}", t!("Slayt", "Slide"), (self.cur + 1).min(n))
    }

    fn cmd(&mut self, c: Cmd) {
        self.command(c);
    }

    fn key(&mut self, vk: u16, k: &Keys) -> bool {
        self.on_key(vk, k)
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
        self.dirty
    }

    fn ext(&self) -> &'static str {
        "pptx"
    }

    fn save(&mut self, path: &Path) -> Result<(), String> {
        let bytes = save::save(&mut self.d)?;
        app::write_atomic(path, &bytes)?;
        self.dirty = false;
        self.ver += 1;
        Ok(())
    }

    fn reset_device(&mut self) {
        self.rt = None;
        self.imgs.clear();
        self.thumbs.clear();
        self.main = None;
    }

    fn print_pages(&mut self, _rt: &ID2D1RenderTarget) -> Result<Vec<(f32, f32)>, String> {
        let k = 96.0 / 72.0;
        Ok(vec![(self.d.w * k, self.d.h * k); self.shown().len()])
    }

    fn print_page(&mut self, p: &mut Painter<Act>, i: usize) {
        if let Some(&s) = self.shown().get(i) {
            super::render::draw_slide(p.rt, &self.d, s, 0.0, 0.0, 96.0 / 72.0, &mut self.imgs, false, None);
        }
    }

    fn editing(&self) -> bool {
        self.edit && self.present.is_none()
    }

    fn fullscreen(&self) -> bool {
        self.present.is_some()
    }
}
