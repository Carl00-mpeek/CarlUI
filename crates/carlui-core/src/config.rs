//! Bu modül "tüm ayarlar tek yerde ve yeniden başlatmadan uygulansın" sorununu
//! çözüyor: tüm modüllerin ayarları tek bir `%APPDATA%\CarlUI\config.toml`
//! dosyasındadır. Dosya değişince bir izleyici iş parçacığı (Windows dosya
//! değişikliği bildirimiyle, yoklamasız) yeni ayarı okuyup geri çağırır.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;
use windows::Win32::{
    Foundation::{HANDLE, WAIT_OBJECT_0},
    Storage::FileSystem::{
        FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
        FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
    },
    System::Threading::{WaitForSingleObject, INFINITE},
};

pub use crate::ai::AiConfig;
pub use crate::theme::{Palette, ThemeMode};
pub use crate::record::RecordConfig;
pub use crate::tools::{exe_listed, CaseKind, ColorFormat, ExpandTrigger, RenameConfig, RenameMode, Snippet, ToolsConfig};

mod corners;
mod dock;
mod island;
mod modules;
mod shortcuts;
pub use corners::*;
pub use dock::*;
pub use island::*;
pub use modules::*;
pub use shortcuts::*;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Config {
    pub general: GeneralConfig,
    pub theme: ThemeConfig,
    pub dock: DockConfig,
    pub clock: ClockConfig,
    pub island: IslandConfig,
    pub notify: NotifyConfig,
    pub launcher: LauncherConfig,
    pub shortcuts: ShortcutsConfig,
    pub clipboard: ClipboardConfig,
    pub game: GameConfig,
    pub stats: StatsConfig,
    pub cursor: CursorConfig,
    pub download: DownloadConfig,
    pub alerts: AlertsConfig,
    pub vault: VaultConfig,
    pub tools: ToolsConfig,
    /// Alan kaydı; eski sürümlerin `[replay]` bölümü de okunur.
    #[serde(alias = "replay")]
    pub record: RecordConfig,
    pub taskmgr: TaskmgrConfig,
    pub shots: ShotsConfig,
    pub ai: AiConfig,
    /// Pencere köşeleri ve kenar boşluğu.
    pub corners: CornersConfig,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct LauncherConfig {
    pub enabled: bool,
    /// Kullanıcı klasörlerinde dosya adı araması.
    pub file_search: bool,
    /// Döviz çevirisi (internetten günlük kur alır).
    pub currency: bool,
    /// Bağlantı yapıştırınca "İndir" önerisi: ada ilerlemeyi gösterir.
    pub download_manager: bool,
    /// Web araması adresi; `{q}` aranan metinle değişir.
    pub web_search: String,
    /// `wp ad mesaj` kişilerle eşleşsin mi? Kapalıysa ya da kişi yoksa `wp` yalnızca WhatsApp'ı açar.
    pub whatsapp_contacts: bool,
    /// `@wp` kişileri: ad → telefon (ülke koduyla, ör. "905551234567"); rehberden (.vcf) içe aktarılır.
    pub whatsapp: std::collections::BTreeMap<String, String>,
    /// Ayarlardaki "+" ile eklenen arama motorları: ad → adres (`{q}` ile).
    pub engines: std::collections::BTreeMap<String, String>,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            file_search: true,
            currency: true,
            download_manager: true,
            web_search: "https://www.google.com/search?q={q}".into(),
            whatsapp_contacts: false,
            whatsapp: Default::default(),
            engines: Default::default(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct GeneralConfig {
    /// Dock çalışırken yerel Windows görev çubuğunu gizle.
    pub hide_taskbar: bool,
    /// Üst bildirim alanının gösterileceği monitör (0 = ana monitör).
    pub top_monitor: u32,
    /// Windows oturumu açılınca CarlUI'yi hemen başlat.
    pub start_with_windows: bool,
    /// Arayüz dili: "auto" (Windows'un diline göre), "tr" ya da "en".
    pub language: String,
    /// Günde bir kez GitHub'da yeni sürüm var mı diye bak, varsa bildir.
    pub check_updates: bool,
    /// Karşılama akışı gösterildi mi. Alan yoksa (eski ayar) `true` sayılır:
    /// yükseltenler karşılamayı görmez; yalnızca `Config::fresh` false yazar.
    pub welcomed: bool,
    /// Düşük bellek kipi: dock ve ada ekran kartı yerine CPU ile (WARP)
    /// çizer. Süreç başına ~45 MB daha az bellek; çizim biraz daha yavaş.
    pub low_memory: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self { hide_taskbar: true, top_monitor: 0, start_with_windows: true, language: "auto".into(), check_updates: true, welcomed: true, low_memory: false }
    }
}

impl Config {
    /// Gerçekten ilk kurulumda yazılan ayar: önerilen başlangıç görünümü +
    /// karşılama bekliyor. Struct varsayılanları değişmez: onlar eski
    /// dosyalarda eksik kalan alanları doldurur, yükseltenin ayarı kaymasın.
    /// Kasa ve imleç varsayılanında kalır; Carl Dosyalar seçicisi kapalı gelir.
    pub fn fresh() -> Self {
        let mut c = Self::default();
        c.general.welcomed = false;

        // Tema rengi mavi (buz mavisi paleti).
        c.theme.palette = Palette::IceBlue;

        let d = &mut c.dock;
        d.separators = false;
        d.taskbar = true;
        d.taskbar_size = TaskbarSize::Compact;
        d.stacks = vec!["quick".into()];
        d.icon_size = 29.0;
        d.bottom_margin = 3.0;
        d.behavior = DockBehavior::Intellihide;
        d.show_search = false;
        d.downloads_stack = false;
        d.live.pet = "lizard".into();
        d.live.scene = crate::live::LiveScene::Clouds;
        d.live.frost = true;

        c.clock = ClockConfig { mode: ClockMode::WhenAppActive, hour: HourFormat::H12, date: DateFormat::Hidden, hub_date: DateFormat::Hidden };
        c.island.top_margin = 2.0;
        c.island.hide_over_maximized = true;
        c.island.media_tint = false;
        c.island.style = IslandStyle::Card;

        c.stats.cpu_temp = false;
        c.stats.gpu_temp = false;
        c.stats.ram = false;
        // Mikrofon ve kamera kullanım göstergesi kapalı.
        c.stats.privacy = false;

        let dl = &mut c.download;
        (dl.name, dl.percent, dl.size, dl.speed, dl.eta, dl.others, dl.sort) = (false, false, false, false, false, false, false);

        c.shots.select_in_fullscreen = true;
        c.tools.dialog_button = false;
        c.tools.dialog_direct = false;
        c
    }

    /// Karşılama akışı açılmalı mı (yalnızca ilk kurulum, bir kez).
    pub fn needs_welcome(&self) -> bool {
        !self.general.welcomed
    }
}

#[cfg(test)]
#[path = "config_welcome_tests.rs"]
mod welcome_tests;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct ThemeConfig {
    pub palette: Palette,
    /// 0 = çok saydam, 1 = koyu ve yoğun cam.
    pub glass_density: f32,
    /// Köşe yuvarlaklığı çarpanı (1.0 = varsayılan).
    pub corner_radius: f32,
    /// Animasyon hızı çarpanı (1.0 = varsayılan, 2.0 = iki kat hızlı).
    pub animation_speed: f32,
    /// Koyu, açık ya da Windows'u izle.
    pub mode: ThemeMode,
    /// Vurgu renginin kaynağı: palet, özel renk ya da duvar kâğıdı.
    pub accent_source: AccentSource,
    /// Özel vurgu rengi ("#RRGGBB"); boş ya da bozuksa palete düşülür.
    pub custom_accent: String,
    /// Duvar kâğıdından hesaplanan renk ("#RRGGBB"). Yalnızca ana süreç
    /// (carlui.exe) yazar; boşsa (okunamadı, tek renksiz resim) palete düşülür.
    pub wallpaper_accent: String,
    /// Hareketi azalt: animasyonlar kapalı ya da anında biter.
    pub reduce_motion: bool,
    /// Cam yüzeylerin üstünden aşağı sönen parlaklık (varsayılan kapalı: düz cam).
    pub gloss: bool,
}

/// Vurgu renginin nereden geldiği.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum AccentSource {
    #[default]
    Palette,
    Custom,
    Wallpaper,
}

impl ThemeConfig {
    /// Açık tema mı kullanılmalı (Sistem seçiliyse Windows uygulama temasına bakar).
    pub fn is_light(&self) -> bool {
        match self.mode {
            ThemeMode::Dark => false,
            ThemeMode::Light => true,
            ThemeMode::System => !crate::quick::dark_mode(),
        }
    }

    /// Süre çarpanı: 1 = varsayılan, küçük = hızlı, 0 = hareket azaltılmış
    /// (animasyonlar anında biter).
    pub fn motion_scale(&self) -> f32 {
        if self.reduce_motion {
            0.0
        } else {
            1.0 / self.animation_speed.clamp(0.25, 3.0)
        }
    }

    /// Koyu temadaki vurgu degradesi (iki uç). Özel/duvar kâğıdı rengi
    /// okunaklılık için sınırlanır; okunamazsa seçili palete düşülür.
    pub fn accent_pair(&self) -> (crate::theme::Rgba, crate::theme::Rgba) {
        let from = match self.accent_source {
            AccentSource::Palette => None,
            AccentSource::Custom => crate::accent::parse_hex(&self.custom_accent),
            AccentSource::Wallpaper => crate::accent::parse_hex(&self.wallpaper_accent),
        };
        match from {
            Some(c) => crate::accent::derive(c),
            None => self.palette.accent(),
        }
    }
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            palette: Palette::Logo,
            glass_density: 0.5,
            corner_radius: 1.0,
            animation_speed: 1.0,
            mode: ThemeMode::Dark,
            accent_source: AccentSource::Palette,
            custom_accent: String::new(),
            wallpaper_accent: String::new(),
            reduce_motion: false,
            gloss: false,
        }
    }
}

