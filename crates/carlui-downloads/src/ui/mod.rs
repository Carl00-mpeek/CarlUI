//! Ana pencere: durum ve girdi. Çizim `top` (adres kutusu, süzgeçler),
//! `list` (indirme listesi) ve `detail` (seçili indirme) dosyalarındadır;
//! sağ tık menüsü `menu`'de.
//!
//! Liste CarlUI adasının yazdığı `downloads.json`'dan okunur (yarım saniyede
//! bir, yalnızca dosya değiştiyse). İndir, duraklat, iptal… komutları veri
//! yoluyla adaya gider; indirmeyi ada yapar, pencere kapansa da sürer.

mod detail;
mod list;
mod menu;
mod top;

use crate::{field::Field, filter::Filter, info::Info};
use carlui_dl::{
    cmd::{valid_url, Cmd},
    store::{self, Item, State},
};
use carlui_ui::{
    paint::{Painter, R},
    view::{self, Ctx, Opts, View},
};
use std::time::{Duration, Instant, SystemTime};
use windows::{
    core::*,
    Win32::{
        Foundation::HWND,
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
};

pub const CLASS: &str = "CarlDownloads";
/// İndirme mavisi: yeni logoların orta tonu (adadakiyle aynı).
pub const BLUE: u32 = 0x398FE0;
const PAD: f32 = 16.0;

#[derive(Clone, Debug)]
pub enum A {
    Nothing,
    Url,
    Add,
    Info,
    Filter(usize),
    Row(u64),
    Copy,
    Open,
    Reveal,
    Pause,
    Resume,
    Cancel,
    Retry,
    Remove,
    Clear,
}

pub struct Ui {
    items: Vec<Item>,
    /// `items` içindeki sıralar: süzülmüş, en yeni üstte.
    view: Vec<usize>,
    filter: usize,
    sel: Option<u64>,
    url: Field,
    scroll: usize,
    rows: usize,
    /// Kayıt dosyasının son okunan değişme zamanı.
    stamp: Option<SystemTime>,
    /// Kısa bilgi satırı ("Eklendi", "CarlUI çalışmıyor") ve zamanı.
    note: Option<(String, Instant)>,
    /// Eklenen indirme listeye düşünce seçilsin: eklemeden önceki en büyük kimlik.
    follow: Option<u64>,
    /// Çift tıklama: son tıklanan satır ve zamanı.
    last: Option<(u64, Instant)>,
    info: Info,
    hwnd: HWND,
}

pub fn open(path: &str) {
    unsafe {
        ShellExecuteW(HWND::default(), w!("open"), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// Gezgin'de dosyayı seçili gösterir; dosya yoksa klasörünü açar.
pub fn reveal(path: &str) {
    let p = std::path::Path::new(path);
    if p.exists() {
        unsafe {
            ShellExecuteW(HWND::default(), w!("open"), w!("explorer.exe"), &HSTRING::from(format!("/select,\"{path}\"")), PCWSTR::null(), SW_SHOWNORMAL);
        }
    } else if let Some(d) = p.parent().filter(|d| d.exists()) {
        open(&d.to_string_lossy());
    }
}

impl Ui {
    fn selected(&self) -> Option<&Item> {
        self.sel.and_then(|id| self.items.iter().find(|i| i.id == id))
    }

    fn say(&mut self, s: &str) {
        self.note = Some((s.to_string(), Instant::now()));
    }

    /// Dosya değiştiyse yeniden okur.
    fn reload(&mut self, force: bool) {
        let stamp = std::fs::metadata(store::file()).and_then(|m| m.modified()).ok();
        if !force && stamp == self.stamp {
            return;
        }
        self.stamp = stamp;
        self.items = store::load();
        if let Some(old) = self.follow {
            if let Some(n) = self.items.iter().filter(|i| i.id > old).max_by_key(|i| i.id) {
                self.sel = Some(n.id);
                self.follow = None;
            }
        }
        self.refilter();
    }

    fn refilter(&mut self) {
        self.view = crate::filter::view(&self.items, Filter::LIST[self.filter]);
        if !self.sel.is_some_and(|s| self.view.iter().any(|&i| self.items[i].id == s)) {
            self.sel = self.view.first().map(|&i| self.items[i].id);
        }
    }

    fn send(&mut self, c: Cmd) -> bool {
        if c.send() {
            return true;
        }
        self.say(t!("CarlUI çalışmıyor; önce CarlUI'yi başlat.", "CarlUI isn't running; start CarlUI first."));
        false
    }

    fn add(&mut self) {
        let url = self.url.text.trim().to_string();
        if url.is_empty() {
            return;
        }
        if !valid_url(&url) {
            self.say(t!("Bu geçerli bir indirme bağlantısı değil.", "That isn't a valid download link."));
            return;
        }
        if self.send(Cmd::Add(url)) {
            self.follow = Some(self.items.iter().map(|i| i.id).max().unwrap_or(0));
            self.url = Field::default();
            self.filter = 0;
            self.refilter();
            self.say(t!("İndirme başladı.", "Download started."));
        }
    }

    /// Seçili kayda (ya da menüden gelen eyleme) ait iş.
    fn act(&mut self, a: A) {
        let Some(it) = self.selected().cloned() else { return };
        match a {
            A::Copy => {
                crate::clip::copy(self.hwnd, &it.url);
                self.say(t!("Bağlantı kopyalandı.", "Link copied."));
            }
            A::Open if it.state == State::Done => open(&it.path),
            A::Reveal => reveal(&it.path),
            A::Pause => _ = self.send(Cmd::Pause(it.id)),
            A::Resume => _ = self.send(Cmd::Resume(it.id)),
            A::Cancel => _ = self.send(Cmd::Cancel(it.id)),
            A::Retry => _ = self.send(Cmd::Retry(it.id)),
            A::Remove => _ = self.send(Cmd::Remove(it.id)),
            _ => {}
        }
    }

    fn step(&mut self, by: isize) {
        if self.view.is_empty() {
            return;
        }
        let at = self.sel.and_then(|s| self.view.iter().position(|&i| self.items[i].id == s)).unwrap_or(0) as isize;
        let at = (at + by).clamp(0, self.view.len() as isize - 1) as usize;
        self.sel = Some(self.items[self.view[at]].id);
        if at < self.scroll {
            self.scroll = at;
        } else if at >= self.scroll + self.rows {
            self.scroll = at + 1 - self.rows;
        }
    }

    /// Bitmiş indirme: aç; değilse sürdür / yeniden indir.
    fn default_action(&mut self) {
        let Some(st) = self.selected().map(|i| i.state) else { return };
        let a = match st {
            State::Done => A::Open,
            State::Paused => A::Resume,
            State::Failed | State::Cancelled => A::Retry,
            State::Running => return,
        };
        self.act(a);
    }
}

impl View for Ui {
    type A = A;

    fn paint(&mut self, p: &mut Painter<A>, w: f32, h: f32) {
        p.hit(R::new(0.0, 0.0, w, h), A::Nothing);
        self.paint_top(p, w);
        let body = R::new(PAD, top::TOP, w - PAD * 2.0, h - top::TOP - 34.0);
        let side = R::new(body.x, body.y, top::SIDE_W, body.h);
        self.paint_side(p, side);
        let main = R::new(side.right() + 12.0, body.y, body.right() - side.right() - 12.0, body.h);
        let dh = detail::HEIGHT.min(main.h * 0.5);
        self.paint_list(p, R::new(main.x, main.y, main.w, main.h - dh - 12.0));
        self.paint_detail(p, R::new(main.x, main.bottom() - dh, main.w, dh));
        self.paint_status(p, R::new(PAD, h - 30.0, w - PAD * 2.0, 24.0));
        self.info.finish(p, w, h, A::Nothing);
    }

    fn click(&mut self, a: A, _ctx: &mut Ctx) {
        if !matches!(a, A::Info) {
            self.info.dismiss();
        }
        match a {
            A::Nothing | A::Url => {}
            A::Add => self.add(),
            A::Info => self.info.toggle(),
            A::Filter(i) => {
                self.filter = i;
                self.scroll = 0;
                self.refilter();
            }
            A::Row(id) => {
                let double = self.last.is_some_and(|(l, t)| l == id && t.elapsed() < Duration::from_millis(450));
                self.sel = Some(id);
                self.last = Some((id, Instant::now()));
                if double {
                    self.last = None;
                    self.default_action();
                }
            }
            A::Clear => {
                if self.send(Cmd::Clear) {
                    self.say(t!("Bitmiş kayıtlar temizlendi.", "Finished entries cleared."));
                }
            }
            a => self.act(a),
        }
    }

    fn right_click(&mut self, a: A, _ctx: &mut Ctx) {
        if let A::Row(id) = a {
            self.sel = Some(id);
            if let Some(a) = self.selected().cloned().and_then(|it| menu::show(self.hwnd, &it)) {
                self.act(a);
            }
        }
    }

    fn key(&mut self, vk: u16, _ctx: &mut Ctx) -> bool {
        let ctrl = view::ctrl();
        match vk {
            0x1B if self.info.dismiss() => {}
            0x1B if !self.url.text.is_empty() => self.url = Field::default(),
            0x0D if !self.url.text.trim().is_empty() => self.add(),
            0x0D => self.default_action(),
            0x26 => self.step(-1),
            0x28 => self.step(1),
            0x21 => self.step(-(self.rows as isize)),
            0x22 => self.step(self.rows as isize),
            // Ctrl+C, kutu boşken: seçili indirmenin bağlantısı.
            0x43 if ctrl && self.url.text.is_empty() => self.act(A::Copy),
            // Del, kutu boşken: bitmiş/yarıda kalmış kaydı listeden kaldır.
            0x2E if self.url.text.is_empty() && self.selected().is_some_and(|i| !i.state.live()) => self.act(A::Remove),
            _ => return self.url.key(vk, ctrl),
        }
        true
    }

    fn char(&mut self, c: char, _ctx: &mut Ctx) {
        if !view::ctrl() && !c.is_control() {
            self.url.char(c);
        }
    }

    fn wheel(&mut self, delta: f32, _at: (f32, f32), _ctx: &mut Ctx) {
        let n = (delta.abs().ceil() as usize).max(1) * 3;
        self.scroll = if delta > 0.0 { self.scroll.saturating_sub(n) } else { self.scroll + n };
    }

    fn tick(&mut self, _ctx: &mut Ctx) {
        self.reload(false);
        if self.note.as_ref().is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(5)) {
            self.note = None;
        }
    }

    fn animating(&self) -> bool {
        self.info.waiting()
    }

    fn opened(&mut self, hwnd: HWND) {
        self.hwnd = hwnd;
        self.reload(true);
        // Panoda bir indirme bağlantısı varsa kutuya hazır gelsin.
        if let Some(t) = carlui_clip::capture::plain_text().map(|t| t.trim().to_string()) {
            if valid_url(&t) && t.len() < 2048 {
                self.url = Field::new(&t);
            }
        }
    }
}

pub fn run() -> Result<()> {
    let ui = Ui {
        items: Vec::new(),
        view: Vec::new(),
        filter: 0,
        sel: None,
        url: Field::default(),
        scroll: 0,
        rows: 1,
        stamp: None,
        note: None,
        follow: None,
        last: None,
        info: Info::default(),
        hwnd: HWND::default(),
    };
    view::run(ui, Opts { title: t!("İndirmeler", "Downloads").into(), w: 980.0, h: 640.0, resizable: true, timer_ms: 500, class: CLASS, ..Default::default() })?;
    Ok(())
}
