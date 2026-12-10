//! "İndirme bitti" penceresi (`--done <dosya>`): ekranın ortasında, odak çalmadan
//! açılır; Aç / Klasörü aç / Kapat. Üstünde durulmazsa 15 sn sonra kapanır.

use crate::{filter::glyph, fmt, short::shorten, ui};
use carlui_dl::Category;
use carlui_ui::{
    paint::{Align, Painter, R, TEXT},
    view::{self, Ctx, Opts, View},
};
use std::time::{Duration, Instant};
use windows::{
    core::Result,
    Win32::{
        Foundation::RECT,
        UI::{
            HiDpi::GetDpiForSystem,
            WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS},
        },
    },
};

const W: f32 = 380.0;
const H: f32 = 150.0;
const LIFE: Duration = Duration::from_secs(15);

#[derive(Clone, Debug)]
pub enum A {
    Nothing,
    Open,
    Reveal,
    Close,
}

struct Done {
    path: String,
    name: String,
    sub: String,
    /// Fare en son üstteyken (ya da açılışta) başlayan süre.
    since: Instant,
    hot: bool,
}

impl View for Done {
    type A = A;

    fn paint(&mut self, p: &mut Painter<A>, w: f32, h: f32) {
        let all = R::new(0.0, 0.0, w, h);
        p.hit(all, A::Nothing);
        self.hot = p.hover(all);
        let x = 16.0;
        let icon = R::new(x, 16.0, 40.0, 40.0);
        p.round(icon, 9.0, ui::BLUE, 1.0);
        p.glyph(glyph(Category::of(&self.name)), icon, 18.0, TEXT, 0.95);
        let tx = icon.right() + 12.0;
        let tw = w - tx - 16.0;
        p.text(t!("İndirme bitti", "Download complete"), R::new(tx, 12.0, tw, 18.0), 11.5, false, TEXT, 0.6, Align::Left);
        let name = shorten(p, &self.name, 14.0, tw);
        p.text(&name, R::new(tx, 29.0, tw, 20.0), 14.0, true, TEXT, 0.95, Align::Left);
        let sub = shorten(p, &self.sub, 12.0, tw);
        p.text(&sub, R::new(tx, 49.0, tw, 18.0), 12.0, false, TEXT, 0.6, Align::Left);

        let (bh, gap) = (34.0, 8.0);
        let bw = (w - 32.0 - gap * 2.0) / 3.0;
        let y = h - 16.0 - bh;
        p.button(R::new(x, y, bw, bh), Some('\u{E8E5}'), t!("Aç", "Open"), A::Open, true, false);
        p.button(R::new(x + bw + gap, y, bw, bh), Some('\u{E838}'), t!("Klasörü aç", "Folder"), A::Reveal, true, false);
        p.button(R::new(x + (bw + gap) * 2.0, y, bw, bh), None, t!("Kapat", "Close"), A::Close, true, false);
    }

    fn click(&mut self, a: A, ctx: &mut Ctx) {
        match a {
            A::Nothing => return,
            A::Open => ui::open(&self.path),
            A::Reveal => ui::reveal(&self.path),
            A::Close => {}
        }
        ctx.close = true;
    }

    fn key(&mut self, vk: u16, ctx: &mut Ctx) -> bool {
        if vk == 0x1B {
            ctx.close = true;
        }
        true
    }

    fn tick(&mut self, ctx: &mut Ctx) {
        if self.hot {
            self.since = Instant::now();
        } else if self.since.elapsed() > LIFE {
            ctx.close = true;
        }
    }
}

/// Alt satır: "48 MB · İndirilenler\Programlar".
fn sub(path: &std::path::Path) -> String {
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let dir = path.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let dir = match dir.strip_prefix(&home) {
        Some(rest) if !home.is_empty() => rest.trim_start_matches('\\').to_string(),
        _ => dir,
    };
    if size > 0 { format!("{} · {dir}", fmt::size(size)) } else { dir }
}

pub fn run(path: &str) -> Result<()> {
    let p = std::path::Path::new(path);
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string());
    let mut work = RECT::default();
    let scale = unsafe {
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut work as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        GetDpiForSystem().max(96) as f32 / 96.0
    };
    // Ekranın ortasında.
    let at = ((work.left + work.right - (W * scale) as i32) / 2, (work.top + work.bottom - (H * scale) as i32) / 2);
    let v = Done { path: path.to_string(), sub: sub(p), name, since: Instant::now(), hot: false };
    view::run(v, Opts { title: t!("İndirme bitti", "Download complete").into(), w: W, h: H, at: Some(at), popup: true, noactivate: true, timer_ms: 500, ..Default::default() })?;
    Ok(())
}