/// `%NAME%` biçimindeki ortam değişkenlerini açar.
pub fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match std::env::var(name) {
                    Ok(v) => out.push_str(&v),
                    Err(_) => out.push_str(&rest[start..start + end + 2]),
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Ayarları okur. Dosya yoksa varsayılanları yazar; bozuksa varsayılanlarla
/// devam eder ama dosyanın üzerine yazmaz (kullanıcının düzenlemesi kaybolmasın).
pub fn load() -> Config {
    load_checked().unwrap_or_default()
}

/// `load` gibi; ama dosya var olup okunamıyorsa ya da bozuksa `None` döner.
/// Çağıran son bilinen ayarla devam etmeli.
pub fn load_checked() -> Option<Config> {
    let cfg = read()?;
    crate::lang::apply(&cfg.general.language);
    Some(cfg)
}

/// Dosyayı okur. Yalnızca dosya gerçekten yoksa varsayılanları yazar; geçici
/// hatalarda (paylaşım ihlali, erişim reddi) birkaç kez dener, olmazsa hiçbir
/// şey yazmadan `None` döner — kullanıcının ayarları sıfırlanmasın.
fn read() -> Option<Config> {
    let path = crate::paths::config_file();
    let mut tries = 0;
    loop {
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                return match toml::from_str(text.trim_start_matches('\u{feff}')) {
                    Ok(cfg) => Some(cfg),
                    Err(e) => {
                        crate::warn!("config.toml bozuk, dosyaya dokunulmadı: {e}");
                        None
                    }
                };
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // Dosya hiç yok: ilk kurulum, karşılama bekliyor.
                let cfg = Config::fresh();
                save(&cfg);
                return Some(cfg);
            }
            Err(e) => {
                tries += 1;
                if tries >= 5 {
                    crate::warn!("config.toml okunamadı ({e}), dosyaya dokunulmadı");
                    return None;
                }
                std::thread::sleep(Duration::from_millis(40 * tries));
            }
        }
    }
}

