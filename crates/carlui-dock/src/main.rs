//! Dock modülü (`carlui-dock.exe`). Normalde `carlui.exe` tarafından başlatılır;
//! geliştirme sırasında tek başına da çalışabilir.
//!
//! Bu dosya parçaları birbirine bağlar: pencere takipçisi → dock modeli,
//! fare → dock/etiket/önizleme, girdi iş parçacığı → otomatik gizleme ve
//! Win+1…9, olay yolu → tam ekran/Win+D/kapanış, ayar dosyası → canlı yenileme.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
extern crate carlui_core;

mod apps;
mod battery;
mod dock;
mod iconcache;
mod input;
mod jumplist;
mod live;
mod media;
mod menu;
mod fly;
mod popup;
mod procs;
mod radial;
mod resolver;
mod sandbox;
mod start_guard;
mod admin_keys;
mod screens;
mod tracker;
mod bus_events;
mod commands;
mod wndproc;

use carlui_core::{
    bus::{BusClient, Event},
    config::{self, Config, DockBehavior, WinKey},
    info, log, paths,
};
use carlui_ui::gfx::Gfx;
use dock::{Dock, Kind};
use input::Input;
use popup::{Mode, Popup};
use std::{
    cell::RefCell,
    collections::VecDeque,
    sync::{Arc, Mutex},
};
use tracker::Tracker;
use windows::{
    core::*,
    UI::Composition::Desktop::DesktopWindowTarget,
    Win32::{
        Foundation::*,
        Graphics::Dwm::*,
        System::{
            LibraryLoader::GetModuleHandleW,
            Threading::CreateMutexW,
            WinRT::{Composition::ICompositorDesktopInterop, *},
        },
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_APP_BUS: u32 = WM_APP + 1;
const WM_APP_CONFIG: u32 = WM_APP + 2;
const TIMER_PREVIEW: usize = 31;
const TIMER_GRACE: usize = 32;
/// Meşgulken kaçan pencere listesi yenilemesinin yeniden denemesi.
const TIMER_REFRESH: usize = 33;
/// Çözünürlük/ölçek değişiminden sonra dock'u yeniden kurmadan önce beklenir:
/// oyun açılıp kapanırken art arda gelen ekran değişimleri tek kuruluşa iner.
const TIMER_DISPLAY: usize = 35;
const DISPLAY_SETTLE_MS: u32 = 600;
/// Tam ekran döndüğünde dock kullanılıyorsa (Win menüsünden tıklama, sağ tık menüsü)
/// gizleme ertelenir; bu zamanlayıcı iş bitince yeniden bakar.
const TIMER_FS_HIDE: usize = 36;
const FS_HIDE_RECHECK_MS: u32 = 400;
/// Tam ekrandan çıkınca art arda gelen odak olayları tek uyanışa insin diye çok
/// kısa beklenir; göze gecikme gibi gelmemeli. Çözünürlük değişimini ayrıca
/// TIMER_DISPLAY toparlar, oyuna dönülürse dock yeniden gizlenir.
const TIMER_FS_RESUME: usize = 37;
const FS_RESUME_MS: u32 = 250;

struct App {
    gfx: Gfx,
    target: DesktopWindowTarget,
    hwnd: HWND,
    dock: Dock,
    popup: Popup,
    /// Çark dock (yalnızca ana dock; ek ekran kopyalarında yok).
    radial: Option<radial::Radial>,
    tracker: Tracker,
    input: Option<Input>,
    /// Olay yolu (kum havuzunda yok).
    bus: Option<BusClient>,
    inbox: Arc<Mutex<VecDeque<Event>>>,
    pending_cfg: Arc<Mutex<Option<Config>>>,
    fullscreen: bool,
    /// Sürükleme sırasında gelen pencere değişiklikleri bırakınca uygulanır.
    sync_pending: bool,
    /// Tray paneli açıkken dock otomatik gizlenmez.
    tray_open: bool,
    /// Win menüsü açık: dock görünür ve yerinde kalır.
    start_open: bool,
    /// Ekran değişti, dock henüz yeniden kurulmadı (tam ekran bitince kurulur).
    display_dirty: bool,
    /// Canlı dock (kapalıyken `None`: hiçbir kaynak yok).
    live: Option<live::Live>,
    /// Pil sekmesi (ayar açıksa; yalnızca ana dock'ta).
    battery: Option<battery::BatteryTab>,
    /// Windows'un kendi küçülme geçişi kapatılan pencereler (son eşitleme).
    native_off: Vec<isize>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Uygulama meşgulse (modal menü içinden gelen iç içe mesaj) `false` döner.
fn with_app(f: impl FnOnce(&mut App)) -> bool {
    APP.with(|a| {
        if let Ok(mut a) = a.try_borrow_mut() {
            if let Some(a) = a.as_mut() {
                f(a);
            }
            true
        } else {
            false
        }
    })
}

fn xy(lp: LPARAM) -> (i32, i32) {
    ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32)
}

fn track_leave(hwnd: HWND) {
    let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
    unsafe {
        let _ = TrackMouseEvent(&mut tme);
    }
}

impl App {
    fn start_input(&mut self) {
        self.input = None;
        let edge = self.dock.behavior() != DockBehavior::AlwaysVisible;
        let cfg = &self.dock.cfg;
        let k = &cfg.shortcuts;
        let start = match k.win_key {
            WinKey::Menu => 2,
            WinKey::Search if cfg.launcher.enabled => 1,
            _ => 0,
        };
        // Ek ekran dock'u yalnızca kenar algılar; kısayollar ana dock'ta.
        // Kum havuzu hiç kanca kurmaz (gerçek dock'un girdisi etkilenmesin).
        self.input = if sandbox::on() {
            None
        } else if screens::child().is_some() {
            Input::start(self.hwnd, edge, false, None, 0, None, None, false)
        } else {
            Input::start(self.hwnd, edge, !cfg.dock.live.is_off(), k.app_number_mods(), start, cfg.clipboard.enabled.then(|| k.clipboard_combo()).flatten(), k.converter_mods(), cfg.shots.text_select)
        };
        input::set_fullscreen(self.fullscreen);
        self.watch_locations();
        self.update_span();
        self.register_radial();
    }

    /// Çark dock kısayolunu ayara göre kaydeder ya da kaldırır.
    fn register_radial(&mut self) {
        let Some(r) = self.radial.as_mut() else { return };
        carlui_core::hotkey::unregister(self.hwnd, radial::HOTKEY_ID);
        r.vk = 0;
        if !self.dock.cfg.dock.radial {
            return;
        }
        if let Some(c) = self.dock.cfg.shortcuts.radial_combo() {
            match carlui_core::hotkey::register(self.hwnd, radial::HOTKEY_ID, c) {
                Ok(()) => {
                    r.vk = c.vk;
                    info!("çark dock kısayolu: {}", self.dock.cfg.shortcuts.radial);
                }
                Err(e) => carlui_core::warn!("çark dock kısayolu alınamadı: {e}"),
            }
        }
    }

    /// Kısayol: kapalıysa imleçte açar, açıksa kapatır.
    fn toggle_radial(&mut self, sticky: bool, at: Option<(i32, i32)>) {
        let hwnd = self.hwnd;
        let Some(r) = self.radial.as_mut() else { return };
        if r.open {
            r.hide(hwnd);
            self.popup.hide();
            return;
        }
        if self.fullscreen {
            return;
        }
        self.popup.hide();
        if let Err(e) = r.show(&self.gfx, &self.dock, hwnd, at) {
            carlui_core::warn!("çark dock açılamadı: {e}");
        }
        if sticky {
            r.set_sticky();
        }
    }

    fn radial_tick(&mut self) {
        let hwnd = self.hwnd;
        let Some(r) = self.radial.as_mut() else { return };
        match r.tick() {
            radial::Tick::Idle => {}
            radial::Tick::Hover => match r.hovered() {
                Some((k, key)) => {
                    let anchor = r.label_anchor(k);
                    let Some(e) = self.dock.entries.iter().find(|e| e.key == key) else {
                        self.popup.hide();
                        return;
                    };
                    let (key, name) = (e.key.clone(), e.name.clone());
                    let side = self.popup.side;
                    self.popup.side = config::DockPosition::Bottom;
                    let _ = self.popup.show_label(&self.gfx, &key, &name, anchor);
                    self.popup.side = side;
                }
                None => self.popup.hide(),
            },
            radial::Tick::Activate(key) => {
                r.hide(hwnd);
                self.popup.hide();
                // Halka açıkken liste kaymış olabilir: öğe anahtarıyla bulunur.
                if let Some(i) = self.dock.index_of(&key) {
                    let fg = unsafe { GetForegroundWindow() };
                    self.dock.activate(i, fg);
                }
            }
            radial::Tick::Close => {
                r.hide(hwnd);
                self.popup.hide();
            }
        }
    }

    /// Tam ekranda dock gizli: oyunun imleç/pencere kıpırtılarını dinlemeye gerek yok.
    fn watch_locations(&mut self) {
        self.tracker.watch_locations(!self.fullscreen && self.dock.behavior() == DockBehavior::Intellihide);
    }

    fn update_span(&mut self) {
        let (l, r, edge, side) = self.dock.edge_span();
        input::set_span(l, r, edge, side);
        self.popup.side = side;
    }

    /// Basılı görünen tuşun bırakma mesajı kaçtı mı? Yönetici penceresi öndeyken
    /// (kurulum programı gibi) Windows GetAsyncKeyState'e hep "basılı değil" der;
    /// ona güvenilirse her tıklama yarıda iptal olur. Orada yalnızca fare
    /// yakalamasına bakılır: yakalama bizdeyse bırakma mesajı da bize gelir.
    fn press_lost(&self) -> bool {
        unsafe {
            if GetCapture() != self.hwnd {
                return true;
            }
            GetAsyncKeyState(VK_LBUTTON.0 as i32) >= 0 && !start_guard::elevated(GetForegroundWindow())
        }
    }

    fn refresh_windows(&mut self) {
        self.tracker.refresh();
        // Bırakma mesajı kaybolduysa (yakalama başka pencereye geçti) dock
        // "basılı" sanıp listeyi sonsuza dek ertelemesin.
        if self.dock.is_interacting() && self.press_lost() {
            info!("dock: takılı kalan basma iptal edildi");
            self.dock.cancel_press();
        }
        if self.dock.is_interacting() {
            self.sync_pending = true;
            return;
        }
        self.sync_pending = false;
        let _ = self.dock.sync(&self.gfx, &self.tracker, true);
        self.update_span();
        // Açık önizleme, pencere listesi değiştiyse yenilensin ya da kapansın.
        if self.popup.mode == Mode::Preview {
            let key = self.popup.key.clone();
            match self.dock.entries.iter().position(|e| e.key == key && !e.windows.is_empty()) {
                Some(i) if self.dock.entries[i].windows != self.popup.windows => self.show_preview(i),
                Some(i) => {
                    let _ = self.popup.retitle(&self.gfx, &self.preview_items(i));
                    // Başlık değişince (sekme geçişi) düğmeler başka karta geçebilir.
                    self.media_changed();
                    media::refresh(self.hwnd);
                }
                None => self.popup.hide(),
            }
        }
        self.intellihide_check();
    }

    /// Küçülen/büyüyen pencerenin animasyon hedefi: dock'taki ikonu.
    fn min_rect(&self, w: HWND) -> Option<RECT> {
        if self.dock.suppressed() {
            return None;
        }
        let root = unsafe { GetAncestor(w, GA_ROOTOWNER) };
        let i = self.dock.entries.iter().position(|e| e.windows.iter().any(|&h| h == w || h == root))?;
        Some(self.dock.tray_button(i).0)
    }

    /// Küçülen pencere dock'taki simgesine uçar, açılan pencere simgeden çıkar.
    /// Dock gizliyken (otomatik gizleme, tam ekran) uçacak yer olmadığından
    /// Windows'un kendi animasyonu kalır.
    fn fly(&self, w: HWND, minimizing: bool) {
        if self.dock.slid_away || !fly::enabled() {
            return;
        }
        if let Some(icon) = self.min_rect(w) {
            fly::start(w, icon, minimizing);
        }
    }

    /// Dock görünürken küçülme/açılma animasyonunu yalnızca uçuş göstersin:
    /// izlenen pencerelerde Windows'un kendi geçişi kapatılır. Yoksa Windows
    /// da görev çubuğunun yerine doğru ayrı bir animasyon oynatıyor (Windows
    /// 10'da görev çubuğu gizliyken bile). Dock gizliyken uçuş olmadığından
    /// Windows'unki geri açılır. Değişiklik yoksa hiçbir şey yapmaz.
    fn sync_native(&mut self) {
        let on = !self.dock.slid_away && !self.dock.suppressed();
        fly::system_anim(on);
        let wins = &self.tracker.windows;
        let same = if on {
            wins.len() == self.native_off.len() && wins.iter().zip(&self.native_off).all(|(w, &r)| w.hwnd.0 as isize == r)
        } else {
            self.native_off.is_empty()
        };
        if same {
            return;
        }
        self.native_off = if on { wins.iter().map(|w| w.hwnd.0 as isize).collect() } else { Vec::new() };
        let list: Vec<HWND> = self.native_off.iter().map(|&r| HWND(r as _)).collect();
        fly::sync_native(&list);
    }

    /// Dock şu an kullanılıyor mu: imleç üstünde, menüsü/önizlemesi açık, tıklama sürüyor.
    fn dock_busy(&self) -> bool {
        // mouse_inside bayrakları gizlenen pencerede eski kalabilir; imleç gerçekten bakılır.
        self.dock.menu_open || self.start_open || self.tray_open || self.dock.cursor_over()
    }

    /// Tam ekran (kenarlıksız oyun/video) sürerken dock'u gizle; kullanılıyorsa ertele.
    fn hide_for_fullscreen(&mut self) {
        if !self.fullscreen {
            return;
        }
        if self.dock_busy() {
            unsafe {
                SetTimer(self.hwnd, TIMER_FS_HIDE, FS_HIDE_RECHECK_MS, None);
            }
            return;
        }
        self.popup.hide();
        self.dock.set_suppressed(true);
    }

    /// Tam ekrandan çıkıştan hemen sonra (FS_RESUME_MS): dock'u geri getir, kancaları aç,
    /// ekran değiştiyse yeniden kur, canlı sahneyi sürdür.
    fn wake_from_fullscreen(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_FS_RESUME);
            let _ = KillTimer(self.hwnd, TIMER_FS_HIDE);
        }
        if !self.fullscreen {
            return;
        }
        info!("tam ekran bitti: dock uyanıyor");
        self.fullscreen = false;
        input::set_fullscreen(false);
        self.watch_locations();
        // Tam ekranda kaçan pencere değişiklikleri alınsın (örtüşme denetimi de buna bakar).
        self.refresh_windows();
        if self.dock.behavior() == DockBehavior::Intellihide && !self.dock.mouse_inside && self.dock.overlapped(&self.tracker) {
            // Tam ekrandan büyütülmüş pencereye dönüş: dock bir an belirip kaybolmasın.
            self.dock.park();
        }
        self.dock.set_suppressed(false);
        // Oyun pencere sırasını değiştirmiş olabilir: dock yeniden en üste.
        self.dock.reassert();
        if self.display_dirty {
            unsafe {
                SetTimer(self.hwnd, TIMER_DISPLAY, DISPLAY_SETTLE_MS, None);
            }
        }
        self.intellihide_check();
    }

    /// Elde kar topu var: dock gizlenmesin.
    fn snow_held(&self) -> bool {
        self.live.as_ref().is_some_and(|l| l.snow_held())
    }

    /// `mouse_inside` WM_MOUSELEAVE ile söner; o mesaj kaybolursa (modal menü,
    /// fare yakalama, pencere gizlenip açılması) bayrak açık kalır ve dock bir
    /// daha gizlenmez. İmleç gerçekte dışarıdaysa bayrağı ve hover'ı söndür.
    fn clear_stale_inside(&mut self) {
        let trace = std::env::var_os("CARLUI_TRACE").is_some();
        if self.dock.mouse_inside && !self.dock.is_interacting() && !self.dock.cursor_in_region() {
            if trace {
                info!("dock: eski kalmış mouse_inside temizlendi");
            }
            self.dock.mouse_leave();
            self.update_hover();
        }
        if self.popup.mouse_inside && !dock::cursor_in_window(self.popup.hwnd) {
            if trace {
                info!("önizleme: eski kalmış mouse_inside temizlendi");
            }
            self.popup.mouse_leave();
        }
        if let Some(b) = self.battery.as_mut().filter(|b| b.mouse_inside && !dock::cursor_in_window(b.hwnd)) {
            if trace {
                info!("pil: eski kalmış mouse_inside temizlendi");
            }
            b.leave();
        }
    }

    fn intellihide_check(&mut self) {
        self.clear_stale_inside();
        // Tray paneli açıkken dock yerinde kalır (panel dock'a bağlı açılır).
        if self.dock.behavior() != DockBehavior::Intellihide || self.dock.mouse_inside || self.dock.menu_open || self.tray_open || self.start_open || self.snow_held() {
            return;
        }
        let covered = self.dock.overlapped(&self.tracker);
        // Kenardan çağrılmış dock, imleç ona doğru giderken gizlenmesin: tarayıcı
        // başlık/konum değiştirdikçe bu denetim sık çalışır, dock gelip giderdi.
        if covered && !self.dock.slid_away && self.dock.cursor_near() {
            self.arm_autohide(500);
            return;
        }
        if covered && !self.popup.mouse_inside {
            self.popup.hide();
        }
        self.dock.slide(covered);
    }

    fn preview_items(&self, i: usize) -> Vec<(HWND, String)> {
        self.dock.entries[i].windows.iter().map(|&h| (h, tracker::title(h))).collect()
    }

    fn show_preview(&mut self, i: usize) {
        let items = self.preview_items(i);
        let e = &self.dock.entries[i];
        let key = e.key.clone();
        let session = media::find(&e.app);
        let anchor = self.dock.anchor(i);
        let _ = self.popup.show_preview(&self.gfx, &key, &items, session, anchor);
        media::refresh(self.hwnd);
    }

    /// Medya oturumları değişti: açık önizleme güncellensin.
    fn media_changed(&mut self) {
        if self.popup.mode != Mode::Preview {
            return;
        }
        let Some(i) = self.dock.entries.iter().position(|e| e.key == self.popup.key) else { return };
        if !self.popup.update_media(media::find(&self.dock.entries[i].app)) {
            self.show_preview(i);
        }
    }

    /// Fare dock üzerinde dolaştıkça etiket/önizleme durumunu günceller.
    fn update_hover(&mut self) {
        let hwnd = self.hwnd;
        match self.dock.hovered() {
            Some(i) => unsafe {
                let _ = KillTimer(hwnd, TIMER_GRACE);
                let e = &self.dock.entries[i];
                let key = e.key.clone();
                if self.popup.key == key && self.popup.mode != Mode::Hidden {
                    return;
                }
                let has_windows = e.kind == Kind::App && !e.windows.is_empty();
                // Önizleme açıkken başka bir uygulamaya geçince bekletmeden onunkini göster.
                if self.popup.mode == Mode::Preview && has_windows {
                    self.show_preview(i);
                    return;
                }
                let _ = KillTimer(hwnd, TIMER_PREVIEW);
                if self.dock.cfg.dock.show_labels {
                    let name = e.name.clone();
                    let anchor = self.dock.anchor(i);
                    let _ = self.popup.show_label(&self.gfx, &key, &name, anchor);
                } else {
                    self.popup.hide();
                    self.popup.key = key;
                }
                if has_windows && self.dock.cfg.dock.show_previews {
                    SetTimer(hwnd, TIMER_PREVIEW, 450, None);
                    // Önizleme açılana dek oturum listesi hazır olsun.
                    media::refresh(hwnd);
                }
            },
            None => unsafe {
                let _ = KillTimer(hwnd, TIMER_PREVIEW);
                if self.popup.mode != Mode::Hidden {
                    SetTimer(hwnd, TIMER_GRACE, 200, None);
                }
            },
        }
    }

    fn arm_autohide(&self, ms: u32) {
        if self.dock.behavior() != DockBehavior::AlwaysVisible {
            unsafe {
                SetTimer(self.hwnd, dock::TIMER_AUTOHIDE, ms, None);
            }
        }
    }

    fn autohide_tick(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, dock::TIMER_AUTOHIDE);
        }
        self.clear_stale_inside();
        if self.dock.mouse_inside || self.popup.mouse_inside || self.battery.as_ref().is_some_and(|b| b.mouse_inside) || self.dock.menu_open || self.tray_open || self.start_open || self.snow_held() {
            return;
        }
        if cfg!(debug_assertions) || std::env::var_os("CARLUI_TRACE").is_some() {
            info!("otomatik gizleme zamanlayıcısı (dock_in={}, pop_in={})", self.dock.mouse_inside, self.popup.mouse_inside);
        }
        match self.dock.behavior() {
            DockBehavior::AutoHide if self.dock.cursor_near() => self.arm_autohide(500),
            DockBehavior::AutoHide => {
                self.popup.hide();
                self.dock.slide(true);
            }
            DockBehavior::Intellihide => self.intellihide_check(),
            DockBehavior::AlwaysVisible => {}
        }
    }

    /// Ekran değişimi duruldu: dock'u aynı ayarlarla yeniden kur (tam ekran
    /// sürüyorsa bitene kadar bekle).
    fn display_settled(&mut self) {
        if !self.display_dirty || self.fullscreen {
            return;
        }
        self.display_dirty = false;
        // Monitör takıldıysa onun dock'u da gelsin (çalışanlar kendiliğinden çıkar).
        screens::spawn(self.dock.cfg.dock.other_screens);
        let mut cfg = self.dock.cfg.clone();
        cfg.dock.icon_size += 0.0001; // eşitlik kontrolünü atlat
        self.apply_config(cfg);
        let mut c = self.dock.cfg.clone();
        c.dock.icon_size = config::load().dock.icon_size;
        self.dock.cfg = c;
    }

    /// Pil sekmesini ayara göre kurar ya da kaldırır (ek ekran / kum havuzu dock'unda yok).
    fn sync_battery(&mut self) {
        let want = self.dock.cfg.dock.battery_tab && screens::child().is_none() && !sandbox::on();
        if want != self.battery.is_some() {
            self.battery = None;
            if want {
                self.make_battery();
            }
        }
        if let Some(b) = self.battery.as_mut() {
            b.set_hidden(self.dock.cfg.dock.battery_hidden.clone());
        }
    }

    fn make_battery(&mut self) {
        let tab = create_window(w!("CarlUI.DockBattery"), Some(wndproc::battery_proc), w!("CarlUI Battery"))
            .and_then(|h| battery::BatteryTab::new(&self.gfx, h, &self.dock.theme, self.dock.scale()));
        match tab {
            Ok(t) => self.battery = Some(t),
            Err(e) => carlui_core::warn!("pil sekmesi kurulamadı: {e}"),
        }
    }

    /// Canlı dock'u ayara göre (yeniden) kurar; kapalıysa tüm kaynaklarını bırakır.
    fn rebuild_live(&mut self) {
        let cfg = &self.dock.cfg.dock.live;
        if self.live.as_ref().is_some_and(|l| l.config() == cfg) {
            return;
        }
        self.live = None;
        self.live = live::Live::new(cfg, &self.gfx, &self.dock, self.fullscreen, self.tracker.windows.len());
    }
}

