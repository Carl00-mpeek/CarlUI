//! Bu modül CarlHub'daki ekran görüntüsü aracının yerini alıyor. Eskisi tüm
//! ekranı seçenek sunmadan masaüstüne kaydediyordu; tam ekran oyunda da
//! oyunu arka plana atıyordu. Burada:
//! - Kısayol (`shortcuts.screenshot`, varsayılan Alt+X) alçak düzey klavye
//!   kancasıyla yakalanır; oyunlarda da çalışır.
//! - Tüm monitörler o an birlikte dondurulur, düzenleyici hepsine yayılır:
//!   alan seç (monitörler arası da), çiz, yaz, sil, geri al; Kopyala ya da Kaydet.
//! - Düzenleyici odak almaz: tuşlar ve tıklamalar kancadan okunup öndeki
//!   uygulamaya gitmeden yutulur. Böylece oyun simge durumuna düşmez; pencerenin
//!   oyun olup olmadığını bilmek gerekmez. Yönetici penceresi öndeyken tuşlar
//!   kısayol olarak ödünç alınır. Yalnız Başlat ve bildirim paneli öndeyken odak alınır.
//! - Pencere 254/255 opaklıktadır: tam opak olsa Windows özel (exclusive) tam
//!   ekrandaki oyunu odak alınmasa da tam ekrandan düşürür.
//! - Ekranı tek başına kullanan oyunda düzenleyici görünmez ve oyunu düşürebilir.
//!   Kuşkulu durumda önce küçük bir işaret denenir; görünmezse düzenleyici hiç açılmaz,
//!   oyunun ekranı doğrudan alınır, bildirimdeki "Düzenle" ile alan kırpılır.
//! - "Yazıyı kopyala" (Ctrl+T) seçimdeki metni OCR ile okuyup panoya koyar (bkz. `ocr`).
//! - Seçimdeki QR kodları okunup türüne ayrılır (bkz. `qr`); 2FA QR'ı tek
//!   düğmeyle Carl Vault'a aktarılır.
//! - Bitince adaya "Aç / Düzenle / Sil" düğmeli bir bildirim düşer. Sil
//!   dosyayı Geri Dönüşüm Kutusu'na atar, panodaki kaydı da kaldırır.
//!
//! Dosyalar:
//! - `app`: Uygulama tarafı: çekimi başlatma, bitirme, yazı ve QR işleri
//! - `hooks`: Klavye kancası ile düzenleyici penceresinin mesajları
//! - `seen`: Oyunun üstünde açılan pencere gerçekten görünüyor mu
//! - `elevated`: Yönetici penceresi öndeyken tuşlar
//! - `keys`: Hangi tuşun düzenleyiciye, hangisinin uygulamaya gideceği
//! - `mouse`: Fare kancası ve imleci kilitli oyunlarda kendi imlecimiz
//! - `disk`: Görüntü dosyaları: ad verme, açma, geri dönüşüm, PNG okuma ve yazma

mod capture;
mod ocr;
mod overlay;
pub(crate) mod qr;
mod app;
mod disk;
mod elevated;
mod hooks;
mod keys;
mod mouse;
mod seen;
pub use disk::*;
use hooks::*;

use crate::*;
use carlui_core::config::{ShotAction, ShotFormat};
use overlay::{Out, Overlay};
use zeroize::{Zeroize, Zeroizing};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU32},
};
use windows::Win32::UI::Shell::{SHFileOperationW, ShellExecuteW, SHFILEOPSTRUCTW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT, FO_DELETE};