/// Dosyadaki güncel ayarı okuyup `f` ile değiştirir ve kaydeder. Başka bir
/// sürecin (ör. ayarlar penceresi) bu arada yazdığı bölümler korunur.
/// Dosya okunamıyorsa yazmaz ve `None` döner.
pub fn update(f: impl FnOnce(&mut Config)) -> Option<Config> {
    let mut cfg = read()?;
    f(&mut cfg);
    save(&cfg);
    Some(cfg)
}

/// Ayarları TOML metnine çevirir (dışa aktarma için).
pub fn to_text(cfg: &Config) -> Option<String> {
    toml::to_string_pretty(cfg).ok()
}

/// Dışa aktarılmış ayar metnini okur; bozuksa hatayı döner (mevcut ayar korunur).
pub fn from_text(text: &str) -> Result<Config, String> {
    toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
}

/// Bu süreç ayar dosyasına yazmasın (bkz. `read_only`).
static READ_ONLY: AtomicBool = AtomicBool::new(false);

/// Bundan sonra bu süreç ayar dosyasına hiç yazmaz; `update` değişikliği yalnız
/// döndürür. Deneme dock'u ve deneme adası kullanıcının ayarını değiştirmesin diye.
pub fn read_only() {
    READ_ONLY.store(true, Relaxed);
}