fn create_window(class: PCWSTR, proc: WNDPROC, title: PCWSTR) -> Result<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: proc,
            hInstance: instance.into(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
            class,
            title,
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            instance,
            None,
        )?;
        let on = BOOL(1);
        let size = std::mem::size_of::<BOOL>() as u32;
        // Host backdrop brush'ın masaüstünü örnekleyebilmesi için gerekli (Win10 dahil).
        carlui_ui::glass::enable_backdrop(hwnd);
        // Aero Peek / Win+Tab önizlemelerinde görünmesin.
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_EXCLUDED_FROM_PEEK, &on as *const _ as *const _, size);
        Ok(hwnd)
    }
}

/// İlk açılışta Windows görev çubuğundaki sabitlenmişleri aynı sırayla içeri aktar.
fn first_run_import(cfg: &mut Config) {
    if cfg.dock.imported_taskbar_pins {
        return;
    }
    let pins = apps::import_taskbar_pins();
    info!("görev çubuğundan {} sabitlenmiş uygulama içeri aktarıldı", pins.len());
    if cfg.dock.pinned.is_empty() {
        cfg.dock.pinned = pins.into_iter().filter(|p| !p.path.to_lowercase().ends_with("explorer.exe")).collect();
    }
    cfg.dock.imported_taskbar_pins = true;
    let pinned = cfg.dock.pinned.clone();
    config::update(|c| {
        c.dock.pinned = pinned;
        c.dock.imported_taskbar_pins = true;
    });
}

