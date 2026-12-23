//! Windows 10'un kendi ses ve medya ekranı (sol üstteki koyu kutu). Aynı bilgi
//! adada gösterildiğinde o kutu gizlenir, ikisi üst üste binmez.
//!
//! Ses tuşlarında kutu çoğu zaman hiç açılmaz (`volkeys`); burası medya tuşları
//! ve adanın görmediği ses tuşları (yönetici penceresi önde) içindir.
//!
//! Kutu Gezgin'in tek bir penceresidir ve parlaklık ile uçak modunu da o
//! gösterir. Bu yüzden kalıcı kapatılmaz: her açılışında bir ses ya da medya
//! tuşundan mı geldiğine bakılır, yalnızca ada göstergeyi açtıysa gizlenir.
//! Ada kapanınca Windows'un ekranı kendiliğinden eskisi gibi çalışır.

use super::*;

pub(crate) const WM_APP_FLYOUT: u32 = WM_APP + 17;

const VOLUME_KEYS: usize = 1;
const MEDIA_KEYS: usize = 2;
/// Kutu ile ses değişikliği bu kadar yakınsa aynı tuştan gelmiştir.
const NEAR: Duration = Duration::from_millis(1000);

#[derive(Default)]
pub(crate) struct Flyout {
    hook: HWINEVENTHOOK,
    pid: u32,
    /// Hangi tuştan geldiği anlaşılmayan kutu: ses değişirse o da gizlenir.
    seen: Option<(isize, Instant)>,
    moved: Option<Instant>,
}

impl Flyout {
    /// Kancayı ayara ve çalışan Gezgin'e uydurur (Gezgin yeniden başlayabilir).
    pub fn sync(&mut self, on: bool) {
        unsafe {
            let mut pid = 0;
            if on {
                GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid));
            }
            if pid == self.pid {
                return;
            }
            self.stop();
            if pid != 0 {
                self.hook = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(shown), pid, 0, WINEVENT_OUTOFCONTEXT);
                if self.hook.is_invalid() {
                    carlui_core::warn!("Windows ses ekranı izlenemiyor");
                } else {
                    self.pid = pid;
                }
            }
        }
    }

    pub fn stop(&mut self) {
        if !self.hook.is_invalid() {
            unsafe {
                let _ = UnhookWinEvent(self.hook);
            }
        }
        self.hook = HWINEVENTHOOK::default();
        self.pid = 0;
    }
}

/// Basılı ya da az önce basılmış ses ve medya tuşları. Sormak tuşun "basılmıştı"
/// bilgisini siler; eski bir basış sonraya kalmasın diye hepsi sorulur.
fn keys_down() -> usize {
    let any = |keys: &[VIRTUAL_KEY]| keys.iter().filter(|k| unsafe { GetAsyncKeyState(k.0 as i32) } != 0).count() > 0;
    let volume = any(&[VK_VOLUME_MUTE, VK_VOLUME_DOWN, VK_VOLUME_UP]);
    let media = any(&[VK_MEDIA_NEXT_TRACK, VK_MEDIA_PREV_TRACK, VK_MEDIA_STOP, VK_MEDIA_PLAY_PAUSE]);
    (volume as usize * VOLUME_KEYS) | (media as usize * MEDIA_KEYS)
}

fn is_flyout(hwnd: HWND) -> bool {
    unsafe {
        let mut name = [0u16; 32];
        let n = GetClassNameW(hwnd, &mut name) as usize;
        // Gezgin'in başka pencereleri de bu sınıfı kullanabilir; kutu odak almaz ve hep üsttedir.
        let want = (WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP).0;
        String::from_utf16_lossy(&name[..n]) == "NativeHWNDHost"
            && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & want == want
            && FindWindowExW(hwnd, None, w!("DirectUIHWND"), None).is_ok()
    }
}

unsafe extern "system" fn shown(_: HWINEVENTHOOK, _: u32, hwnd: HWND, id_object: i32, _: i32, _: u32, _: u32) {
    if id_object == OBJID_WINDOW.0 && is_flyout(hwnd) {
        let _ = PostMessageW(HWND(HWND_ISLAND.load(Ordering::Relaxed) as _), WM_APP_FLYOUT, WPARAM(keys_down()), LPARAM(hwnd.0 as isize));
    }
}

fn hide(hwnd: isize) {
    unsafe {
        let _ = ShowWindowAsync(HWND(hwnd as _), SW_HIDE);
    }
}

impl App {
    /// Windows'un kutusu açıldı. Ses en üstte ya da en alttayken tuşa basmak
    /// sesi değiştirmez; ada göstergeyi o zaman da açar.
    pub(crate) fn flyout_shown(&mut self, hwnd: isize, keys: usize) {
        if !self.cfg.notify.volume_osd {
            return;
        }
        let near = self.flyout.moved.is_some_and(|t| t.elapsed() < NEAR);
        if keys & VOLUME_KEYS != 0 || near {
            if let Some((level, muted)) = audio::current() {
                self.show_osd(Osd::Volume { level, muted });
            }
        } else if keys & MEDIA_KEYS != 0 {
            if self.media_active() && self.desired() != View::MediaFull {
                self.show_osd(Osd::Track);
            }
        } else {
            self.flyout.seen = Some((hwnd, Instant::now()));
            return;
        }
        let shows = match self.desired() {
            View::Osd => true,
            // Açık medya kartı şarkıyı zaten gösteriyor; sistem sesini göstermiyor.
            View::MediaFull => keys & VOLUME_KEYS == 0 && !near,
            _ => false,
        };
        if shows {
            hide(hwnd);
        }
    }

    /// Sistem sesi değişti ve gösterge açıldı: az önce açılan kutu bu değişikliğindir.
    pub(crate) fn flyout_volume(&mut self) {
        self.flyout.moved = Some(Instant::now());
        if let Some((hwnd, at)) = self.flyout.seen.take() {
            if at.elapsed() < NEAR && self.desired() == View::Osd {
                hide(hwnd);
            }
        }
    }
}