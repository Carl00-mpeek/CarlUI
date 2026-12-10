//! Satırın sağ tık menüsü.

use super::A;
use carlui_dl::store::{Item, State};
use carlui_ui::glassmenu::{self, Icon, Row};
use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};
use windows::Win32::Foundation::HWND;

/// Kayda uyan eylemler (menü sırası).
pub fn actions(it: &Item) -> Vec<(char, &'static str, A)> {
    let mut v: Vec<(char, &'static str, A)> = Vec::new();
    if it.state == State::Done {
        v.push(('\u{E8E5}', t!("Aç", "Open"), A::Open));
    }
    v.push(('\u{E838}', t!("Klasörü aç", "Open folder"), A::Reveal));
    v.push(('\u{E8C8}', t!("Bağlantıyı kopyala", "Copy link"), A::Copy));
    match it.state {
        State::Running => {
            v.push(('\u{E769}', t!("Duraklat", "Pause"), A::Pause));
            v.push(('\u{E711}', t!("İptal", "Cancel"), A::Cancel));
        }
        State::Paused => {
            v.push(('\u{E768}', t!("Sürdür", "Resume"), A::Resume));
            v.push(('\u{E711}', t!("İptal", "Cancel"), A::Cancel));
        }
        State::Done => v.push(('\u{E72C}', t!("Yeniden indir", "Download again"), A::Retry)),
        State::Failed | State::Cancelled => v.push(('\u{E72C}', t!("Yeniden dene", "Retry"), A::Retry)),
    }
    if !it.state.live() {
        v.push(('\u{E74D}', t!("Listeden kaldır", "Remove from list"), A::Remove));
    }
    v
}

pub fn show(owner: HWND, it: &Item) -> Option<A> {
    let acts = actions(it);
    let rows = acts.iter().enumerate().map(|(id, (g, text, _))| Row::Item { id, text: text.to_string(), icon: Icon::Glyph(*g, None) }).collect();
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    let i = glassmenu::run(owner, rows, None, (pt.x, pt.y))?;
    acts.into_iter().nth(i).map(|(_, _, a)| a)
}
