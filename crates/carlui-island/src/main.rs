//! Ada modülü (`carlui-island.exe`): ekranın üst ortasındaki sabit cam hap.
//!
//! - Normalde saati gösterir; tıklayınca birkaç saniye tarih de görünür.
//! - Bildirim gelince aşağı genişleyip bildirimi gösterir, süre dolunca kendi
//!   küçülür. Tıklanırsa bildirimin geldiği uygulamayı açar.
//! - Bir şey çalarken kapak + zıplayan çubuklar görünür; tıklayınca medya
//!   paneli açılır: ilerleme çubuğu (sarılabilir), önceki/oynat/sonraki ve
//!   yalnızca o uygulamanın sesi. Komutlar şarkıyı çalan uygulamaya gider.
//! - Tam ekran uygulama/oyun açıkken tamamen gizlenir, bildirim göstermez.
//!
//! Boştayken hiçbir şey yoklanmaz: saat dakikada bir, medya ve bildirimler
//! olayla güncellenir; animasyonlar compositor'de çalışır.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
extern crate carlui_core;

mod appfill;
mod activate;
mod alerts;
mod audio;
mod banners;
mod clipper;
mod clipgame;
mod bridge;
mod clipping;
mod dlman;
mod listening;
mod offering;
mod offer_gear;
mod offer_fold;
mod pairing;
mod downloads;
mod editor;
mod epic;
mod gamescreen;
mod hubbing;
mod island;
mod launcher;
mod media;
mod mediakeys;
mod meter;
mod netwatch;
mod notify;
mod pet_signal;
mod searching;
mod sensorwatch;
mod shots;
mod lyrics;
mod spotify_ui;
mod volstore;
mod steam;
mod timing;
mod update;
mod viewer;
mod bus_events;
mod clicks;
mod wndproc;

