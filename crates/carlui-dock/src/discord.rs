//! Önizleme kartındaki Discord düğmeleri: mikrofon, kulaklık, ekran paylaşma.
//!
//! Discord'un kendi düğmelerine ekran erişilebilirliğiyle (UI Automation)
//! basılır; tuş gönderilmez, hesapla ilgili bir şey okunmaz. Düğmeler addan
//! değil sabit kimlikten bulunur: Discord'un dili fark etmez. Bu kimlikleri
//! vermeyen eski sürümde düğmeler hiç gösterilmez.
//!
//! Sorgular arka planda çalışır: önizleme son bilinen durumla açılır, durum
//! değişince `media::WM_APP_MEDIA` gelir.

use crate::{apps::AppId, media::WM_APP_MEDIA};
use carlui_core::warn;
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Mutex,
    },
    time::Duration,
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::Com::*,
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
};

const MUTE_ID: &str = "user-panel-mute";
const DEAFEN_ID: &str = "user-panel-deafen";
/// Yalnızca sesli kanaldayken vardır.
const STREAM_ID: &str = "rtc-stream";
/// Yayın sürerken düğmenin adı "durdur" anlamına gelir (küçük harf).
const STOP_WORDS: &[&str] = &["stop", "durdur", "beenden", "arrêter", "detener", "interrompi", "parar"];
/// Komuttan sonra Discord'un durumunu güncellemesi için tanınan süre.
const SETTLE: Duration = Duration::from_millis(350);
/// Küçültülmüş pencerenin geri gelmesi için en çok beklenen süre.
const RESTORE_TRIES: u32 = 30;
const RESTORE_STEP: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    Mute,
    Deafen,
    Stream,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct State {
    /// Düğmelerin bulunduğu ana pencere.
    pub hwnd: isize,
    pub muted: bool,
    pub deafened: bool,
    /// Ekran paylaşılıyor mu. `None`: sesli kanalda değil, düğme soluk.
    pub stream: Option<bool>,
}

impl State {
    /// Tıklayınca beklenen yeni durum. Kulaklık kapalıyken mikrofonu açmak
    /// Discord'da kulaklığı da açar. Yayın başlatmak seçim penceresi açar:
    /// durum ancak kullanıcı seçince değişir.
    pub fn next(mut self, cmd: Cmd) -> Self {
        match cmd {
            Cmd::Mute if self.deafened => (self.muted, self.deafened) = (false, false),
            Cmd::Mute => self.muted = !self.muted,
            // Discord mikrofonu da birlikte kapatıp açar. Önceden ayrıca kapatılmışsa
            // kapalı kalır; o durum hemen ardından okunup düzeltilir.
            Cmd::Deafen => (self.muted, self.deafened) = (!self.deafened, !self.deafened),
            Cmd::Stream => self.stream = self.stream.map(|_| false),
        }
        self
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static SCANNING: AtomicBool = AtomicBool::new(false);
/// Son komutun sırası: art arda tıklamada yalnızca sonuncusunun okuduğu durum
/// geçerli, aradakiler düğmeyi geri çevirmesin.
static SEQ: AtomicU32 = AtomicU32::new(0);
static PENDING: AtomicU32 = AtomicU32::new(0);

pub fn is_discord(id: &AppId) -> bool {
    matches!(id.stem.as_str(), "discord" | "discordptb" | "discordcanary")
}

/// Son bilinen durum; beklemez.
pub fn find(id: &AppId) -> Option<State> {
    if !is_discord(id) {
        return None;
    }
    *STATE.lock().ok()?
}

unsafe fn by_id(ua: &IUIAutomation, root: &IUIAutomationElement, id: &str) -> Option<IUIAutomationElement> {
    let cond = ua.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from(BSTR::from(id))).ok()?;
    root.FindFirst(TreeScope_Descendants, &cond).ok()
}

unsafe fn toggled(e: &IUIAutomationElement) -> Option<bool> {
    let p = e.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId).ok()?;
    p.CurrentToggleState().ok().map(|s| s == ToggleState_On)
}

fn says_stop(name: &str) -> bool {
    let n = name.to_lowercase();
    STOP_WORDS.iter().any(|w| n.contains(w))
}

unsafe fn streaming(e: &IUIAutomationElement) -> bool {
    toggled(e).unwrap_or(false) || e.CurrentName().is_ok_and(|n| says_stop(&n.to_string()))
}

unsafe fn press(e: &IUIAutomationElement) -> Result<()> {
    if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
        return p.Toggle();
    }
    e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?.Invoke()
}

unsafe fn automation() -> Result<IUIAutomation> {
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
}

unsafe fn read(ua: &IUIAutomation, hwnd: isize) -> Option<State> {
    let root = ua.ElementFromHandle(HWND(hwnd as _)).ok()?;
    let muted = toggled(&by_id(ua, &root, MUTE_ID)?)?;
    let deafened = toggled(&by_id(ua, &root, DEAFEN_ID)?)?;
    let stream = by_id(ua, &root, STREAM_ID).map(|e| streaming(&e));
    Some(State { hwnd, muted, deafened, stream })
}