pub fn save(cfg: &Config) {
    if READ_ONLY.load(Relaxed) {
        return;
    }
    let path = crate::paths::config_file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match toml::to_string_pretty(cfg) {
        // Önce geçici dosyaya yaz, sonra taşı: izleyiciler yarım dosya görmesin.
        Ok(text) => {
            // Geçici ad sürece özel: aynı anda yazan iki süreç birbirinin dosyasını ezmesin.
            let tmp = path.with_extension(format!("toml.{}.tmp", std::process::id()));
            let written = std::fs::File::create(&tmp).and_then(|mut f| {
                use std::io::Write;
                f.write_all(text.as_bytes())?;
                f.sync_all()
            });
            match written {
                Ok(()) => {
                    if let Err(e) = std::fs::rename(&tmp, &path) {
                        crate::error!("config.toml yerine konamadı: {e}");
                        let _ = std::fs::remove_file(&tmp);
                    }
                }
                Err(e) => {
                    crate::error!("config.toml yazılamadı: {e}");
                    let _ = std::fs::remove_file(&tmp);
                }
            }
        }
        Err(e) => crate::error!("config.toml yazılamadı: {e}"),
    }
}

/// Ayar dosyası değiştiğinde `on_change`'i yeni ayarla çağıran bir iş parçacığı başlatır.
/// Yalnızca içerik gerçekten değiştiyse çağırır.
pub fn watch(mut on_change: impl FnMut(Config) + Send + 'static) {
    std::thread::Builder::new()
        .name("config-watch".into())
        .spawn(move || {
            let path = crate::paths::config_file();
            let Some(dir) = path.parent().map(|d| d.to_path_buf()) else { return };
            let _ = std::fs::create_dir_all(&dir);
            let mut last = load();
            let wide: Vec<u16> = dir.as_os_str().to_string_lossy().encode_utf16().chain([0]).collect();
            unsafe {
                let Ok(h): Result<HANDLE, _> = FindFirstChangeNotificationW(
                    windows::core::PCWSTR(wide.as_ptr()),
                    false,
                    FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME,
                ) else {
                    crate::error!("ayar izleyicisi başlatılamadı");
                    return;
                };
                while WaitForSingleObject(h, INFINITE) == WAIT_OBJECT_0 {
                    // Editörler dosyayı birkaç adımda yazar; kısa bir bekleme ile birleştir.
                    std::thread::sleep(Duration::from_millis(150));
                    // Okunamıyor ya da bozuksa son geçerli ayarla devam et.
                    let Some(cfg) = load_checked() else {
                        if FindNextChangeNotification(h).is_err() {
                            break;
                        }
                        continue;
                    };
                    if cfg != last {
                        crate::info!("ayarlar yeniden yüklendi");
                        last = cfg.clone();
                        on_change(cfg);
                    }
                    if FindNextChangeNotification(h).is_err() {
                        break;
                    }
                }
                let _ = FindCloseChangeNotification(h);
            }
        })
        .ok();
}
