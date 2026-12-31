//! Bu modül CarlUI'nin ayarlar penceresi (`carlui-settings.exe`). Sorun: tüm
//! ayarlar `config.toml`'daydı; değiştirmek için dosyayı elle düzenlemek
//! gerekiyordu ve yanlış bir değer (ör. sol tık kısayolu) fark edilmiyordu.
//! Çözüm: görev yöneticisiyle aynı akrilik cam pencere; solda kategoriler,
//! sağda anahtar/kaydırıcı/seçici satırları ve bir kısayol kaydedici. Her
//! değişiklik hemen `config.toml`'a yazılır; tüm modüller dosyayı izlediği için
//! yeniden başlatmaya gerek kalmaz. Dosya dışarıdan değişirse pencere de
//! yenilenir. Dock'un sağ tık menüsündeki "Ayarlar" bu pencereyi açar.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
extern crate carlui_core;

mod find;
mod info;
mod input;
mod meta;
mod pages;
mod recorder;
mod snapshot;
mod ui;
mod welcome;

use carlui_core::{config, config::Config, log};
use carlui_ui::{
    glassmenu,
    paint::{Align, Fonts, R, TEXT},
    tween,
};
use pages::{shortcuts::Key, Page};
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::{Arc, Mutex},
    time::Instant,
};
use ui::{Flow, P};
use windows::{
    core::*,
    Foundation::Numerics::Matrix3x2,
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            Dwm::*,
            Dxgi::Common::*,
            Gdi::*,
        },
        System::{Com::*, DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::ShellExecuteW, WindowsAndMessaging::*},
    },
};

const WM_APP_RELOAD: u32 = WM_APP + 1;
const WM_MOUSELEAVE: u32 = 0x02A3;
const TIMER_ANIM: usize = 2;
const SIDEBAR: f32 = 220.0;
const CLASS: PCWSTR = w!("CarlUI.Settings");