fn store(new: Option<State>, notify: isize, always: bool) {
    let Ok(mut cur) = STATE.lock() else { return };
    let changed = *cur != new;
    *cur = new;
    drop(cur);
    if changed || always {
        unsafe {
            let _ = PostMessageW(HWND(notify as _), WM_APP_MEDIA, WPARAM(0), LPARAM(0));
        }
    }
}

/// Durumu arka planda okur. Süren bir okuma ya da komut varsa bir şey yapmaz.
pub fn refresh(id: &AppId, windows: &[HWND], notify: HWND) {
    if !is_discord(id) || windows.is_empty() || SCANNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let wins: Vec<isize> = windows.iter().map(|h| h.0 as isize).collect();
    let notify = notify.0 as isize;
    std::thread::spawn(move || {
        let seq = SEQ.load(Ordering::SeqCst);
        let found = unsafe { automation().ok().and_then(|ua| wins.iter().find_map(|&h| read(&ua, h))) };
        if PENDING.load(Ordering::SeqCst) == 0 && SEQ.load(Ordering::SeqCst) == seq {
            store(found, notify, false);
        }
        SCANNING.store(false, Ordering::SeqCst);
    });
}

/// Düğmeye basar, sonra gerçek durumu bildirir: basma tutmadıysa düğme geri
/// döner. `want`: tıklayınca beklenen durum; Discord zaten o durumdaysa basılmaz.
pub fn send(cmd: Cmd, want: State, notify: HWND) {
    let notify = notify.0 as isize;
    let seq = SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    PENDING.fetch_add(1, Ordering::SeqCst);
    std::thread::spawn(move || {
        let now = unsafe {
            automation().ok().and_then(|ua| {
                if let Err(e) = run(&ua, cmd, want) {
                    warn!("Discord düğmesine basılamadı: {cmd:?}: {e}");
                }
                std::thread::sleep(SETTLE);
                read(&ua, want.hwnd)
            })
        };
        if SEQ.load(Ordering::SeqCst) == seq {
            store(now, notify, true);
        }
        PENDING.fetch_sub(1, Ordering::SeqCst);
    });
}

unsafe fn run(ua: &IUIAutomation, cmd: Cmd, want: State) -> Result<()> {
    let hwnd = HWND(want.hwnd as _);
    // Paylaşılacak ekran Discord'un penceresinde seçilir: önce pencere görünsün.
    if cmd == Cmd::Stream {
        for _ in 0..RESTORE_TRIES {
            if !IsIconic(hwnd).as_bool() {
                break;
            }
            std::thread::sleep(RESTORE_STEP);
        }
    }
    let root = ua.ElementFromHandle(hwnd)?;
    let id = match cmd {
        Cmd::Mute => MUTE_ID,
        Cmd::Deafen => DEAFEN_ID,
        Cmd::Stream => STREAM_ID,
    };
    let e = by_id(ua, &root, id).ok_or_else(|| Error::new(E_FAIL, "düğme bulunamadı"))?;
    let goal = match cmd {
        Cmd::Mute => Some(want.muted),
        Cmd::Deafen => Some(want.deafened),
        Cmd::Stream => None,
    };
    if goal.is_some() && toggled(&e) == goal {
        return Ok(());
    }
    press(&e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yalniz_discord() {
        let id = |exe: &str| AppId::of_window("", exe);
        assert!(is_discord(&id(r"C:\Users\x\AppData\Local\Discord\app-1.0.9275\Discord.exe")));
        assert!(is_discord(&id(r"C:\x\DiscordPTB.exe")) && is_discord(&id(r"C:\x\DiscordCanary.exe")));
        assert!(!is_discord(&id(r"C:\x\Spotify.exe")) && !is_discord(&id(r"C:\x\discordfx.exe")));
    }

    #[test]
    fn beklenen_durum() {
        let s = State::default();
        assert!(s.next(Cmd::Mute).muted && !s.next(Cmd::Mute).next(Cmd::Mute).muted);
        let k = s.next(Cmd::Deafen);
        assert!(k.deafened && k.muted);
        assert_eq!(k.next(Cmd::Deafen), s);
        // Kulaklık kapalıyken mikrofonu açmak ikisini de açar.
        let d = State { muted: true, deafened: true, ..s };
        assert_eq!((d.next(Cmd::Mute).muted, d.next(Cmd::Mute).deafened), (false, false));
        // Yayın: başlatınca durum kullanıcı seçene dek değişmez, kanalda değilken hiç değişmez.
        assert_eq!(State { stream: Some(false), ..s }.next(Cmd::Stream).stream, Some(false));
        assert_eq!(State { stream: Some(true), ..s }.next(Cmd::Stream).stream, Some(false));
        assert_eq!(s.next(Cmd::Stream).stream, None);
    }

    #[test]
    fn yayin_dugmesinin_adi() {
        for n in ["Stop Streaming", "Yayını Durdur"] {
            assert!(says_stop(n), "{n}");
        }
        for n in ["Share Your Screen", "Ekranını Paylaş"] {
            assert!(!says_stop(n), "{n}");
        }
    }
}
