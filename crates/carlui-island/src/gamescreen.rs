//! Bu modül "özel tam ekran oyunda şarkı/ses göstergesi nerede çıksın?"
//! sorununu şu yöntemle çözüyor: oyunun monitöründe beliren her pencere ya
//! oyunu masaüstüne düşürür ya da (katmanlıysa) hiç çizilmez. Başka bir
//! monitördeki pencere oyunu etkilemez; gösterge o yüzden oyunun olmadığı
//! monitöre taşınır. Tek monitörde gösterge çıkmaz.

use carlui_core::{config::Config, os, win};
use windows::Win32::{Foundation::RECT, UI::WindowsAndMessaging::GetForegroundWindow};

impl crate::App {
    /// Göstergenin girmemesi gereken monitör: oyun onu tek başına kullanıyor
    /// (ya da kullanıyor olabilir). Tam ekran olayı yalnız geçiş anını bildirir;
    /// oyun ekranı sonradan ele geçirmiş olabilir, o yüzden şimdi de bakılır.
    /// Windows 11 özel tam ekranı her zaman bildirmez: kendiliğinden açılan
    /// şarkı kartı (`song`) orada hiçbir tam ekran oyunun üstüne çıkmaz.
    pub(crate) fn taken_screen(&self, song: bool) -> Option<String> {
        if self.exclusive {
            return Some(self.game_monitor.clone());
        }
        let front = unsafe { GetForegroundWindow() };
        if win::is_media_window(front) {
            return None;
        }
        taken(win::maybe_exclusive(front), song, self.game, os::is_win11()).then(|| win::monitor_name(front))
    }
}

fn taken(maybe_exclusive: bool, song: bool, game: bool, win11: bool) -> bool {
    maybe_exclusive || (song && game && win11)
}

/// Oyunun olmadığı, göstergenin çıkacağı monitör. Önce adanın ayarlı
/// monitörü, sonra birincil, sonra herhangi biri. Oyunun monitörü
/// bilinmiyorsa ya da başka monitör yoksa `None`.
pub fn osd_monitor(cfg: &Config, game: &str) -> Option<RECT> {
    if game.is_empty() {
        return None;
    }
    let all: Vec<_> = win::monitors().into_iter().map(|m| (win::device_name(m.handle), m)).collect();
    let free = |m: &&(String, win::Monitor)| m.0 != game;
    let n = cfg.general.top_monitor as usize;
    let configured = if n == 0 { all.iter().find(|m| m.1.primary) } else { all.get(n) };
    configured
        .filter(free)
        .or_else(|| all.iter().filter(free).find(|m| m.1.primary))
        .or_else(|| all.iter().find(free))
        .map(|m| m.1.rect)
}

#[cfg(test)]
mod tests {
    use super::taken;

    #[test]
    fn song_card_stays_off_games_on_win11() {
        assert!(taken(false, true, true, true));
        // Ses göstergesi, oyun olmayan tam ekran ve Windows 10 eskisi gibi.
        assert!(!taken(false, false, true, true));
        assert!(!taken(false, true, false, true));
        assert!(!taken(false, true, true, false));
        // Ekran ele geçirilmiş olabilirse hiçbir gösterge çıkmaz.
        assert!(taken(true, false, false, false));
    }
}