#[derive(Clone)]
pub enum Act {
    Page(Page),
    /// Ayarı değiştir ve kaydet.
    Edit(Rc<dyn Fn(&mut Config)>),
    /// Kaydırıcı: değer = fare konumunun izdeki oranı (0..1).
    Slider(Rc<dyn Fn(&mut Config, f32)>, R),
    /// `Slider` gibi; ama ayar dosyasını değiştirmez (ör. monitörün kendi ayarı).
    Live(Rc<dyn Fn(f32)>, R),
    /// Ekranlar: monitörün renk modunu seç.
    ColorMode(String, u8),
    Record(Key),
    OpenFile,
    /// Tarayıcı eklentisi: 0 klasörü aç, 1 Firefox eklenti sayfası, 2 Chrome/Edge eklenti sayfası.
    Ext(u8),
    /// Araç programını (`carlui-tools.exe`) verilen bayrakla başlat.
    Tool(&'static str),
    /// Klasörleri Gezgin yerine Carl Dosyalar'da aç (kayıt defteri, aç/kapat).
    FilesDefault,
    /// Arşivleri (zip, rar, 7z…) Carl Dosyalar'da aç (kayıt defteri, aç/kapat).
    ArchivesDefault,
    /// Gezgin'in sağ tık menüsünde ZIP / 7z / RAR (kayıt defteri, aç/kapat).
    CompressMenu,
    /// Alan kaydı videolarının klasörünü Gezgin'de aç.
    RecordFolder,
    /// Ses stüdyosunu (`carlui-convert --studio`) aç.
    Studio,
    /// Ayarları dosyaya aktar (true) ya da dosyadan al (false).
    Backup(bool),
    /// CPU sıcaklığı görevini yönetici izniyle kur.
    SensorsSetup,
    /// Yönetici uygulamalarında Win tuşu yardımcısını aç (true) / kapat.
    AdminKeys(bool),
    /// Windows 10'da yuvarlak pencere köşelerini aç (true) / kapat.
    DwmCorners(bool),
    /// Yapay zekâ modelini indir (true) ya da sil (false).
    Model(&'static str, bool),
    /// İçerik alanı (tekerlek kaydırma hedefi).
    Scroll,
    /// Metin formu: 0 arama motoru, 5 kısaltma, 6 bildirim engeli, 7 pano hariç, 8 genişletici hariç formunu aç; 1/2 alan, 3 ekle, 4 vazgeç.
    Input(u8),
    /// "i" düğmesi: açıklama baloncuğunu aç/kapat; `None` baloncuğun içi.
    Info(Option<u64>),
    /// Görünümler bölümü (uygula, geri al, kaydet, sil, paylaş).
    Look(pages::looks::LookAct),
    /// Canlı dock: fotoğraftan hayvan yapma akışı.
    PetPhoto(pages::dock_live_photo::PhotoAct),
    /// Canlı dock: gerçek hava (şehir arama ve seçme).
    Weather(pages::dock_live_weather::WeatherAct),
    /// Arama: Spotify hesabını bağlama ve bağlantıyı kesme.
    Spotify(pages::spotify::SpotifyAct),
    /// İlk kurulum karşılamasını (`--welcome`) yeniden aç.
    Welcome,
    /// Güncelleme sayfası (denetle, kur, sürüm sayfası).
    Update(pages::update::UpdateAct),
    /// Arama sonucu: sayfaya git, satıra (sayfa başından uzaklık, yükseklik) kaydır.
    Jump(Page, f32, f32),
    /// Bölüm başlığındaki "Varsayılana döndür" (ilk tıklama onay ister).
    ResetSection(Page, String),
    /// Arama kutusuna odaklan / kutuyu temizle.
    SearchFocus,
    SearchClear,
}

pub struct App {
    hwnd: HWND,
    rt: Option<ID2D1HwndRenderTarget>,
    factory: ID2D1Factory,
    fonts: Fonts,
    scale: f32,
    mouse: (f32, f32),
    hits: Vec<(R, Act)>,
    accent: u32,
    pub cfg: Config,
    pub page: Page,
    pub recording: Option<Key>,
    pub error: Option<(Key, String)>,
    /// İçe/dışa aktarma sonucu (Genel sayfasında gösterilir).
    pub notice: Option<String>,
    /// CPU sıcaklığı kurulumunun hata iletisi (Ada sayfasında gösterilir).
    scroll: HashMap<Page, f32>,
    max_scroll: HashMap<Page, f32>,
    drag: Option<(Rc<dyn Fn(&mut Config, f32)>, R)>,
    /// Sürüklenen kaydırıcı ayar dosyasını değiştirmiyor (`Act::Live`).
    drag_live: bool,
    reload: Arc<Mutex<Option<Config>>>,
    saved: Option<Instant>,
    /// Açık metin formu (arama motoru ekleme).
    pub input: Option<input::Input>,
    /// Şu an indirilen yapay zekâ modelleri (dönüştürücü süreci bitince çıkar).
    pub fetching: Arc<Mutex<Vec<&'static str>>>,
    /// Model silinemediyse nedeni.
    pub ai_error: Option<String>,
    /// Görünümler bölümü: kullanıcı görünümleri, geri alma, silme onayı.
    pub looks: pages::looks::State,
    /// Kenar çubuğundaki ayar araması.
    pub search: find::Search,
    /// Aramadan gidilen satır kısa süre vurgulanır: (sayfa, y, yükseklik, ne zaman).
    flash: Option<(Page, f32, f32, Instant)>,
    /// Bölüm alanları, "Yeni" rozetleri ve dizin dosyası çıkarıldı mı (bkz. `meta`).
    meta_ready: bool,
    /// `--jump` ile istenen satır: dizin çıkınca oraya gidilir.
    jump: Option<(Page, String)>,
    /// `--index`: dizini yaz ve çık.
    index_only: bool,
    /// Geliştirme: pencere yerine bu bit eşlemeye çiz (bkz. `snapshot.rs`).
    snap: Option<(ID2D1RenderTarget, u32, u32)>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

impl App {
    fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    fn save(&mut self) {
        // Duvar kâğıdı rengini ana süreç yazar; elimizdeki kopya eskimiş olabilir,
        // dosyadaki değer korunur.
        let mine = self.cfg.clone();
        match config::update(move |c| {
            let keep = std::mem::take(&mut c.theme.wallpaper_accent);
            *c = mine;
            c.theme.wallpaper_accent = keep;
        }) {
            Some(c) => self.cfg.theme.wallpaper_accent = c.theme.wallpaper_accent,
            None => config::save(&self.cfg),
        }
        carlui_ui::tone::follow_window(&self.cfg.theme, self.hwnd);
        // Vurgu rengi seçilince pencere de hemen yeni renge geçsin.
        self.accent = glassmenu::theme_accent(&self.cfg.theme);
        self.saved = Some(Instant::now());
        unsafe {
            SetTimer(self.hwnd, 1, 1600, None);
        }
    }

    /// Ekranlar sayfası açıksa monitör değerlerini yeniden okur.
    fn refresh_displays(&self, full: bool) {
        if self.page == Page::Display {
            pages::display::load(self.hwnd, full);
        }
    }

    fn stop_recording(&mut self) {
        if self.recording.take().is_some() {
            recorder::stop();
        }
    }

    fn act(&mut self, a: Act) {
        if !matches!(a, Act::Record(_)) {
            self.stop_recording();
        }
        // Baloncuğun dışında bir yere tıklamak açık baloncuğu kapatır.
        if !matches!(a, Act::Info(_)) {
            info::dismiss();
        }
        // Silme onayını yalnızca aynı "Sil" düğmesine ikinci tıklama tamamlar.
        if !matches!(a, Act::Look(pages::looks::LookAct::Delete(_))) {
            self.looks.confirm = None;
        }
        // Başka bir yere tıklamak arama kutusundan çıkar (sorgu ve sonuçlar kalır).
        if !matches!(a, Act::SearchFocus | Act::SearchClear) {
            self.search.focus = false;
            self.search.all.clear();
        }
        if !matches!(a, Act::ResetSection(..)) {
            meta::disarm();
        }
        match a {
            Act::SearchFocus => {
                self.search.focus = true;
                self.search.all.clear();
                self.search.since = Instant::now();
                self.input = None;
                unsafe {
                    SetTimer(self.hwnd, TIMER_ANIM, 16, None);
                }
            }
            Act::SearchClear => {
                self.search.clear();
                self.search.focus = true;
            }
            Act::Jump(pg, y, h) => {
                self.search.clear();
                self.act(Act::Page(pg));
                // Satır başlığın biraz altında dursun; sayfa sonunu aşarsa
                // çizimde sınıra çekilir.
                let to = (y - 24.0).max(0.0);
                self.scroll.insert(pg, to);
                // Atlanan yere kaymadan, doğrudan varılır.
                tween::set(scroll_key(place_of(pg)), to);
                self.flash = (h > 0.0).then(|| (pg, y, h, Instant::now()));
            }
            Act::ResetSection(pg, title) => match meta::reset_click(&self.cfg, pg, &title) {
                Some(c) => {
                    self.cfg = c;
                    carlui_core::lang::apply(&self.cfg.general.language);
                    self.error = None;
                    self.save();
                }
                None => unsafe {
                    SetTimer(self.hwnd, 3, 4100, None);
                },
            },
            Act::Look(l) => pages::looks::act(self, l),
            Act::PetPhoto(x) => pages::dock_live_photo::act(self, x),
            Act::Weather(x) => pages::dock_live_weather::act(self, x),
            Act::Spotify(x) => pages::spotify::act(self, x),
            Act::Update(x) => pages::update::act(self, x),
            Act::Info(Some(id)) => info::toggle(id),
            Act::Info(None) => info::keep(),
            Act::Page(pg) => {
                self.search.clear();
                if self.page != pg {
                    // Yeni sayfa biraz aşağıdan süzülerek gelsin.
                    tween::set(tween::key("page"), 18.0);
                    self.input = None;
                }
                self.page = pg;
                self.error = None;
                if pg == Page::Display {
                    pages::display::load(self.hwnd, true);
                }
            }
            Act::Edit(f) => {
                f(&mut self.cfg);
                self.error = None;
                self.save();
            }
            Act::Slider(f, track) => {
                f(&mut self.cfg, (self.mouse.0 - track.x) / track.w);
                self.drag = Some((f, track));
                self.drag_live = false;
                unsafe {
                    SetCapture(self.hwnd);
                }
            }
            Act::Live(f, track) => {
                self.act(Act::Slider(Rc::new(move |_, v| f(v)), track));
                self.drag_live = true;
            }
            Act::ColorMode(id, mode) => pages::display::set_mode(self.hwnd, &id, mode),
            Act::Record(k) => {
                if self.recording == Some(k) {
                    self.stop_recording();
                } else {
                    self.error = None;
                    self.recording = Some(k);
                    recorder::start(self.hwnd, !k.mods_only());
                }
            }
            Act::OpenFile => unsafe {
                ShellExecuteW(HWND::default(), w!("open"), w!("notepad.exe"), &HSTRING::from(carlui_core::paths::config_file().as_os_str()), PCWSTR::null(), SW_SHOWNORMAL);
            },
            Act::RecordFolder => unsafe {
                let dir = self.cfg.record.folder();
                let _ = std::fs::create_dir_all(&dir);
                ShellExecuteW(HWND::default(), w!("open"), &HSTRING::from(dir.as_os_str()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
            },
            Act::Backup(export) => {
                let r = if export { pages::backup::export(&self.cfg) } else { pages::backup::import(&mut self.cfg) };
                match r {
                    Ok(None) => {}
                    Ok(Some(msg)) => {
                        if !export {
                            self.save();
                        }
                        self.notice = Some(msg);
                    }
                    Err(e) => self.notice = Some(e),
                }
            }
            Act::SensorsSetup => pages::sensors::setup(self.hwnd),
            Act::AdminKeys(on) => pages::admin_keys::set(self.hwnd, on),
            Act::DwmCorners(on) => pages::dwm_corners::set(self.hwnd, on),
            Act::Studio => {
                let _ = std::process::Command::new(carlui_core::paths::sibling_exe("carlui-convert.exe")).arg("--studio").spawn();
            }
            Act::Welcome => unsafe {
                // Karşılama ayrı bir süreç; öne gelebilsin diye izin verilir.
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                ShellExecuteW(HWND::default(), w!("open"), &HSTRING::from(carlui_core::paths::sibling_exe("carlui-settings.exe").as_os_str()), w!("--welcome"), PCWSTR::null(), SW_SHOWNORMAL);
            },
            Act::FilesDefault => {
                let on = !carlui_core::folders::is_default();
                carlui_core::folders::set_default(&carlui_core::paths::sibling_exe("carlui-files.exe"), on);
            }
            Act::ArchivesDefault => {
                let on = !carlui_core::folders::archives_default();
                carlui_core::folders::set_archives(&carlui_core::paths::sibling_exe("carlui-files.exe"), on);
            }
            Act::CompressMenu => {
                let on = !carlui_core::folders::compress_menu();
                carlui_core::folders::set_compress_menu(&carlui_core::paths::sibling_exe("carlui-files.exe"), on);
            }
            Act::Tool(arg) => unsafe {
                ShellExecuteW(HWND::default(), w!("open"), &HSTRING::from(carlui_core::paths::sibling_exe("carlui-tools.exe").as_os_str()), &HSTRING::from(arg), PCWSTR::null(), SW_SHOWNORMAL);
            },
            Act::Ext(k) => {
                let b = pages::extension::browsers();
                let target = match k {
                    0 => b.dir.as_ref().map(|d| (d.display().to_string(), String::new())),
                    1 => b.firefox.clone().map(|f| (f, pages::extension::FIREFOX_STORE.to_string())),
                    _ => b.chromium.as_ref().map(|(exe, url, _)| (exe.clone(), url.to_string())),
                };
                if let Some((file, args)) = target {
                    unsafe {
                        ShellExecuteW(HWND::default(), w!("open"), &HSTRING::from(file), &HSTRING::from(args), PCWSTR::null(), SW_SHOWNORMAL);
                    }
                }
            }
            Act::Model(id, true) => pages::ai::fetch(self, id),
            Act::Model(id, false) => self.ai_error = pages::ai::remove(id).err(),
            Act::Scroll => {}
            Act::Input(k) => match k {
                0 => self.input = Some(input::Input::new(input::Form::Engine)),
                5 => self.input = Some(input::Input::new(input::Form::Snippet)),
                6 => self.input = Some(input::Input::new(input::Form::NotifyApp)),
                7 => self.input = Some(input::Input::new(input::Form::ClipApp)),
                8 => self.input = Some(input::Input::new(input::Form::ExpandApp)),
                11 => self.input = Some(input::Input::new(input::Form::GameApp)),
                9 => {
                    let mut i = input::Input::new(input::Form::ShotName);
                    i.name = self.cfg.shots.name.clone();
                    self.input = Some(i);
                }
                10 => {
                    let mut i = input::Input::new(input::Form::AccentHex);
                    i.name = pages::look_accent::current_hex(&self.cfg.theme);
                    self.input = Some(i);
                }
                1 | 2 => {
                    if let Some(i) = self.input.as_mut() {
                        i.field = k - 1;
                        i.all.clear();
                    }
                }
                3 => self.submit_input(),
                _ => self.input = None,
            },
        }
        self.invalidate();
    }

    fn submit_input(&mut self) {
        let Some(mut i) = self.input.take() else { return };
        if i.kind == input::Form::PetName {
            pages::dock_live_photo::submit(self);
            return;
        }
        if i.kind == input::Form::City {
            // Metin zaten durumda (`sync`); Enter aramayı başlatır.
            pages::dock_live_weather::submit(self);
            return;
        }
        if i.kind == input::Form::SpotifyId {
            pages::spotify::submit(self);
            return;
        }
        if i.kind == input::Form::SoloistKey {
            // Geçersiz anahtarda alan açık kalır, hata satırda görünür.
            if !pages::spotify::submit_key(&i.name) {
                self.input = Some(i);
            }
            return;
        }
        if pages::looks::owns(i.kind) {
            if !pages::looks::submit(self, &mut i) {
                self.input = Some(i);
            }
            return;
        }
        if i.apply(&mut self.cfg) {
            self.save();
        } else {
            self.input = Some(i);
        }
    }

    /// Yazılan alanda Ctrl+A ile seçilmiş yazı var mı?
    fn text_selected(&self) -> bool {
        match &self.input {
            Some(i) => i.all.on(),
            None => self.search.focus && self.search.all.on(),
        }
    }

    fn input_char(&mut self, c: u32) -> bool {
        let hwnd = self.hwnd;
        let Some(i) = self.input.as_mut() else { return false };
        let r = i.char(hwnd, c);
        // Hayvan adı her tuşta akışın durumuna yazılır.
        pages::dock_live_photo::sync_name(self);
        pages::dock_live_weather::sync(self);
        pages::spotify::sync(self);
        match r {
            Some(true) => self.submit_input(),
            Some(false) => self.input = None,
            None => {}
        }
        // İmleç yanıp sönsün.
        unsafe {
            SetTimer(self.hwnd, TIMER_ANIM, 16, None);
        }
        self.invalidate();
        true
    }

    /// Form açık değilken yazılanlar aramaya gider: kutu odaktaysa her tuş,
    /// değilse yazı karakterleri (yazmaya başlamak aramayı açar) ve Ctrl+F.
    fn search_char(&mut self, c: u32) -> bool {
        if self.recording.is_some() {
            return false;
        }
        let printable = c >= 0x20 && c != 0x7F;
        if c == 0x06 {
            self.act(Act::SearchFocus);
            return true;
        }
        if !self.search.focus && !printable && !(c == 0x1B && self.search.active()) {
            return false;
        }
        if let Some(e) = self.search.char(self.hwnd, c) {
            self.act(Act::Jump(e.page, e.y, e.h));
            return true;
        }
        unsafe {
            SetTimer(self.hwnd, TIMER_ANIM, 16, None);
        }
        self.invalidate();
        true
    }

    /// Kaydediciden gelen tuşlar.
    fn key(&mut self, bits: usize, vk: u32) {
        let Some(k) = self.recording else { return };
        let mods = recorder::mods_of(bits);
        if vk == 0x1B && !mods.any() {
            self.stop_recording();
        } else if vk == 0 && !k.mods_only() {
            // Değiştiriciler bırakıldı ama ana tuş yok: beklemeye devam.
            return;
        } else {
            match k.accept(&self.cfg, mods, vk) {
                Ok(s) => {
                    k.set(&mut self.cfg, s);
                    self.error = None;
                    self.save();
                }
                Err(e) => self.error = Some((k, e)),
            }
            self.stop_recording();
        }
        self.invalidate();
    }

    fn hit_at(&self, pt: (f32, f32)) -> Option<Act> {
        self.hits.iter().rev().filter(|(r, a)| r.contains(pt) && !matches!(a, Act::Scroll)).map(|(_, a)| a.clone()).next()
    }

    /// Pencerenin Direct2D hedefi (gerekirse yaratılır, boyutu pencereye uyar).
    fn hwnd_target(&mut self) -> Result<(ID2D1HwndRenderTarget, u32, u32)> {
        let mut rc = RECT::default();
        unsafe { GetClientRect(self.hwnd, &mut rc)? };
        let (pw, ph) = ((rc.right - rc.left).max(1) as u32, (rc.bottom - rc.top).max(1) as u32);
        if self.rt.is_none() {
            let props = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: self.hwnd, pixelSize: D2D_SIZE_U { width: pw, height: ph }, presentOptions: D2D1_PRESENT_OPTIONS_NONE };
            let rt = unsafe { self.factory.CreateHwndRenderTarget(&props, &hp)? };
            unsafe { rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
            self.rt = Some(rt);
            // Eski hedefte yaratılmış bit eşlemler yenisinde kullanılamaz.
            pages::dock_live_photo::render_target_changed();
            pages::dock_live_thumbs::render_target_changed();
        }
        let rt = self.rt.clone().unwrap();
        unsafe {
            let size = rt.GetPixelSize();
            if size.width != pw || size.height != ph {
                rt.Resize(&D2D_SIZE_U { width: pw, height: ph })?;
            }
        }
        Ok((rt, pw, ph))
    }

    fn paint(&mut self) -> Result<()> {
        // Anlık görüntü kipi (bkz. `snapshot.rs`): pencere yerine bit eşleme.
        let (tgt, pw, ph): (ID2D1RenderTarget, u32, u32) = match &self.snap {
            Some(s) => s.clone(),
            None => {
                let (rt, pw, ph) = self.hwnd_target()?;
                (rt.cast()?, pw, ph)
            }
        };
        let rt = &tgt;
        let s = self.scale;
        // Windows 10 camında başlık şeridi istemci alanındadır (bkz. `carlui_ui::caption`).
        let band = if self.snap.is_some() { 0 } else { carlui_ui::caption::inset(self.hwnd) };
        let (w, h) = (pw as f32 / s, (ph as f32 - band as f32) / s);
        let mut hits = std::mem::take(&mut self.hits);
        hits.clear();
        let cw = (w - SIDEBAR - 64.0).min(ui::W_MAX);
        let x = SIDEBAR + 32.0 + ((w - SIDEBAR - 64.0 - cw) / 2.0).max(0.0);
        // Arama başlayınca bütün sayfalar bir kez, görünmeden çizilip satırları
        // toplanır. Karenin vurgu/baloncuk listeleri sıfırlanmadan önce
        // yapılır ki görünmeyen satırlar onlara karışmasın.
        if (self.search.active() && self.search.index.is_none()) || !self.meta_ready {
            let base: ID2D1RenderTarget = rt.cast()?;
            let mut scratch = Vec::new();
            let mut p = P { rt: &base, fonts: &self.fonts, mouse: (-1.0e6, -1.0e6), hits: &mut scratch, accent: carlui_ui::tone::accent(self.accent) };
            unsafe {
                rt.BeginDraw();
                base.PushAxisAlignedClip(&R::new(0.0, 0.0, 0.0, 0.0).d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
            }
            let index = find::build(self, &mut p, x, cw, 0);
            // Güncellemeden sonraki ilk açılış: açma kapamalar ters çevrilince ya da
            // varsayılan ayarla kaybolan satırlar "Yeni" sayılmasın (bkz. `meta::news`).
            let steady = (!self.meta_ready && meta::updated()).then(|| {
                let flipped = meta::flipped(&self.cfg);
                let real = std::mem::replace(&mut self.cfg, flipped);
                let mut p = P { rt: &base, fonts: &self.fonts, mouse: (-1.0e6, -1.0e6), hits: &mut Vec::new(), accent: carlui_ui::tone::accent(self.accent) };
                let mut keep = meta::labels(&find::build(self, &mut p, x, cw, 1000));
                self.cfg = Config::default();
                let plain = meta::labels(&find::build(self, &mut p, x, cw, 2000));
                self.cfg = real;
                keep.retain(|l| plain.contains(l));
                keep
            });
            unsafe {
                base.PopAxisAlignedClip();
                let _ = rt.EndDraw(None, None);
            }
            if !self.meta_ready {
                self.meta_ready = true;
                meta::init(self, &index, &scratch, steady.as_ref());
                if let Some((pg, label)) = self.jump.take() {
                    let want = find::fold(label.trim());
                    let hit = index.iter().filter(|e| e.page == pg).find(|e| find::fold(&e.label) == want).or_else(|| index.iter().find(|e| find::fold(&e.label) == want));
                    match hit {
                        Some(e) => self.act(Act::Jump(e.page, e.y, e.h)),
                        None => self.act(Act::Page(pg)),
                    }
                }
                if self.index_only {
                    return Ok(());
                }
            }
            if self.search.active() {
                self.search.index = Some(index);
            }
        }
        meta::refresh(&self.cfg);
        tween::frame();
        carlui_ui::paint::hover_frame();
        info::begin();
        let info_wake;
        unsafe {
            rt.BeginDraw();
            rt.SetTransform(&Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: 0.0, M32: band as f32 });
            rt.Clear(Some(&carlui_ui::tone::backdrop()));
        }
        {
            let base: ID2D1RenderTarget = rt.cast()?;
            let mut p = P { rt: &base, fonts: &self.fonts, mouse: self.mouse, hits: &mut hits, accent: carlui_ui::tone::accent(self.accent) };
            // Zemin ve kenar çubuğu başlık şeridine de uzanır: pencere tek parça görünür.
            let up = band as f32 / s;
            p.base(R::new(0.0, -up, w, h + up));
            p.side(R::new(0.0, -up, SIDEBAR, h + up));
            if band > 0 {
                carlui_ui::caption::draw(&base, self.hwnd);
            }
            self.sidebar(&mut p, h);

            // Başlık sabit, satırlar kaydırılır ve başlığın altında kırpılır.
            let searching = self.search.active();
            let title = if searching { carlui_core::t!("Arama sonuçları", "Search results") } else { self.page.title() };
            p.text(title, R::new(x, 20.0, cw, 36.0), 24.0, true, TEXT, 0.95, Align::Left);
            let clip = R::new(SIDEBAR, 66.0, w - SIDEBAR, h - 66.0);
            p.hit(clip, Act::Scroll);
            let start = p.hits.len();
            // Anahtarlar sayfaya ve içeriğe göre anahtarlanır: sayfa değişince ya da
            // kaydırınca önceki öğenin durumundan "açılıp kapanma" oynamaz.
            let place = if searching { 100 } else { place_of(self.page) };
            let target = if searching { self.search.scroll } else { self.scroll.get(&self.page).copied().unwrap_or(0.0) };
            let scroll = tween::glide(scroll_key(place), target, 18.0);
            let slide = tween::to(tween::key("page"), 0.0, 13.0);
            // Tam piksele oturur: yazı piksele yuvarlanır, kutular yuvarlanmaz;
            // ara konumda ikisi birbirine göre titrerdi.
            let top = ((clip.y + 4.0 - scroll + slide) * s).round() / s;
            let mut f = Flow::new(x, top, cw);
            tween::place(place, x, f.y);
            // Saydamlık katmanı yalnız geçiş sürerken; kaydırırken boşuna yük olmasın.
            // Kareli eğri: yeni sayfa boş bir kareyle değil, seçilir biçimde başlar.
            let fade = (1.0 - (slide / 18.0).powi(2)).clamp(0.0, 1.0);
            let layer = fade < 0.995;
            unsafe {
                base.PushAxisAlignedClip(&clip.d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
                if layer {
                    let lp = D2D1_LAYER_PARAMETERS { contentBounds: clip.d2d(), opacity: fade, maskTransform: Default::default(), ..Default::default() };
                    base.PushLayer(&lp, None);
                }
            }
            carlui_ui::paint::view(Some((clip.y, clip.bottom())));
            if searching {
                find::paint(self, &mut p, &mut f);
                f.flush(&mut p);
            } else {
                pages::paint(self, &mut p, &mut f);
                // Aramadan gelinen satır kısa süre vurgulanır.
                if let Some((pg, y, rh, at)) = self.flash {
                    let t = at.elapsed().as_secs_f32();
                    if pg != self.page || t > 1.8 {
                        self.flash = None;
                    } else {
                        let a = if t < 1.2 { 1.0 } else { 1.0 - (t - 1.2) / 0.6 };
                        let r = R::new(x, top + y, cw, rh);
                        p.round(r, 8.0, p.accent, 0.10 * a);
                        p.outline(r, 8.0, p.accent, 0.8 * a);
                    }
                }
            }
            carlui_ui::paint::view(None);
            tween::place(0, 0.0, 0.0);
            unsafe {
                if layer {
                    base.PopLayer();
                }
                base.PopAxisAlignedClip();
            }
            // Kırpılan (görünmeyen) kısımlar tıklanamaz.
            let tail = p.hits.split_off(start);
            for (r, a) in tail {
                let top = r.y.max(clip.y);
                let bottom = r.bottom().min(clip.bottom());
                if bottom > top {
                    p.hits.push((R::new(r.x, top, r.w, bottom - top), a));
                }
            }
            let content = f.y - top + 28.0;
            let max = (content - clip.h).max(0.0);
            if searching {
                self.search.max_scroll = max;
            } else {
                self.max_scroll.insert(self.page, max);
                // Aramadan atlanan satır sayfa sonuna yakınsa kaydırma sınıra çekilir.
                if target > max + 0.5 {
                    self.scroll.insert(self.page, max);
                    self.invalidate();
                }
            }

            // "Kaydedildi": alttan kayarak gelir, süresi dolunca kayarak gider.
            let shown = self.saved.is_some_and(|at| at.elapsed().as_millis() < 1500);
            let t = tween::to(tween::key("toast"), if shown { 1.0 } else { 0.0 }, 14.0);
            if t > 0.01 {
                let m = carlui_core::t!("Kaydedildi · hemen uygulandı", "Saved · applied right away");
                let tw = p.fonts.width(m, 13.0, false) + 40.0;
                let r = R::new(SIDEBAR + (w - SIDEBAR - tw) / 2.0, h - 52.0 + 24.0 * (1.0 - t), tw, 34.0);
                p.round(r, 17.0, 0x202024, 0.96 * t);
                p.outline(r, 17.0, 0xFFFFFF, 0.12 * t);
                p.glyph('\u{E73E}', R::new(r.x + 12.0, r.y, 16.0, r.h), 12.0, carlui_ui::tone::accent(self.accent), t);
                p.text(m, R::new(r.x + 30.0, r.y, r.w - 38.0, r.h), 13.0, false, TEXT, 0.95 * t, Align::Left);
            }
            // Açıklama baloncuğu her şeyin üstünde, kırpma alanının dışında.
            info_wake = info::finish(&mut p, clip, R::new(0.0, 0.0, w, h), &self.cfg.theme);
            carlui_ui::frame::finish(&base, self.hwnd);
        }
        self.hits = hits;
        unsafe {
            if rt.EndDraw(None, None).is_err() {
                self.rt = None;
            }
            // Oturmamış animasyon varsa hemen bir sonraki kare: hızı EndDraw'un
            // beklediği ekran yenilemesi belirler. Zamanlayıcı 16 ms yerine
            // 15-31 ms'de bir gelip hareketi düzensizleştiriyordu. Yoksa boşta.
            if tween::busy() {
                let _ = KillTimer(self.hwnd, TIMER_ANIM);
                self.invalidate();
            } else if self.flash.is_some() {
                SetTimer(self.hwnd, TIMER_ANIM, 16, None);
            } else if let Some(d) = info_wake {
                // Üstüne gelinen "i" düğmesinin baloncuğu bekleme bitince açılsın.
                SetTimer(self.hwnd, TIMER_ANIM, (d.as_millis() as u32).max(10), None);
            } else if self.input.is_some() || self.search.focus {
                // Form açık: imleç yanıp sönsün.
                SetTimer(self.hwnd, TIMER_ANIM, 530, None);
            }
        }
        Ok(())
    }

    fn sidebar(&self, p: &mut P, h: f32) {
        p.text(carlui_core::t!("Ayarlar", "Settings"), R::new(20.0, 14.0, SIDEBAR - 30.0, 30.0), 15.0, true, TEXT, 0.95, Align::Left);
        find::field(self, p, R::new(10.0, 48.0, SIDEBAR - 20.0, 32.0));
        const TOP: f32 = 90.0;
        // Seçili sayfanın zemini ve vurgu çizgisi sayfalar arasında kayar; arama
        // sürerken seçili sayfa yok (sonuçlar gösteriliyor).
        let sel = Page::ALL.iter().position(|pg| *pg == self.page).unwrap_or(0) as f32;
        let at = tween::to(tween::key("side"), sel, 16.0);
        let shown = tween::to(tween::key("side-sel"), if self.search.active() { 0.0 } else { 1.0 }, 16.0);
        // Alçak pencerede (ör. 1366×768) öğeler sıklaşır; alttaki düğmeyle çakışmaz.
        let step = ((h - TOP - 58.0) / Page::ALL.len() as f32).clamp(28.0, 42.0);
        let ih = step - 4.0;
        let sr = R::new(10.0, TOP + at * step, SIDEBAR - 20.0, ih);
        p.round(sr, 7.0, 0xFFFFFF, 0.10 * shown);
        let stretch = ((at - sel).abs() * 10.0).min(8.0);
        p.round(R::new(sr.x, sr.y + ih * 0.26 - stretch, 3.0, sr.h - ih * 0.52 + 2.0 * stretch), 1.5, carlui_ui::tone::accent(self.accent), shown);
        for (i, pg) in Page::ALL.iter().enumerate() {
            let r = R::new(10.0, TOP + i as f32 * step, SIDEBAR - 20.0, ih);
            let hv = tween::to(tween::key(("side-h", i)), if self.page != *pg && p.hover(r) { 1.0 } else { 0.0 }, 18.0);
            if hv > 0.0 {
                p.row(r, 0.55 * hv);
            }
            p.glyph(pg.glyph(), R::new(r.x + 10.0, r.y, 24.0, r.h), 15.0, TEXT, 0.9);
            p.text(pg.title(), R::new(r.x + 42.0, r.y, r.w - 50.0, r.h), 13.5, self.page == *pg, TEXT, 0.92, Align::Left);
            if meta::page_has_new(*pg) {
                p.round(R::new(r.right() - 16.0, r.y + r.h / 2.0 - 3.5, 7.0, 7.0), 3.5, carlui_ui::tone::accent(self.accent), 1.0);
            }
            p.hit(r, Act::Page(*pg));
        }
        let r = R::new(10.0, h - 50.0, SIDEBAR - 20.0, 38.0);
        if p.hover(r) {
            p.row(r, 1.0);
        }
        p.glyph('\u{E8E5}', R::new(r.x + 10.0, r.y, 24.0, r.h), 14.0, TEXT, 0.6);
        p.text(carlui_core::t!("Ayar dosyasını aç", "Open settings file"), R::new(r.x + 42.0, r.y, r.w - 50.0, r.h), 12.5, false, TEXT, 0.6, Align::Left);
        p.hit(r, Act::OpenFile);
    }
}

/// Sayfanın animasyon anahtarlarındaki kimliği (arama sonuçları 100).
fn place_of(page: Page) -> u64 {
    Page::ALL.iter().position(|pg| *pg == page).unwrap_or(0) as u64 + 1
}

fn scroll_key(place: u64) -> u64 {
    tween::key(("scroll", place))
}

/// Fare noktası (fiziksel piksel); Windows 10 camında başlık şeridi düşülür.
fn xy(hwnd: HWND, lp: LPARAM) -> (f32, f32) {
    ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32 - carlui_ui::caption::inset(hwnd) as f32)
}

const JUMP_TAG: usize = 0x4A4D;

/// Açık pencereye "şu satıra git" der (WM_COPYDATA, "sayfa\tbaşlık").
unsafe fn send_jump(h: HWND, page: Page, label: &str) {
    let text = format!("{}\t{label}", page.arg());
    let cds = COPYDATASTRUCT { dwData: JUMP_TAG, cbData: text.len() as u32, lpData: text.as_ptr() as _ };
    let _ = SendMessageW(h, WM_COPYDATA, WPARAM(0), LPARAM(&cds as *const _ as isize));
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COPYDATA => {
            let cds = &*(lp.0 as *const COPYDATASTRUCT);
            if cds.dwData != JUMP_TAG || cds.lpData.is_null() {
                return LRESULT(0);
            }
            let bytes = std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
            let text = String::from_utf8_lossy(bytes).into_owned();
            if let Some((pg, label)) = text.split_once('\t').and_then(|(a, b)| Page::from_arg(a).map(|p| (p, b.to_string()))) {
                with_app(|a| {
                    a.jump = Some((pg, label));
                    // Dizin yeniden çıkarılır: satırların yeri o arada değişmiş olabilir.
                    a.meta_ready = false;
                    a.invalidate();
                });
            }
            LRESULT(1)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(hwnd, &mut ps);
            with_app(|a| a.paint().ok());
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            with_app(|a| a.invalidate());
            LRESULT(0)
        }
        WM_TIMER => {
            let _ = KillTimer(hwnd, wp.0);
            with_app(|a| a.invalidate());
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            with_app(|a| {
                let (x, y) = xy(hwnd, lp);
                let pt = (x / a.scale, y / a.scale);
                // Yalnızca sürükleme varsa ya da bir vurgu değişiyorsa çiz; her
                // fare hareketinde bütün pencereyi çizmek GPU'yu boşuna yorar.
                let changed = carlui_ui::paint::hover_changed(&a.hits, a.mouse, pt);
                a.mouse = pt;
                // Fare pencereden çıkınca haber gelsin (açıklama baloncuğu kapansın).
                let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut tme);
                if let Some((f, track)) = a.drag.clone() {
                    f(&mut a.cfg, (a.mouse.0 - track.x) / track.w);
                    a.invalidate();
                } else if changed {
                    a.invalidate();
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            with_app(|a| {
                let (x, y) = xy(hwnd, lp);
                a.mouse = (x / a.scale, y / a.scale);
                match a.hit_at(a.mouse) {
                    Some(act) => a.act(act),
                    // Kayıt sırasında boş yere tıklamak kaydı iptal eder (fare atanamaz).
                    None => {
                        a.stop_recording();
                        a.search.focus = false;
                        a.search.all.clear();
                        info::dismiss();
                        a.invalidate();
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            with_app(|a| {
                // Sürüklerken (fare yakalıyken) konum korunur.
                if a.drag.is_none() {
                    a.mouse = (-1.0, -1.0);
                    a.invalidate();
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            with_app(|a| {
                if a.drag.take().is_some() {
                    let _ = ReleaseCapture();
                    if !std::mem::take(&mut a.drag_live) {
                        a.save();
                    }
                    a.invalidate();
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => {
            with_app(|a| {
                a.stop_recording();
                info::dismiss();
                a.invalidate();
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            with_app(|a| {
                let d = (wp.0 >> 16) as i16 as f32 / 120.0;
                if a.search.active() {
                    a.search.scroll = (a.search.scroll - d * 80.0).clamp(0.0, a.search.max_scroll);
                } else {
                    let max = a.max_scroll.get(&a.page).copied().unwrap_or(0.0);
                    let s = a.scroll.entry(a.page).or_insert(0.0);
                    *s = (*s - d * 80.0).clamp(0.0, max);
                }
                a.invalidate();
            });
            LRESULT(0)
        }
        // Ctrl+A ile seçili yazıda Delete, Geri gibi hepsini siler.
        WM_KEYDOWN if wp.0 == VK_DELETE.0 as usize && with_app(|a| a.text_selected()) == Some(true) => wnd_proc(hwnd, WM_CHAR, WPARAM(0x08), lp),
        WM_CHAR => {
            // Esc önce açık açıklama baloncuğunu kapatır (formu değil).
            if wp.0 == 0x1B && info::dismiss() {
                with_app(|a| a.invalidate());
                return LRESULT(0);
            }
            if with_app(|a| a.input_char(wp.0 as u32) || a.search_char(wp.0 as u32)) == Some(true) {
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wp, lp)
            }
        }
        recorder::WM_APP_KEY => {
            with_app(|a| a.key(wp.0, lp.0 as u32));
            LRESULT(0)
        }
        recorder::WM_APP_UNHOOK => {
            recorder::unhook();
            LRESULT(0)
        }
        WM_APP_RELOAD => {
            with_app(|a| {
                if a.drag.is_none() {
                    if let Some(c) = a.reload.lock().ok().and_then(|mut s| s.take()) {
                        a.cfg = c;
                        carlui_ui::tone::follow_window(&a.cfg.theme, a.hwnd);
                        a.accent = glassmenu::theme_accent(&a.cfg.theme);
                        a.invalidate();
                    }
                }
            });
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if wp.0 & 0xFFFF == 0 {
                // Pencere arkaya geçti: kayıt sürmesin (tuşlar başka uygulamaya ait).
                with_app(|a| {
                    a.stop_recording();
                    a.invalidate();
                });
            } else {
                // Parlaklık bu arada dock panelinden değişmiş olabilir.
                with_app(|a| a.refresh_displays(false));
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_DISPLAYCHANGE => {
            with_app(|a| a.refresh_displays(true));
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_DPICHANGED => {
            with_app(|a| {
                a.scale = (wp.0 & 0xFFFF) as f32 / 96.0;
                a.rt = None;
            });
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let mm = &mut *(lp.0 as *mut MINMAXINFO);
            mm.ptMinTrackSize = POINT { x: 860, y: 560 };
            LRESULT(0)
        }
        WM_DESTROY => {
            with_app(|a| a.stop_recording());
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Yalnızca hata ayıklama derlemesinde: `CARLUI_TEST_WINDOW=x,y,g,y` pencereyi
/// o konumda, odak almadan açar (canlı ekran görüntüsü testi kullanıcının
/// önündeki pencereyi yerinden etmesin). Uygulandıysa `true`.
fn test_window(hwnd: HWND) -> bool {
    if !cfg!(debug_assertions) {
        return false;
    }
    let Some(v) = std::env::var("CARLUI_TEST_WINDOW").ok() else { return false };
    let n: Vec<i32> = v.split(',').filter_map(|s| s.trim().parse().ok()).collect();
    let [x, y, w, h] = n[..] else { return false };
    unsafe {
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    true
}

fn main() -> Result<()> {
    log::init("settings");
    // İlk kurulum karşılaması aynı exe'nin ayrı bir kipi (kendi penceresi ve kilidi).
    if std::env::args().any(|a| a == "--welcome") {
        return welcome::run();
    }
    // Pencere başlığı da doğru dilde çıksın diye ayar en başta okunur.
    let cfg = config::load();
    carlui_ui::tone::follow(&cfg.theme);
    let page = std::env::args().skip_while(|a| a != "--page").nth(1).and_then(|s| Page::from_arg(&s)).unwrap_or(Page::General);
    // `--jump <sayfa> <başlık>`: adadaki aramadan bir ayar satırına git.
    let jump = {
        let v: Vec<String> = std::env::args().skip_while(|a| a != "--jump").skip(1).take(2).collect();
        match v.as_slice() {
            [pg, label] => Page::from_arg(pg).map(|pg| (pg, label.clone())),
            _ => None,
        }
    };
    let page = jump.as_ref().map_or(page, |j| j.0);
    // `--index`: arama dizinini (settings-index.txt) yazıp çık; pencere açılmaz.
    let index_only = std::env::args().any(|a| a == "--index");
    // Dizin ve görüntü kipleri açık pencereyle yarışmaz: kilit almaz (yoksa
    // açık ayar penceresi öne gelir ve görüntü çıkmaz).
    let lockless = index_only || std::env::var_os("CARLUI_SNAPSHOT").is_some();
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _m = if lockless { None } else { Some(CreateMutexW(None, true, w!("Local\\CarlUI.Settings"))) };
        if !lockless && GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(h) = FindWindowW(CLASS, None) {
                if let Some((pg, label)) = &jump {
                    send_jump(h, *pg, label);
                }
                carlui_ui::place::reveal(h);
            }
            return Ok(());
        }
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let icon = LoadIconW(inst, PCWSTR(1 as _)).or_else(|_| LoadIconW(None, IDI_APPLICATION))?;
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc),
            hInstance: inst,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: icon,
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let dpi = GetDpiForSystem().max(96) as f32 / 96.0;
        // Küçük ekranda (ör. 1366×768, %125) pencere çalışma alanına sığdırılır.
        let mut wa = windows::Win32::Foundation::RECT::default();
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut wa as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_err() {
            wa = windows::Win32::Foundation::RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN), bottom: GetSystemMetrics(SM_CYSCREEN) };
        }
        let (aw, ah) = (wa.right - wa.left, wa.bottom - wa.top);
        let (ww, wh) = (((1040.0 * dpi) as i32).min(aw - 16), ((740.0 * dpi) as i32).min(ah - 16));
        let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, &HSTRING::from(carlui_core::t!("CarlUI Ayarları", "CarlUI Settings")), WS_OVERLAPPEDWINDOW, wa.left + (aw - ww) / 2, wa.top + (ah - wh) / 2, ww, wh, None, None, inst, None)?;
        let test = lockless || std::env::var_os("CARLUI_TEST_WINDOW").is_some();
        let show = if test { SW_SHOW } else { carlui_ui::place::restore(hwnd, "settings", true) };
        let on = i32::from(!carlui_ui::tone::light());
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as _, 4);
        carlui_ui::tone::caption(hwnd);
        carlui_ui::tone::glass_frame(hwnd);

        let reload: Arc<Mutex<Option<Config>>> = Arc::default();
        {
            let slot = reload.clone();
            let h = hwnd.0 as isize;
            config::watch(move |c| {
                if let Ok(mut s) = slot.lock() {
                    *s = Some(c);
                }
                let _ = PostMessageW(HWND(h as _), WM_APP_RELOAD, WPARAM(0), LPARAM(0));
            });
        }
        let app = App {
            hwnd,
            rt: None,
            factory: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
            fonts: Fonts::new()?,
            scale: GetDpiForWindow(hwnd).max(96) as f32 / 96.0,
            mouse: (-1.0, -1.0),
            hits: Vec::new(),
            accent: glassmenu::system_accent(),
            cfg,
            page,
            recording: None,
            error: None,
            notice: None,
            scroll: HashMap::new(),
            max_scroll: HashMap::new(),
            drag: None,
            drag_live: false,
            reload,
            saved: None,
            input: None,
            fetching: Arc::default(),
            ai_error: None,
            looks: pages::looks::State::load(),
            search: find::Search::new(),
            flash: None,
            meta_ready: false,
            jump,
            index_only,
            snap: None,
        };
        if let Some(dir) = std::env::var_os("CARLUI_SNAPSHOT") {
            APP.with(|a| *a.borrow_mut() = Some(app));
            let r = with_app(|a| snapshot::run(a, std::path::Path::new(&dir))).unwrap_or(Ok(()));
            let app = APP.with(|a| a.borrow_mut().take());
            drop(app);
            let _ = DestroyWindow(hwnd);
            return r;
        }
        tween::enable();
        APP.with(|a| *a.borrow_mut() = Some(app));
        if index_only {
            with_app(|a| a.paint().ok());
            pages::dock_live_photo::render_target_changed();
            pages::dock_live_thumbs::render_target_changed();
            let app = APP.with(|a| a.borrow_mut().take());
            drop(app);
            let _ = DestroyWindow(hwnd);
            return Ok(());
        }
        if !test_window(hwnd) {
            let _ = ShowWindow(hwnd, show);
            let _ = SetForegroundWindow(hwnd);
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // Son kaydırıcı değeri monitöre ulaşmadan süreç bitmesin.
        carlui_core::displays::finish(std::time::Duration::from_millis(500));
        // Direct2D hedefi (ve D3D aygıtı) süreç kapanmadan bırakılır; ana iş
        // parçacığının thread_local'i çıkışta düşürülmez. Açık kalınca Windows
        // 10'da (ör. NVIDIA sürücüsüyle) kapanış takılıp 0x87A (2170) hatası
        // veriyordu. Kurucudaki düzeltmenin aynısı.
        pages::dock_live_photo::render_target_changed();
        pages::dock_live_thumbs::render_target_changed();
        let app = APP.with(|a| a.borrow_mut().take());
        drop(app);
    }
    Ok(())
}
