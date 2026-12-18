//! Eksen yardımcıları: a = boyuna (öğelerin dizildiği), c = enine.

use super::*;

impl Dock {
    pub(super) fn vert(&self) -> bool {
        self.side.vertical()
    }

    /// Boyuna/enine konumdan görsel konumu.
    pub(super) fn pv(&self, a: f32, c: f32) -> Vector3 {
        if self.vert() { v3(c, a) } else { v3(a, c) }
    }

    /// Boyuna/enine boyuttan görsel boyutu.
    pub(super) fn ps(&self, a: f32, c: f32) -> windows::Foundation::Numerics::Vector2 {
        if self.vert() { v2(c, a) } else { v2(a, c) }
    }

    pub(super) fn along_prop(&self) -> HSTRING {
        HSTRING::from(if self.vert() { "Offset.Y" } else { "Offset.X" })
    }

    pub(super) fn across_prop(&self) -> HSTRING {
        HSTRING::from(if self.vert() { "Offset.X" } else { "Offset.Y" })
    }

    pub(super) fn size_prop(&self) -> HSTRING {
        HSTRING::from(if self.vert() { "Size.Y" } else { "Size.X" })
    }

    /// Pill'in pencere içindeki enine konumu (görünürken).
    pub(super) fn c0(&self) -> f32 {
        if self.side == DockPosition::Left { self.m.bottom } else { self.m.top }
    }

    /// Otomatik gizlemede pill'in kaydığı enine konum (ekranın dışı).
    pub(super) fn c_hidden(&self) -> f32 {
        let gap = 8.0 * self.m.s;
        match self.side {
            DockPosition::Bottom => self.win_h + gap,
            DockPosition::Left => -(self.m.h + gap),
            DockPosition::Right => self.win_w + gap,
        }
    }

    /// İstemci noktasının boyuna bileşeni.
    pub(super) fn along_of(&self, x: i32, y: i32) -> i32 {
        if self.vert() { y } else { x }
    }

    /// Pill'in ekran dikdörtgeni (verilen boyuna uzunlukla).
    pub(super) fn pill_rect(&self, w: f32) -> RECT {
        let a0 = ((self.len - w) / 2.0).floor() as i32;
        let c0 = self.c0() as i32;
        let (l, t, r, b) = if self.vert() {
            (c0, a0, c0 + self.m.h as i32, a0 + w.ceil() as i32)
        } else {
            (a0, c0, a0 + w.ceil() as i32, c0 + self.m.h as i32)
        };
        RECT { left: self.wpos.0 + l, top: self.wpos.1 + t, right: self.wpos.0 + r, bottom: self.wpos.1 + b }
    }
}
