//! Ses tuşları Windows'tan önce adada: tuşu ada alır, sesi kendisi değiştirir ve
//! kendi göstergesini açar. Tuş Gezgin'e hiç gitmediği için Windows'un ses kutusu
//! açılmaz. Ada göstergeyi açamayacaksa tuşa dokunulmaz, her şey Windows'taki gibidir.
//!
//! Öndeki pencere yönetici yetkisindeyse kanca tuşu görmez; o zaman Windows'un
//! kutusu açılır ve `winflyout` onu gizler.

use super::*;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize},
    mpsc, OnceLock,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

const WM_APP_VOLUME_ASK: u32 = WM_APP + 67;
/// Windows'un bir basışta değiştirdiği yüzde.
const STEP: u8 = 2;
/// Bu kadar yakın basışlar bir öncekinin hedefinden sürer: ses henüz yazılmamış olabilir.
const CHAIN: Duration = Duration::from_millis(500);

/// `audio::decode_level` biçiminde son hedef.
static AIM: AtomicUsize = AtomicUsize::new(0);
static MUTE_HELD: AtomicBool = AtomicBool::new(false);

thread_local! {
    static AT: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

/// Azaltmak da sessizi kaldırır (Windows'ta ölçüldü).
fn next(vk: VIRTUAL_KEY, (level, muted): (u8, bool)) -> (u8, bool) {
    match vk {
        VK_VOLUME_UP => (level.saturating_add(STEP).min(100), false),
        VK_VOLUME_DOWN => (level.saturating_sub(STEP), false),
        _ => (level, !muted),
    }
}

/// Ada göstergeyi açabilir mi? Kanca kendi iş parçacığında: adaya iletiyle sorulur.
/// Ada meşgulse beklenmez, tuş Windows'a kalır.
fn island_shows() -> bool {
    let mut yes = 0usize;
    let sent = unsafe {
        SendMessageTimeoutW(HWND(HWND_ISLAND.load(Ordering::Relaxed) as _), WM_APP_VOLUME_ASK, WPARAM(0), LPARAM(0), SMTO_BLOCK | SMTO_ABORTIFHUNG, 40, Some(&mut yes))
    };
    sent.0 != 0 && yes == 1
}

pub(crate) fn window_message(msg: u32) -> Option<LRESULT> {
    (msg == WM_APP_VOLUME_ASK).then(|| LRESULT(with_app(|a| a.shows_volume()).unwrap_or(false) as isize))
}

/// Klavye kancasından çağrılır. `true`: tuşu ada aldı.
pub(crate) fn key(vk: VIRTUAL_KEY, down: bool) -> bool {
    if !matches!(vk, VK_VOLUME_UP | VK_VOLUME_DOWN | VK_VOLUME_MUTE) {
        return false;
    }
    if !down {
        // Bırakılış Gezgin'de bir şey yapmaz; yalnız sessiz tuşunun tekrarı ayrılır.
        MUTE_HELD.store(false, Ordering::Relaxed);
        return false;
    }
    let Some(now) = audio::current() else { return false };
    if !island_shows() {
        return false;
    }
    if vk == VK_VOLUME_MUTE && MUTE_HELD.swap(true, Ordering::Relaxed) {
        return true;
    }
    let from = match AT.get() {
        Some(t) if t.elapsed() < CHAIN => audio::decode_level(AIM.load(Ordering::Relaxed)),
        _ => now,
    };
    let (level, muted) = next(vk, from);
    let code = audio::level_code(level as f32 / 100.0, muted);
    if !write(code) {
        return false;
    }
    AIM.store(code, Ordering::Relaxed);
    AT.set(Some(Instant::now()));
    unsafe {
        let _ = PostMessageW(HWND(HWND_ISLAND.load(Ordering::Relaxed) as _), WM_APP_VOLUME, WPARAM(code), LPARAM(0));
    }
    true
}

/// Sesi ayrı iş parçacığında yazar; bekleyenlerden yalnız sonuncusu yazılır.
fn write(code: usize) -> bool {
    static TX: OnceLock<mpsc::Sender<usize>> = OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<usize>();
        let _ = std::thread::Builder::new().name("volume-keys".into()).spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            while let Ok(first) = rx.recv() {
                let (level, muted) = audio::decode_level(rx.try_iter().last().unwrap_or(first));
                match carlui_core::quick::Volume::new() {
                    Some(v) => {
                        // Yalnız sessiz tuşunda yazılmasın: ara değerdeki ses yuvarlanır.
                        if (v.get().0 * 100.0).round() as u8 != level {
                            v.set(level as f32 / 100.0);
                        }
                        v.set_mute(muted);
                    }
                    None => carlui_core::warn!("ses tuşu: çıkış aygıtı yok"),
                }
            }
        });
        tx
    });
    tx.send(code).is_ok()
}

impl App {
    /// Ses tuşuna basılsa ada göstergeyi gösterir mi?
    fn shows_volume(&mut self) -> bool {
        if !self.cfg.notify.volume_osd || ((self.fullscreen || self.exclusive) && !self.cfg.game.show_osd) {
            return false;
        }
        if self.taken_screen(false).is_some_and(|game| gamescreen::osd_monitor(&self.cfg, &game).is_none()) {
            return false;
        }
        let old = self.osd.replace(Osd::Volume { level: 0, muted: false });
        let shows = self.desired() == View::Osd;
        self.osd = old;
        shows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_like_windows() {
        assert_eq!(next(VK_VOLUME_UP, (40, false)), (42, false));
        assert_eq!(next(VK_VOLUME_UP, (99, true)), (100, false));
        assert_eq!(next(VK_VOLUME_DOWN, (1, true)), (0, false));
        assert_eq!(next(VK_VOLUME_MUTE, (30, false)), (30, true));
        assert_eq!(next(VK_VOLUME_MUTE, (30, true)), (30, false));
    }
}