// WM_APP+40/41 carlui-core'da (WM_CARLUI_SEARCH/START) adaya gelen mesajlar;
// çakışmasın diye ekran görüntüsü 60'tan başlar.
const WM_APP_SHOT: u32 = WM_APP + 60;
/// Fare tuşuna atanmış ekran görüntüsü kısayolunun kimliği.
const HOTKEY_SHOT: i32 = 3;
const WM_APP_SHOT_KEY: u32 = WM_APP + 61;
const WM_APP_SHOT_CHAR: u32 = WM_APP + 62;
const WM_APP_SHOT_MOUSE: u32 = WM_APP + 63;
/// Win+X metin seçme: bir ekranın OCR kelimeleri hazır (`TEXT_IN`).
const WM_APP_TEXT_WORDS: u32 = WM_APP + 64;
/// Win ya da Alt+Tab'a basıldı: düzenleyici kapansın.
const WM_APP_SHOT_LEAVE: u32 = WM_APP + 65;
/// Düzenleyici ekranda görünüyor mu, denetim bitti (`seen`): (evet mi, açılış no).
const WM_APP_SHOT_SEEN: u32 = WM_APP + 66;
/// Metin seçme kipi açık (imleç I biçiminde).
pub(super) static TEXT_MODE: AtomicBool = AtomicBool::new(false);
/// Her metin seçme açılışında artar: eski OCR sonuçları yeni pencereye karışmasın.
static TEXT_GEN: AtomicU32 = AtomicU32::new(0);
/// OCR iş parçacığından gelen sonuçlar: (açılış no, kelimeler ya da hata).
static TEXT_IN: std::sync::Mutex<Vec<(u32, std::result::Result<Vec<ocr::Word>, String>)>> = std::sync::Mutex::new(Vec::new());
const CLASS: PCWSTR = w!("CarlUI.Shot");

/// Kısayol: sanal tuş + değiştirici bitleri (1 Ctrl, 2 Alt, 4 Shift, 8 Win).
static SHOT_VK: AtomicU32 = AtomicU32::new(0);
static SHOT_MODS: AtomicU32 = AtomicU32::new(0);
/// Düzenleyici açık ve odaksız: tüm tuşlar/tıklamalar bize gelsin.
static PASSIVE: AtomicBool = AtomicBool::new(false);
static OVERLAY_HWND: AtomicIsize = AtomicIsize::new(0);

/// Cevabı beklenen açılış (bkz. `seen`).
struct Trial {
    gen: u32,
    at: Instant,
    frame: capture::Frame,
    editing: Option<PathBuf>,
    text: bool,
    /// Oyunun ekranı.
    area: RECT,
}

pub struct Shots {
    keys: KeyHook,
    mouse: Option<mouse::MouseHook>,
    /// Yönetici penceresi öndeyken tuşlar buradan gelir.
    borrowed: Option<elevated::Borrowed>,
    /// Oyunun üstünde görünüp görünmeyeceğine bakılan açılış.
    trial: Option<Trial>,
    /// Odak alındıysa kapanınca geri verilecek pencere.
    back: Option<HWND>,
    overlay: Option<Overlay>,
    last: Option<String>,
    count: u32,
}

impl Shots {
    pub fn new(_island: HWND) -> Self {
        unsafe {
            let inst = GetModuleHandleW(None).unwrap_or_default();
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(overlay_proc), hInstance: inst.into(), lpszClassName: CLASS, ..Default::default() });
            Self { keys: KeyHook::start(), mouse: None, borrowed: None, trial: None, back: None, overlay: None, last: None, count: 0 }
        }
    }

    pub fn set_combo(&self, cfg: &Config) {
        let island = HWND(HWND_ISLAND.load(Ordering::Relaxed) as _);
        carlui_core::hotkey::unregister(island, HOTKEY_SHOT);
        match cfg.shortcuts.screenshot_combo() {
            // Klavye kancası fare tuşunu görmez.
            Some(c) if c.is_mouse() => {
                SHOT_VK.store(0, Ordering::Relaxed);
                carlui_core::hotkey::register_as(island, HOTKEY_SHOT, c, WM_APP_SHOT);
            }
            Some(c) => {
                let m = c.mods;
                SHOT_VK.store(c.vk, Ordering::Relaxed);
                SHOT_MODS.store(m.ctrl as u32 | (m.alt as u32) << 1 | (m.shift as u32) << 2 | (m.win as u32) << 3, Ordering::Relaxed);
                // Yedek: yönetici olarak çalışan bir pencere öndeyken klavye kancası
                // tuşları göremez (Windows daha yüksek yetkili sürecin girdisini
                // vermez); Windows kancayı yavaş bulup sessizce de kaldırabilir.
                // RegisterHotKey ikisinde de çalışır. Kanca çalışıyorsa tuşu önce o
                // yutar, bu kayıt tetiklenmez; iki kez açılma olmaz.
                if let Err(e) = carlui_core::hotkey::register(island, HOTKEY_SHOT, c) {
                    carlui_core::warn!("ekran görüntüsü yedek kısayolu kaydedilemedi (başka bir uygulama kullanıyor olabilir): {e}");
                }
            }
            None => SHOT_VK.store(0, Ordering::Relaxed),
        }
    }

    pub fn debug(&self) -> serde_json::Value {
        let o = self.overlay.as_ref();
        serde_json::json!({
            "hook": self.keys.live(),
            "open": o.is_some(),
            "passive": o.map(|o| o.passive),
            "editing": o.and_then(|o| o.editing.as_ref().map(|p| p.display().to_string())),
            "selection": o.map(|o| o.has_selection()),
            "sel": o.and_then(|o| o.debug_sel()).map(|s| [s.0, s.1, s.2, s.3]),
            "last": self.last,
            "count": self.count,
        })
    }
}