use carlui_core::{
    bus::{BusClient, Event},
    config::{self, ClockMode, Config, NotifySound},
    info, log, paths,
    theme::Theme,
};
use carlui_ui::gfx::Gfx;
use carlui_core::win::WM_CARLUI_SEARCH;
use island::{Hit, Island, Model, Osd, View};
use launcher::{IconPx, Key, Launcher, Outcome};
use media::{Cmd, Snap};
use notify::Note;
use std::{
    cell::RefCell,
    collections::VecDeque,
    sync::{
        atomic::{AtomicI32, AtomicIsize, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        Media::Audio::ISimpleAudioVolume,
        System::{
            LibraryLoader::GetModuleHandleW,
            Threading::CreateMutexW,
            WinRT::*,
        },
        UI::{
            Accessibility::*,
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            WindowsAndMessaging::*,
        },
    },
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_APP_BUS: u32 = WM_APP + 1;
const WM_APP_MEDIA: u32 = WM_APP + 2;
pub(crate) const WM_APP_NOTE: u32 = WM_APP + 3;
const WM_APP_VOLUME: u32 = WM_APP + 13;
/// Ses ölçerin bas/orta/tiz seviyeleri (bkz. `meter`).
const WM_APP_EQ: u32 = WM_APP + 14;
/// Şarkı sözleri geldi (bkz. `lyrics`).
const WM_APP_LYRICS: u32 = WM_APP + 15;
/// Şarkı ve ses göstergesinin ekranda kaldığı süre.
const OSD_MS: u32 = 2500;
const TIMER_OSD: usize = 19;
/// Başka monitörde gösterilen gösterge bitti: ada kendi monitörüne döner.
const TIMER_HOME: usize = 22;
const WM_APP_CONFIG: u32 = WM_APP + 4;
const WM_APP_FG: u32 = WM_APP + 5;
const WM_APP_PEEK: u32 = WM_APP + 6;
const WM_APP_SPOT_WAKE: u32 = WM_APP + 7;
const WM_APP_ICONS: u32 = WM_APP + 8;

const HOTKEY_SEARCH: i32 = 1;

const TIMER_CLOCK: usize = 1;
const TIMER_NOTE: usize = 2;
const TIMER_COLLAPSE: usize = 3;
const TIMER_DATE: usize = 4;
const TIMER_TICK: usize = 5;
const TIMER_FG: usize = 6;
const TIMER_PAUSED: usize = 7;
const TIMER_PEEK: usize = 8;
/// Oyundan çıkınca ada yerine oturduktan sonra kaçan bildirimleri göster.
const TIMER_MISSED: usize = 14;
/// Tam ekrandan çıkınca ada bu kadar bekleyip uyanır (alt-tab ile oyuna
/// geri dönülürse hiç uyanmadan susmaya devam eder).
const TIMER_RESUME: usize = 24;
const RESUME_MS: u32 = 5000;
/// Oyunda en fazla bu kadar bildirim saklanır (en yeniler).
const MISSED_MAX: usize = 20;

/// Duraklatılan şarkı bu kadar süre adada kalır.
const PAUSED_GRACE: Duration = Duration::from_secs(60);

static HWND_ISLAND: AtomicIsize = AtomicIsize::new(0);
static PEEK_TOP: AtomicI32 = AtomicI32::new(0);
static PEEK_L: AtomicI32 = AtomicI32::new(0);
static PEEK_R: AtomicI32 = AtomicI32::new(0);

struct App {
    gfx: Gfx,
    island: Island,
    bus: BusClient,
    inbox: Arc<Mutex<VecDeque<Event>>>,
    cfg: Config,
    cfg_slot: Arc<Mutex<Option<Config>>>,
    media_slot: Arc<Mutex<Option<Snap>>>,
    media: Option<Snap>,
    paused_since: Option<Instant>,
    /// Ekrandaki kısa gösterge ve son görülen şarkı (başlık + sanatçı).
    osd: Option<Osd>,
    last_track: String,
    notes_in: Arc<Mutex<VecDeque<Note>>>,
    pending: VecDeque<Note>,
    note: Option<Note>,
    /// Ekran görüntüsü bildirimine tıklandı: düğmeler açık.
    note_open: bool,
    /// Son gösterilen bildirimler (tray balonu + aynı bildirimin Windows kopyası tekrar görünmesin).
    recent: VecDeque<(String, Instant)>,
    /// Dock'taki hayvana son bildirilen çalma durumu (bkz. `pet_signal`).
    pet_music: Option<bool>,
    /// Dock'a son bildirilen karıştır/döngü durumu (bkz. `publish_extras`).
    extras_sent: Option<serde_json::Value>,
    /// Rahatsız etme (tepsiden): bildirim kartı çıkmaz, merkeze düşer.
    dnd: bool,
    /// Dock'a ve tepsiye son bildirilen kapak rengi (bkz. `publish_tint`).
    tint_sent: Option<serde_json::Value>,
    /// Soloist için sistem medya oturumu (kulaklık tuşları).
    smtc: Option<mediakeys::Smtc>,
    expanded: bool,
    /// Haptaki indirme simgesine basıldı: indirme paneli açık.
    dl_open: bool,
    /// Yanıtsız kalan indirme kartı haptaki simgeye indi (bkz. `offer_fold`).
    offer_folded: bool,
    date: bool,
    fullscreen: bool,
    desktop_fg: bool,
    covered: bool,
    peek: bool,
    vols: Vec<ISimpleAudioVolume>,
    vols_app: String,
    /// Sesi bu oturumda geri yüklenen uygulamalar (her biri bir kez).
    vol_restored: std::collections::HashSet<String>,
    dragging: Hit,
    pressed: Hit,
    /// Medya kartında basılı tutup kaydırma: basılan nokta (kaynak değiştirir).
    swipe: Option<(i32, i32)>,
    /// Son çizilen (kaynak sayısı, sırası): değişince kart yerinde güncellenmez, yeniden kurulur.
    sources_seen: (usize, usize),
    mon: RECT,
    fg_hooks: Vec<HWINEVENTHOOK>,
    loc_hook: HWINEVENTHOOK,
    loc_pid: u32,
    peek_hook: HHOOK,
    spot: Launcher,
    icons_in: Arc<Mutex<Vec<IconPx>>>,
    hotkey_on: bool,
    last_mouse: (i32, i32),
    clip: clipper::Clipper,
    /// Pano paneli: farenin yanında açılan ayrı cam pencere (adayla aynı çizici).
    pop: Island,
    clip_tx: std::sync::mpsc::Sender<()>,
    clip_hotkey_on: bool,
    /// Düzenleme kartı genişlerken: düzenleyicinin açılacağı kayıt.
    edit_id: Option<String>,
    /// Panodaki resmi ekranda büyüten şeffaf katman.
    viewer: viewer::Viewer,
    /// Tam ekran oyun var: kısayollar kayıtsız (ada gizleme ayarından bağımsız).
    game: bool,
    /// Özel (exclusive) tam ekran D3D: üstüne pencere çizilemez.
    exclusive: bool,
    /// Özel tam ekran oyunun monitörü (aygıt adı); boşsa bilinmiyor.
    game_monitor: String,
    /// Oyundayken gelen bildirimler; oyundan çıkınca gösterilir.
    missed: VecDeque<Note>,
    /// Üstüne gelince açılan hâl ve saklanan bildirimler.
    hub: hubbing::Hub,
    shots: shots::Shots,
    /// Hatırlatma, alarm ve sayaçlar (bkz. `timing`).
    clock: timing::Clock,
    /// Sayaç kartı açık.
    timer_open: bool,
    /// Tarayıcı eklentisinden gelen, karar bekleyen indirmeler (bkz. `offering`).
    offers: VecDeque<bridge::Offer>,
    /// Kartta gösterilen kayıt yeri (İndirilenler).
    offer_folder: String,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

fn xy(lp: LPARAM) -> (i32, i32) {
    ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32)
}

fn cursor() -> POINT {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    p
}

fn pick_monitor(cfg: &Config) -> RECT {
    let all = carlui_core::win::monitors();
    let n = cfg.general.top_monitor as usize;
    let m = if n == 0 { all.iter().find(|m| m.primary) } else { all.get(n) }.or(all.first());
    m.map(|m| m.rect).unwrap_or(RECT { left: 0, top: 0, right: 1920, bottom: 1080 })
}

unsafe extern "system" fn peek_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && wp.0 as u32 == WM_MOUSEMOVE {
        let pt = (*(lp.0 as *const MSLLHOOKSTRUCT)).pt;
        if pt.y <= PEEK_TOP.load(Ordering::Relaxed) + 1 && pt.x >= PEEK_L.load(Ordering::Relaxed) && pt.x <= PEEK_R.load(Ordering::Relaxed) {
            let _ = PostMessageW(HWND(HWND_ISLAND.load(Ordering::Relaxed) as _), WM_APP_PEEK, WPARAM(0), LPARAM(0));
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

unsafe extern "system" fn win_event(_: HWINEVENTHOOK, event: u32, hwnd: HWND, id_object: i32, _: i32, _: u32, _: u32) {
    if event == EVENT_OBJECT_LOCATIONCHANGE && (id_object != OBJID_WINDOW.0 || hwnd != GetForegroundWindow()) {
        return;
    }
    let _ = PostMessageW(HWND(HWND_ISLAND.load(Ordering::Relaxed) as _), WM_APP_FG, WPARAM(0), LPARAM(0));
}

/// Yeni bir şarkı çalmaya başladı mı? Başlıksız ara durumlar ve ilk görülen şarkı sayılmaz.
fn new_track(last: &mut String, title: &str, artist: &str, playing: bool) -> bool {
    if title.trim().is_empty() {
        return false;
    }
    let key = format!("{title}\n{artist}");
    if *last == key {
        return false;
    }
    let first = last.is_empty();
    *last = key;
    playing && !first
}

impl App {
    fn media_active(&self) -> bool {
        self.cfg.notify.media_bar
            && self.media.as_ref().is_some_and(|m| m.playing || self.paused_since.map(|t| t.elapsed() < PAUSED_GRACE).unwrap_or(true))
    }

    fn desired(&self) -> View {
        if self.spot.open {
            return View::Search;
        }
        if self.alarm_visible() {
            return View::Alarm;
        }
        if self.fullscreen {
            return if self.osd.is_some() { View::Osd } else { View::Hidden };
        }
        if !self.offers.is_empty() && !self.offer_folded {
            return View::Offer;
        }
        if self.note.is_some() {
            return View::Note;
        }
        if self.dl_open && dlman::pill(&self.cfg.download).is_some() {
            return View::Download;
        }
        if self.timer_open && self.clock.any() {
            return View::Timer;
        }
        if self.hub.level > 0 {
            return View::Hub;
        }
        let media = self.media_active();
        if self.expanded && media {
            return View::MediaFull;
        }
        if self.osd.is_some() {
            return View::Osd;
        }
        if self.date {
            return View::Date;
        }
        if media {
            return View::Media;
        }
        match self.cfg.clock.mode {
            _ if self.clock.any() || self.offer_waiting() || dlman::pill(&self.cfg.download).is_some() => View::Clock,
            ClockMode::Always => View::Clock,
            // Masaüstünde gizliyken fare üst kenara gidince saat görünür.
            _ if self.peek => View::Clock,
            ClockMode::WhenAppActive if self.desktop_fg => View::Hidden,
            ClockMode::WhenAppActive => View::Clock,
            ClockMode::Never => View::Hidden,
        }
    }

    fn refresh_vols(&mut self) {
        let app = self.media.as_ref().map(|m| m.app.clone()).unwrap_or_default();
        if app != self.vols_app || self.vols.is_empty() {
            self.vols = audio::app_volumes(&app);
            self.vols_app = app;
        }
    }

    /// Paneldeki ses çubuğunun değeri: Spotify'da Spotify'ın kendi sesi,
    /// diğerlerinde Windows'taki uygulama sesi. Ses karıştırıcısından yapılan
    /// değişiklikler de burada görülüp kaydedilir.
    fn panel_volume(&self) -> Option<f32> {
        let m = self.media.as_ref()?;
        if let Some(p) = m.extras.and_then(|x| x.volume) {
            return Some(p as f32 / 100.0);
        }
        let v = audio::get(&self.vols)?;
        if self.dragging != Hit::Volume {
            volstore::save(&m.app, v);
        }
        Some(v)
    }

    /// Bir uygulama bu oturumda ilk kez kartta görününce sesi kaydedilenden
    /// farklıysa geri yüklenir (Spotify hariç: kendi sesini kendisi hatırlar).
    fn restore_volume(&mut self, app: &str) {
        let k = volstore::key(app);
        if k == "spotify" || app.is_empty() || self.vol_restored.contains(&k) {
            return;
        }
        let Some(v) = volstore::get(app) else {
            self.vol_restored.insert(k);
            return;
        };
        let vols = audio::app_volumes(app);
        // Ses oturumu henüz açılmadıysa sonraki güncellemede yeniden denenir.
        if vols.is_empty() {
            return;
        }
        self.vol_restored.insert(k);
        if audio::get(&vols).is_some_and(|cur| (cur - v).abs() > 0.005) {
            audio::set(&vols, v);
            carlui_core::info!("{app} sesi kaydedilen değere getirildi: %{}", (v * 100.0).round());
        }
    }

    /// Medya panelindeki şarkı sözleri: ayar açıksa ve Spotify/Soloist/Apple Music çalıyorsa.
    /// (Tarayıcıdaki video başlıkları şarkı adı olmadığı için orada aranmaz.)
    /// Henüz alınmadıysa arka planda istenir; gelince `WM_APP_LYRICS` ile panel yenilenir.
    fn panel_lyrics(&self) -> Option<std::sync::Arc<lyrics::Lyrics>> {
        if !self.cfg.island.lyrics {
            return None;
        }
        let m = self.media.as_ref().filter(|m| media::is_spotify(&m.app) || media::is_apple_music(&m.app) || m.app == media::SOLOIST_APP)?;
        lyrics::ensure(&m.title, &m.artist, m.end, self.island.hwnd, WM_APP_LYRICS);
        lyrics::get(&m.title, &m.artist)
    }

    /// Görünümü duruma göre ayarlar. `rebuild`: görünüm aynı kalsa da içeriği yenile.
    fn refresh(&mut self, rebuild: bool) {
        let view = self.desired();
        let media_on = self.media_active();
        let media_panel = view == View::MediaFull || (view == View::Hub && media_on);
        if media_panel {
            self.refresh_vols();
        }
        // Şarkı/video çalarken ada kapağın rengini alır (ayarla kapatılabilir).
        let art = (self.cfg.island.media_tint && self.media_active() && matches!(view, View::Media | View::MediaFull | View::Search | View::Clip | View::Osd))
            .then(|| self.media.as_ref().and_then(|m| m.art.as_ref()))
            .flatten();
        let rebuild = self.island.set_mood(&self.gfx, art) || rebuild;
        self.publish_tint();
        let model = Model {
            media: self.media.as_ref(),
            note: self.note.as_ref(),
            note_open: self.note_open,
            osd: self.osd,
            app_volume: if media_panel { self.panel_volume() } else { None },
            // Küçük adada da tek satır (ayar açıksa).
            lyrics: if media_panel || (view == View::Media && self.cfg.island.lyric_line) { self.panel_lyrics() } else { None },
            spot: (view == View::Search).then(|| self.spot.view()),
            clip: None,
            hub: if view == View::Hub { Some(self.hub.view(media_on)) } else { None },
            badge: self.hub.notes.len(),
            badge_apps: island::badge_apps(&self.hub.notes),
            timer: self.clock.pill(),
            timers: self.clock.rows(),
            alarm: self.clock.alarm(),
            dl: matches!(view, View::Clock | View::Media | View::Download).then(|| self.dl_mini()).flatten(),
            offer: self.offers.front().filter(|_| view == View::Offer).map(|o| island::OfferView {
                name: &o.name,
                size: o.size,
                host: &o.host,
                folder: &self.offer_folder,
                more: self.offers.len() - 1,
                id: o.job,
                conns: self.cfg.download.connections,
            }),
        };
        if view != self.island.view {
            if let Err(e) = self.island.set_view(&self.gfx, view, &model, true) {
                carlui_core::error!("ada görünümü kurulamadı ({view:?}): {e}");
            }
        } else if rebuild && view != View::Hidden && self.dragging == Hit::None {
            if let Err(e) = self.island.set_view(&self.gfx, view, &model, false) {
                carlui_core::error!("ada görünümü yenilenemedi ({view:?}): {e}");
            }
        }
        self.island.click_through(self.fullscreen && view == View::Osd);
        let wanted = std::mem::take(&mut self.island.icon_requests);
        if !wanted.is_empty() {
            self.spot.request_icons(wanted);
        }
        let hwnd = self.island.hwnd;
        unsafe {
            if media_panel && self.media.as_ref().is_some_and(|m| m.playing && m.end > 0.0) {
                SetTimer(hwnd, TIMER_TICK, 1000, None);
            } else {
                let _ = KillTimer(hwnd, TIMER_TICK);
            }
        }
        // Maksimize pencere üstündeyse yukarı saklan (ayar açıksa); bildirim ve açık panel her zaman iner.
        let up = self.cfg.island.hide_over_maximized && self.covered && !self.peek && self.note.is_none() && !self.expanded && !matches!(view, View::Hidden | View::Search | View::Clip | View::Hub | View::Osd | View::Alarm | View::Timer);
        self.island.slide(up);
        // Ayara göre gizlenen ada (masaüstünde "Uygulamada" saati) de fareyle çağrılabilir.
        let hidden = !self.fullscreen && (view == View::Hidden || (self.peek && view == View::Clock && self.cfg.clock.mode != ClockMode::Always));
        self.set_peek_hook(up || hidden);
    }

    fn set_peek_hook(&mut self, on: bool) {
        unsafe {
            if on && self.peek_hook.is_invalid() {
                let r = self.island.pill_rect();
                let left = self.mon.left + ((self.mon.right - self.mon.left) - self.island.win_w as i32) / 2;
                PEEK_TOP.store(self.mon.top, Ordering::SeqCst);
                // Gizliyken hap küçüktür: en az ortadaki 300 px'lik şerit tetikler.
                let mid = left + self.island.win_w as i32 / 2;
                PEEK_L.store((left + r.left - 40).min(mid - 150), Ordering::SeqCst);
                PEEK_R.store((left + r.right + 40).max(mid + 150), Ordering::SeqCst);
                self.peek_hook = SetWindowsHookExW(WH_MOUSE_LL, Some(peek_proc), GetModuleHandleW(None).unwrap_or_default(), 0).unwrap_or_default();
            } else if !on && !self.peek_hook.is_invalid() {
                let _ = UnhookWindowsHookEx(self.peek_hook);
                self.peek_hook = HHOOK::default();
            }
        }
    }

    fn show_next_note(&mut self) {
        unsafe {
            let _ = KillTimer(self.island.hwnd, TIMER_NOTE);
        }
        self.note = self.pending.pop_front();
        self.note_open = false;
        if self.note.is_some() {
            self.expanded = false;
            self.date = false;
            unsafe {
                SetTimer(self.island.hwnd, TIMER_NOTE, self.cfg.notify.duration_ms.clamp(1500, 15000), None);
            }
        }
        // Bildirimden bildirime geçerken de içerik yenilensin.
        self.refresh(true);
    }

    /// Oyun bitti: oyundayken gelen bildirimleri göster. Çoksa önce bir özet,
    /// ardından son üçü.
    fn show_missed(&mut self) {
        if self.fullscreen || self.missed.is_empty() {
            return;
        }
        let all: Vec<Note> = self.missed.drain(..).collect();
        if all.len() > 3 {
            let mut apps: Vec<&str> = Vec::new();
            for n in &all {
                if !n.app.is_empty() && !apps.contains(&n.app.as_str()) {
                    apps.push(&n.app);
                }
            }
            let body = apps.iter().take(4).copied().collect::<Vec<_>>().join(", ");
            let summary = Note { app: "CarlUI".into(), aumid: String::new(), title: t!(format!("Oyundayken {} bildirim geldi", all.len()), format!("{} notifications arrived while gaming", all.len())), body, ..Default::default() };
            self.pending.push_back(summary);
        }
        let skip = all.len().saturating_sub(3);
        self.pending.extend(all.into_iter().skip(skip));
        info!("oyun bitti: {} bildirim gösteriliyor", self.pending.len());
        if self.note.is_none() && !self.spot.open && !self.clip.open {
            self.show_next_note();
        }
    }

    fn push_note(&mut self, n: Note) {
        if !self.cfg.notify.enabled || self.cfg.notify.is_blocked(&n.app, &n.aumid) {
            return;
        }
        self.deliver(n, false);
    }

    /// `own`: kullanıcının kendi kurduğu hatırlatma, alarm ya da sayaç. Bildirim
    /// ayarlarıyla susturulmaz, oyundayken her zaman saklanır; sesini çağıran çalar.
    pub(crate) fn deliver(&mut self, n: Note, own: bool) {
        let key = format!("{}|{}", n.title, n.body);
        self.recent.retain(|(_, t)| t.elapsed() < Duration::from_secs(8));
        if !own && self.recent.iter().any(|(k, _)| *k == key) {
            return;
        }
        self.recent.push_back((key, Instant::now()));
        if self.fullscreen {
            // Oyun bölünmesin: sakla, çıkınca göster.
            if own || self.cfg.game.hold_notes {
                info!("bildirim oyun bitince gösterilecek: {} — {}", n.app, n.title);
                self.missed.push_back(n);
                while self.missed.len() > MISSED_MAX {
                    self.missed.pop_front();
                }
            }
            return;
        }
        if self.dnd && !own {
            info!("bildirim sessizce saklandı (rahatsız etme): {}", n.app);
            self.archive(n);
            self.refresh(true);
            return;
        }
        info!("bildirim: {} — {}", n.app, n.title);
        // Dock'taki hayvan adaya baksın: yalnızca olay adı, içerik yok.
        self.bus.send(&pet_signal::note());
        if !own && self.cfg.notify.sound == NotifySound::File {
            timing::play_file(&self.cfg.notify.sound_file);
        }
        self.pending.push_back(n);
        // Arama açıkken bildirimler sıraya girer, kapanınca gösterilir.
        if self.note.is_none() && !self.spot.open && !self.clip.open {
            self.show_next_note();
        }
    }

    fn on_media(&mut self) {
        let mut new = self.media_slot.lock().ok().and_then(|g| g.clone());
        // Spotify sesi sürüklenirken izleyiciden gelen eski değer çubuğu geri atmasın.
        if self.dragging == Hit::Volume {
            if let (Some(nx), Some(ox)) = (new.as_mut().and_then(|n| n.extras.as_mut()), self.media.as_ref().and_then(|o| o.extras)) {
                nx.volume = ox.volume;
            }
        }
        if let Some(app) = new.as_ref().map(|m| m.app.clone()) {
            self.restore_volume(&app);
        }
        // Yalnızca karıştır/döngü değiştiyse (ses aynı) panel yeniden kurulmaz:
        // iki düğme yerinde çizilir, dalga ve çubuklar takılmaz.
        self.publish_extras(new.as_ref());
        if let Some(s) = self.smtc.as_mut() {
            s.sync(new.as_ref());
        }
        // Yalnızca çalıyor/durdu değiştiyse de öyle: oynat simgesi, dalga ve
        // ekolayzır yerinde geçer.
        if let (Some(cur), Some(n)) = (&self.media, &new) {
            // Ses ve kalbin varlığı da aynıysa: kalp gelip gidiyorsa yuvası kurulmalı.
            let vol = |m: &media::Snap| (m.extras.and_then(|x| x.volume), m.extras.is_some_and(|x| x.liked.is_some()));
            let play = cur.playing != n.playing;
            let same = {
                let mut t = n.clone();
                t.playing = cur.playing;
                t.pos = n.position();
                t.at = Some(std::time::Instant::now());
                !cur.differs_besides_extras(&t)
            };
            // Oyunda gizli kart yerinde çizilmez: durum saklanır, uyanınca kurulur.
            let src = media::sources();
            let src_same = std::mem::replace(&mut self.sources_seen, src) == src;
            if same && src_same && vol(cur) == vol(n) && !self.fullscreen {
                let n = n.clone();
                if !play || self.island.set_playing(&self.gfx, &n) {
                    self.media = new;
                    if let Some(x) = n.extras {
                        self.island.redraw_extras(&self.gfx, x);
                    }
                    return;
                }
            }
        }
        let was_playing = self.media.as_ref().is_some_and(|m| m.playing);
        match &new {
            Some(m) if m.playing => self.paused_since = None,
            Some(_) if was_playing || self.paused_since.is_none() => {
                self.paused_since = Some(Instant::now());
                unsafe {
                    SetTimer(self.island.hwnd, TIMER_PAUSED, PAUSED_GRACE.as_millis() as u32 + 200, None);
                }
            }
            _ => {}
        }
        if new.is_none() {
            self.expanded = false;
        }
        let changed = new.as_ref().is_some_and(|m| new_track(&mut self.last_track, &m.title, &m.artist, m.playing));
        // Dock'taki hayvan müzikte dans etsin: yalnızca çalıyor/durdu, değişince.
        if let Some(ev) = pet_signal::music(&mut self.pet_music, new.as_ref().is_some_and(|m| m.playing)) {
            self.bus.send(&ev);
        }
        // Oyunda ekolayzır ölçülmez; uyanınca `wake_from_fullscreen` yeniden ister.
        meter::want(new.as_ref().filter(|m| m.playing && !self.fullscreen).map(|m| m.app.clone()));
        self.media = new;
        if changed && self.cfg.notify.media_bar {
            self.show_osd(Osd::Track);
        } else {
            self.refresh(true);
        }
    }

    /// Kısa göstergeyi açar; tam ekranda da görünür (ayar kapalı değilse).
    fn show_osd(&mut self, osd: Osd) {
        if (self.fullscreen || self.exclusive) && !self.cfg.game.show_osd {
            return;
        }
        // Özel tam ekran oyunun monitöründe beliren her pencere oyunu düşürür:
        // gösterge oyunun olmadığı monitörde çıkar (tek monitörde hiç çıkmaz).
        if self.exclusive {
            let Some(rect) = gamescreen::osd_monitor(&self.cfg, &self.game_monitor) else { return };
            if rect != self.mon {
                self.move_to(rect);
            }
        }
        self.osd = Some(osd);
        unsafe {
            SetTimer(self.island.hwnd, TIMER_OSD, OSD_MS, None);
            if self.fullscreen {
                let _ = SetWindowPos(self.island.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        self.refresh(true);
    }

    fn check_foreground(&mut self) {
        unsafe {
            let fg = GetForegroundWindow();
            let class = carlui_core::win::class_name(fg);
            let desktop = fg.is_invalid() || matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd");
            let mut covered = false;
            if !desktop && !fg.is_invalid() && IsZoomed(fg).as_bool() {
                let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONULL);
                let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                covered = GetMonitorInfoW(mon, &mut info).as_bool() && info.rcMonitor == self.mon;
            }
            // Maksimize takibi için yalnızca öndeki uygulamanın konum olaylarını dinle.
            if self.cfg.island.hide_over_maximized {
                let mut pid = 0;
                GetWindowThreadProcessId(fg, Some(&mut pid));
                if pid != self.loc_pid {
                    if !self.loc_hook.is_invalid() {
                        let _ = UnhookWinEvent(self.loc_hook);
                    }
                    self.loc_hook = SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(win_event), pid, 0, WINEVENT_OUTOFCONTEXT);
                    self.loc_pid = pid;
                }
            } else if !self.loc_hook.is_invalid() {
                let _ = UnhookWinEvent(self.loc_hook);
                self.loc_hook = HWINEVENTHOOK::default();
                self.loc_pid = 0;
            }
            if desktop != self.desktop_fg || covered != self.covered {
                self.desktop_fg = desktop;
                self.covered = covered;
                self.refresh(false);
            }
        }
    }

    /// Tam ekran bu monitörde başladı: ada gizlenir ve arkada hiçbir şey
    /// dönmez (söz yoklaması, süre sayacı, ekolayzır ölçümü, kare efektleri).
    fn sleep_for_fullscreen(&mut self) {
        let hwnd = self.island.hwnd;
        unsafe {
            let _ = KillTimer(hwnd, TIMER_RESUME);
            let _ = KillTimer(hwnd, TIMER_TICK);
        }
        self.island.lyric_stop();
        meter::want(None);
    }

    /// Tam ekrandan çıkıldı, bekleme bitti: konum, medya, sözler ve görünüm
    /// baştan eşitlenip ada geri gelir.
    fn wake_from_fullscreen(&mut self) {
        unsafe {
            let _ = KillTimer(self.island.hwnd, TIMER_RESUME);
        }
        if !self.fullscreen {
            return;
        }
        self.fullscreen = false;
        // Oyun çözünürlüğü değiştirdiyse pencere eski ölçüde kalmasın.
        if self.osd.is_none() {
            self.place_window();
        }
        self.check_foreground();
        // Medya durumu oyunda da izlendi (`on_media`); yalnızca ölçüm durmuştu.
        // Kart her durumda yeniden kurulur: sözler yeni alanla, şarkıyla eşit.
        meter::want(self.media.as_ref().filter(|m| m.playing).map(|m| m.app.clone()));
        self.set_hotkey();
        self.refresh(true);
        if !self.missed.is_empty() {
            unsafe {
                SetTimer(self.island.hwnd, TIMER_MISSED, 1200, None);
            }
        }
    }

    fn place_window(&mut self) {
        self.move_to(pick_monitor(&self.cfg));
    }

    /// Ada gösterge için başka monitöre taşındıysa yerine döner.
    fn restore_monitor(&mut self) {
        if self.mon != pick_monitor(&self.cfg) {
            self.place_window();
        }
    }

    fn move_to(&mut self, mon: RECT) {
        self.mon = mon;
        let (w, h) = self.island.window_size();
        let x = self.mon.left + ((self.mon.right - self.mon.left) - w) / 2;
        unsafe {
            let _ = SetWindowPos(self.island.hwnd, HWND_TOPMOST, x, self.mon.top, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }
}

fn create_window() -> Result<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc::wnd_proc),
            hInstance: instance.into(),
            lpszClassName: w!("CarlUI.Island"),
            // Normal ok: ada tıklamayı yine alır, el imleci "bağlantı" gibi durmasın.
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
            w!("CarlUI.Island"),
            w!("CarlUI Island"),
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
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_EXCLUDED_FROM_PEEK, &on as *const _ as *const _, size);
        // Başlangıçta hiçbir yer tıklanmasın.
        SetWindowRgn(hwnd, CreateRectRgn(0, 0, 0, 0), false);
        Ok(hwnd)
    }
}

fn main() -> Result<()> {
    log::init("island");
    unsafe {
        let _mutex = CreateMutexW(None, true, w!("Local\\CarlUI.Island"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            info!("ada zaten çalışıyor");
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        })?;

        let cfg = config::load();
        carlui_ui::tone::follow(&cfg.theme);
        island::set_date_format(&cfg.clock);
        let theme = Theme::from_config(&cfg.theme);
        carlui_ui::gfx::set_software(cfg.general.low_memory);
        let gfx = Gfx::new()?;
        let hwnd = create_window()?;
        HWND_ISLAND.store(hwnd.0 as isize, Ordering::SeqCst);
        let mon = pick_monitor(&cfg);
        let mut dpi = (96u32, 96u32);
        let hmon = MonitorFromPoint(POINT { x: mon.left + 10, y: mon.top + 10 }, MONITOR_DEFAULTTOPRIMARY);
        let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi.0, &mut dpi.1);
        let s = dpi.0 as f32 / 96.0;
        let mut island = Island::new(&gfx, hwnd, &theme, s, cfg.island.top_margin)?;
        island.set_style(cfg.island.style, cfg.island.top_margin);
        island.set_note_scene(island::scene_from(&cfg));

        let hwnd_raw = hwnd.0 as isize;
        let inbox: Arc<Mutex<VecDeque<Event>>> = Arc::default();
        let inbox_bus = inbox.clone();
        let bus = BusClient::connect("island", move |ev| {
            if let Ok(mut q) = inbox_bus.lock() {
                q.push_back(ev);
            }
            let _ = PostMessageW(HWND(hwnd_raw as _), WM_APP_BUS, WPARAM(0), LPARAM(0));
        });
        let cfg_slot: Arc<Mutex<Option<Config>>> = Arc::default();
        let slot = cfg_slot.clone();
        config::watch(move |c| {
            carlui_ui::tone::restart_on_change(&c.theme);
            carlui_ui::gfx::restart_on_change(c.general.low_memory);
            if let Ok(mut g) = slot.lock() {
                *g = Some(c);
            }
            let _ = PostMessageW(HWND(hwnd_raw as _), WM_APP_CONFIG, WPARAM(0), LPARAM(0));
        });
        let media_slot: Arc<Mutex<Option<Snap>>> = Arc::default();
        media::start(hwnd_raw, WM_APP_MEDIA, media_slot.clone());
        audio::watch_master(hwnd_raw, WM_APP_VOLUME);
        meter::start(hwnd_raw, WM_APP_EQ);
        let notes_in: Arc<Mutex<VecDeque<Note>>> = Arc::default();
        notify::set_hide_banners(cfg.notify.enabled && cfg.notify.hide_windows_banners);
        banners::sync_sound(cfg.notify.enabled && cfg.notify.sound != NotifySound::Windows);
        notify::start(hwnd_raw, WM_APP_NOTE, notes_in.clone());
        downloads::start(hwnd_raw, WM_APP_NOTE, notes_in.clone());
        update::start(hwnd_raw, WM_APP_NOTE, notes_in.clone());
        netwatch::start(hwnd_raw, WM_APP_NOTE, notes_in.clone());
        alerts::start(hwnd_raw, WM_APP_NOTE, notes_in.clone());
        sensorwatch::start(hwnd_raw, WM_APP_NOTE, notes_in.clone());

        let icons_in: Arc<Mutex<Vec<IconPx>>> = Arc::default();
        let spot = Launcher::new(
            move || {
                let _ = PostMessageW(HWND(hwnd_raw as _), WM_APP_SPOT_WAKE, WPARAM(0), LPARAM(0));
            },
            icons_in.clone(),
            move || {
                let _ = PostMessageW(HWND(hwnd_raw as _), WM_APP_ICONS, WPARAM(0), LPARAM(0));
            },
        );

        // Pano geçmişi: arka planda yüklenir, her kopya işçi iş parçacığında okunur.
        let store = Arc::new(Mutex::new(carlui_clip::store::Store::placeholder(cfg.clipboard.max_items)));
        clipping::apply_cfg(&cfg.clipboard);
        let clip_tx = clipping::start_listener(hwnd, store.clone(), cfg.clipboard.max_items);
        if let Err(e) = windows::Win32::System::DataExchange::AddClipboardFormatListener(hwnd) {
            carlui_core::warn!("pano dinlenemiyor: {e}");
        }
        // Aramada "pano …" sorgusu: gizli olmayan metin kayıtları.
        let src = store.clone();
        carlui_launcher::clipsearch::set_source(move || {
            src.lock()
                .map(|s| s.items.iter().filter(|c| c.kind == carlui_clip::store::Kind::Text && !c.secret).take(300).map(|c| c.text.clone()).collect())
                .unwrap_or_default()
        });
        let clip = clipper::Clipper::new(store);
        let pop = Island::new(&gfx, clipping::create_pop_window()?, &theme, s, clipping::POP_MARGIN)?;
        let viewer = viewer::Viewer::new(&gfx, pop.hwnd, &theme, s)?;

        let fg_hooks = vec![
            SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT),
            SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT),
        ];

        APP.with(|a| {
            *a.borrow_mut() = Some(App {
                gfx,
                island,
                bus,
                inbox,
                cfg,
                cfg_slot,
                media_slot,
                media: None,
                paused_since: None,
                osd: None,
                last_track: String::new(),
                notes_in,
                pending: VecDeque::new(),
                note: None,
                note_open: false,
                recent: VecDeque::new(),
                pet_music: None,
                extras_sent: None,
                dnd: carlui_core::quick::dnd(),
                tint_sent: None,
                smtc: None,
                expanded: false,
                dl_open: false,
                offer_folded: false,
                date: false,
                fullscreen: false,
                desktop_fg: false,
                covered: false,
                peek: false,
                vols: Vec::new(),
                vols_app: String::new(),
                vol_restored: Default::default(),
                dragging: Hit::None,
                pressed: Hit::None,
                swipe: None,
                sources_seen: (0, 0),
                mon,
                fg_hooks,
                loc_hook: HWINEVENTHOOK::default(),
                loc_pid: 0,
                peek_hook: HHOOK::default(),
                spot,
                icons_in,
                hotkey_on: false,
                last_mouse: (i32::MIN, i32::MIN),
                clip,
                pop,
                clip_tx,
                clip_hotkey_on: false,
                edit_id: None,
                viewer,
                game: false,
                exclusive: false,
                game_monitor: String::new(),
                missed: VecDeque::new(),
                hub: Default::default(),
                shots: shots::Shots::new(hwnd),
                clock: Default::default(),
                timer_open: false,
                offers: VecDeque::new(),
                offer_folder: carlui_core::win::downloads_dir().map(|d| d.display().to_string()).unwrap_or_else(|| t!("İndirilenler", "Downloads").into()),
            })
        });
        bridge::start(hwnd.0 as isize);
        appfill::start();
        with_app(|a| a.dl_restore());
        with_app(|a| a.clock_restore());
        with_app(|a| {
            bridge::ENABLED.store(a.cfg.launcher.download_manager, Ordering::Relaxed);
            bridge::VAULT_FILL.store(a.cfg.vault.browser_fill, Ordering::Relaxed);
            appfill::ENABLED.store(a.cfg.vault.app_fill, Ordering::Relaxed);
            a.shots.set_combo(&a.cfg);
            a.smtc = mediakeys::Smtc::new(a.island.hwnd);
            a.set_hotkey();
            a.place_window();
            a.check_foreground();
            a.refresh(false);
            let _ = &a.bus;
        });
        let (_, sec, _, _) = island::now_hm();
        SetTimer(hwnd, TIMER_CLOCK, (60 - sec as u32) * 1000 + 50, None);
        info!("ada başladı");

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if editor::pre_translate(&msg) {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if let Some(a) = APP.with(|a| a.borrow_mut().take()) {
            for h in &a.fg_hooks {
                let _ = UnhookWinEvent(*h);
            }
            if !a.loc_hook.is_invalid() {
                let _ = UnhookWinEvent(a.loc_hook);
            }
            if !a.peek_hook.is_invalid() {
                let _ = UnhookWindowsHookEx(a.peek_hook);
            }
        }
        info!("ada kapandı");
    }
    Ok(())
}

#[cfg(test)]
mod track_tests {
    use super::new_track;

    #[test]
    fn only_a_real_change_counts() {
        let mut last = String::new();
        assert!(!new_track(&mut last, "A", "X", true), "ilk şarkı gösterilmez");
        assert!(!new_track(&mut last, "A", "X", true), "aynı şarkı");
        assert!(!new_track(&mut last, "", "", true), "başlıksız ara durum");
        assert!(!new_track(&mut last, "A", "X", true), "ara durumdan sonra aynı şarkı");
        assert!(new_track(&mut last, "B", "X", true), "yeni şarkı");
        assert!(!new_track(&mut last, "C", "X", false), "duraklatılmışken değişim");
        assert!(!new_track(&mut last, "C", "X", true), "aynı şarkı sürdürüldü");
    }
}