fn main() -> Result<()> {
    // Yönetici yardımcısı ve görevi (bkz. admin_keys): dock'un kendisi açılmaz.
    match std::env::args().nth(1).as_deref() {
        Some("--admin-keys") => {
            admin_keys::run();
            return Ok(());
        }
        Some("--admin-keys-install") => {
            log::init("dock-admin");
            std::process::exit(if admin_keys::task::install() { 0 } else { 4 });
        }
        Some("--admin-keys-uninstall") => {
            log::init("dock-admin");
            std::process::exit(if admin_keys::task::uninstall() { 0 } else { 4 });
        }
        _ => {}
    }
    let sandboxed = sandbox::on();
    log::init(if sandboxed { "dock-sandbox" } else { "dock" });
    let began = std::time::Instant::now();
    unsafe {
        let child = if sandboxed { None } else { screens::child() };
        let _mutex = CreateMutexW(None, true, &screens::mutex_name())?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            info!("dock zaten çalışıyor");
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        // Composition, bu thread'de bir DispatcherQueue ister.
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        })?;
        menu::enable_dark_menus();

        let mut cfg = config::load();
        sandbox::tweak(&mut cfg);
        carlui_ui::tone::follow(&cfg.theme);
        if sandboxed {
            if screens::monitor().is_none() {
                info!("kum havuzu: ek monitör yok, açılmıyor");
                return Ok(());
            }
            info!("kum havuzu dock'u açılıyor (canlı: {:?} / {:?})", cfg.dock.live.pet, cfg.dock.live.scene);
        } else if let Some(n) = child {
            if !cfg.dock.other_screens || screens::monitor().is_none() {
                info!("ek ekran dock'u ({}) gerekmiyor", n + 1);
                return Ok(());
            }
            info!("ek ekran dock'u ({}) açılıyor", n + 1);
        } else {
            first_run_import(&mut cfg);
        }

        // Ek ekran dock'u ayrı sınıf adı kullanır: Win menüsü ve diğer
        // modüller ana dock'u sınıf adıyla bulur.
        let (class, popup_class) = if sandboxed {
            (w!("CarlUI.DockSandbox"), w!("CarlUI.DockSandboxPopup"))
        } else if child.is_some() { (w!("CarlUI.Dock2"), w!("CarlUI.Dock2Popup")) } else { (w!("CarlUI.Dock"), w!("CarlUI.DockPopup")) };
        let hwnd = create_window(class, Some(wndproc::dock_proc), w!("CarlUI Dock"))?;
        let popup_hwnd = create_window(popup_class, Some(wndproc::popup_proc), w!("CarlUI Dock Popup"))?;
        let hwnd_raw = hwnd.0 as isize;
        // Ek ekran dock'u hep yazılımsal çizer: her kopya ekran kartı sürücüsü için
        // ~45 MB ayırmasın.
        let extra = child.is_some();
        // Windows'un küçülme animasyonunu yalnızca ana dock aç/kapatır.
        if !extra && !sandboxed {
            fly::manage_system_anim();
        }
        carlui_ui::gfx::set_software(cfg.general.low_memory || extra);
        let gfx = Gfx::new()?;
        let target = gfx.comp.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, true)?;
        let mut tracker = Tracker::new(hwnd);
        tracker.set_monitor(screens::filter(cfg.dock.other_screens));
        let dock = Dock::new(&gfx, hwnd, &target, &cfg, &tracker, screens::rect())?;
        let popup = Popup::new(&gfx, popup_hwnd, &dock.theme, dock.scale())?;
        // Yönetici penceresinin üstünde kancanın göremediği Win basışları için.
        if child.is_none() && !sandboxed {
            start_guard::start();
        }

        let inbox: Arc<Mutex<VecDeque<Event>>> = Arc::default();
        let inbox_bus = inbox.clone();
        let bus_name = child.map(|n| format!("dock2-{n}")).unwrap_or_else(|| "dock".into());
        let bus = (!sandboxed).then(|| {
            BusClient::connect(&bus_name, move |ev| {
                if let Ok(mut q) = inbox_bus.lock() {
                    q.push_back(ev);
                }
                let _ = PostMessageW(HWND(hwnd_raw as _), WM_APP_BUS, WPARAM(0), LPARAM(0));
            })
        });

        let pending_cfg: Arc<Mutex<Option<Config>>> = Arc::default();
        let pending = pending_cfg.clone();
        config::watch(move |mut c| {
            sandbox::tweak(&mut c);
            carlui_ui::tone::restart_on_change(&c.theme);
            carlui_ui::gfx::restart_on_change(c.general.low_memory || extra);
            if let Ok(mut p) = pending.lock() {
                *p = Some(c);
            }
            let _ = PostMessageW(HWND(hwnd_raw as _), WM_APP_CONFIG, WPARAM(0), LPARAM(0));
        });

        APP.with(|a| {
            *a.borrow_mut() = Some(App {
                gfx,
                target,
                hwnd,
                dock,
                popup,
                radial: None,
                tracker,
                input: None,
                bus,
                inbox,
                pending_cfg,
                fullscreen: false,
                sync_pending: false,
                tray_open: false,
                start_open: false,
                display_dirty: false,
                live: None,
                battery: None,
                native_off: Vec::new(),
            })
        });
        with_app(|a| {
            a.start_input();
            a.arm_autohide(1500);
        });
        // Dock önce görünür; canlı dock, pil sekmesi ve çark arkasından kurulur.
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        info!("dock göründü ({} ms)", began.elapsed().as_millis());
        with_app(|a| {
            if child.is_none() && !sandboxed {
                a.radial = radial::Radial::new(&a.gfx, &a.dock.theme).map_err(|e| carlui_core::warn!("çark dock kurulamadı: {e}")).ok();
            }
            a.rebuild_live();
            a.sync_battery();
        });
        info!("dock hazır ({} ms)", began.elapsed().as_millis());
        screens::spawn(cfg.dock.other_screens);
        if sandbox::cycle() {
            SetTimer(hwnd, sandbox::TIMER_CYCLE, sandbox::CYCLE_MS, None);
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        APP.with(|a| a.borrow_mut().take());
        fly::restore_native();
        info!("dock kapandı");
    }
    Ok(())
}
