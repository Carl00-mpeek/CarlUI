//! Bu modül "tabloda Excel'in vazgeçilmez araçları: formülleriyle kopyala-
//! yapıştır, doldurma tutamacı, otomatik toplam, sıralama ve süzme, bölmeleri
//! dondurma, bul / değiştir ve sayfa sekmesi menüsü (ad değiştir, sil)"
//! sorununu çözüyor. Görünüm durumu (dondurma, süzgeç) sayfa adına göre tutulur;
//! kaydetmek kitabı yeniden yüklese de kaybolmaz.

mod copy;
mod fill;
mod filter;
mod find;
mod freeze;
mod sort;
mod sum;
mod tabs;

use super::{
    formula,
    grid::{Geo, GREEN},
    view::{cursor, SheetView, MAX_C, MAX_R},
    Val,
};
use crate::{
    app::{self, Act, Cmd, Keys},
    clip,
    field::Field,
};
use carlui_core::t;
use carlui_ui::{
    glassmenu::{self, Icon, Row},
    paint::{Align, Painter, R, TEXT},
};
use std::collections::{BTreeSet, HashMap, HashSet};
pub use filter::*;
pub use find::*;

pub const SUM: u8 = 1;
pub const SORT: u8 = 2;
pub const FILTER: u8 = 3;
pub const FREEZE: u8 = 4;
pub const FIND: u8 = 5;
pub const CF: u8 = 6;
pub const CHART: u8 = 7;
pub const DATA: u8 = 8;
pub const PAGE: u8 = 9;
pub const ASK_OK: u8 = 30;
pub const ASK_CANCEL: u8 = 31;
const INK: u32 = 0x1F1F1F;

#[derive(Clone, Default)]
pub struct Pane {
    /// Donmuş (satır, sütun) sayısı.
    pub freeze: (u32, u32),
    pub filter: Option<Filter>,
    /// Süzgecin gizlediği satırlar.
    pub hidden: BTreeSet<u32>,
}

impl SheetView {
    pub(super) fn pane(&self) -> Option<&Pane> {
        self.panes.get(&self.book.sheets[self.sh].name)
    }

    fn pane_mut(&mut self) -> &mut Pane {
        let n = self.book.sheets[self.sh].name.clone();
        self.panes.entry(n).or_default()
    }

    pub(super) fn frozen(&self) -> (u32, u32) {
        self.pane().map_or((0, 0), |p| p.freeze)
    }

    pub(super) fn hidden(&self, r: u32) -> bool {
        self.pane().is_some_and(|p| p.hidden.contains(&r))
    }

    pub(super) fn tool(&mut self, id: u8) {
        if id != NEXT && id != REPLACE && id != REPLACE_ALL && id != CLOSE && id != ASK_OK && id != ASK_CANCEL && !self.commit() {
            return;
        }
        match id {
            SUM => self.auto_sum(),
            SORT => self.sort_menu(),
            FILTER => self.toggle_filter(),
            FREEZE => self.freeze_menu(),
            FIND => self.open_find(false),
            NEXT => self.find_next(),
            REPLACE => self.replace_one(),
            REPLACE_ALL => self.replace_all(),
            CLOSE => self.find = None,
            CF => self.cf_menu(),
            CHART => self.chart_menu(),
            DATA => self.data_menu(),
            PAGE => self.page_menu(),
            ASK_OK => self.ask_ok(),
            ASK_CANCEL => self.ask = None,
            _ => {}
        }
    }
}