pub(crate) fn window_message(_hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    match msg {
        // Düzenleyici oyun üstünde açıkken kısayol yeni bir görüntü başlatmaz.
        WM_APP_SHOT if PASSIVE.load(Ordering::Relaxed) => {}
        // Deneme adasında öteki yollar da denenebilir: 1 metin seçme, 2 "Düzenle".
        WM_APP_SHOT if wp.0 != 0 && crate::sandbox::on() => {
            with_app(|a| match wp.0 {
                1 => a.text_start(),
                _ => a.shot_edit(&crate::sandbox::dir().join("duzenle.png").display().to_string()),
            });
        }
        WM_APP_SHOT => {
            with_app(|a| a.shot_start());
        }
        // Klavye kancası tuşu kaçırdığında (yönetici penceresi öndeyken) gelen yedek.
        WM_HOTKEY if wp.0 as i32 == HOTKEY_SHOT => {
            if !PASSIVE.load(Ordering::Relaxed) {
                info!("ekran görüntüsü kısayolu yedek yoldan geldi (klavye kancası görmedi)");
                // Yönetici penceresinde beklenen yol budur. Değilse Windows kancayı
                // kaldırmıştır; kısayol geldiğine göre tuş bırakılmadan yenisi kurulur.
                let blind = carlui_core::raise::elevated(unsafe { GetForegroundWindow() });
                with_app(|a| {
                    if !blind {
                        a.shots.keys.renew();
                    }
                    a.shot_start();
                });
            }
        }
        WM_HOTKEY if elevated::ours(wp.0 as i32) => {
            if PASSIVE.load(Ordering::Relaxed) {
                let (vk, ctrl, chars) = elevated::read(lp);
                with_app(|a| a.shot_input(|o| o.key(vk, ctrl)));
                for c in chars {
                    with_app(|a| a.shot_input(|o| {
                        o.char(c);
                        Out::None
                    }));
                }
            }
        }
        WM_APP_SHOT_SEEN => {
            with_app(|a| a.shot_seen(wp.0 != 0, lp.0 as u32));
        }
        WM_APP_TEXT_WORDS => {
            with_app(|a| a.text_words());
        }
        WM_APP_SHOT_LEAVE => {
            with_app(|a| a.shot_finish(Out::Cancel));
        }
        WM_APP_SHOT_KEY => {
            let (vk, ctrl) = (wp.0 as u16, lp.0 != 0);
            with_app(|a| a.shot_input(|o| o.key(vk, ctrl)));
        }
        WM_APP_SHOT_CHAR => {
            if let Some(c) = char::from_u32(wp.0 as u32) {
                with_app(|a| a.shot_input(|o| {
                    o.char(c);
                    Out::None
                }));
            }
        }
        _ => return None,
    }
    Some(LRESULT(0))
}

/// OCR metnini geçici dosyaya yazar ve çeviriciyi başlatır.
fn start_translate(text: &str) -> std::result::Result<(), String> {
    let file = std::env::temp_dir().join(format!("carlui-ocr-{}.txt", std::process::id()));
    std::fs::write(&file, text.as_bytes()).map_err(|e| e.to_string())?;
    let exe = carlui_core::paths::sibling_exe("carlui-convert.exe");
    std::process::Command::new(exe).arg("--translate").arg(&file).spawn().map(|_| ()).map_err(|e| e.to_string())
}
