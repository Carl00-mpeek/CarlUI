//! Bu modül "tüm ayarlar tek yerde ve yeniden başlatmadan uygulansın" sorununu
//! çözüyor: tüm modüllerin ayarları tek bir `%APPDATA%\CarlUI\config.toml`
//! dosyasındadır. Dosya değişince bir izleyici iş parçacığı (Windows dosya
//! değişikliği bildirimiyle, yoklamasız) yeni ayarı okuyup geri çağırır.

use serde::{Deserialize, Serialize};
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
}

/// Ekran görüntüsü (adadaki düzenleyici; kısayol: `shortcuts.screenshot`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct ShotsConfig {
    /// Enter'a basınca (ve özel tam ekran oyunda) ne yapılır.
    pub action: ShotAction,
    /// Dosya adı şablonu; `{tarih}`/`{date}` ve `{saat}`/`{time}` yer tutucuları. Boşsa "Ekran görüntüsü {tarih} {saat}".
    pub name: String,
    pub format: ShotFormat,
    /// Deneysel: özel tam ekran oyunda da alan seçme düzenleyicisi açılsın
    /// (kapalıyken ekran doğrudan alınır). Gerçek özel tam ekranda oyun
    /// simge durumuna düşebilir ya da düzenleyici görünmeyebilir.
    pub select_in_fullscreen: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ShotAction {
    #[default]
    Copy,
    Save,
    Both,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ShotFormat {
    #[default]
    Png,
    Jpg,
}

impl ShotsConfig {
    /// Şablondan dosya adı (uzantısız); dosya adında geçersiz karakterler `_` olur.
    pub fn file_name(&self, date: &str, time: &str) -> String {
        let tpl = if self.name.trim().is_empty() { crate::t!("Ekran görüntüsü {tarih} {saat}", "Screenshot {date} {time}") } else { self.name.trim() };
        let s = tpl.replace("{tarih}", date).replace("{date}", date).replace("{saat}", time).replace("{time}", time);
        let s: String = s.chars().map(|c| if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() { '_' } else { c }).collect();
        let s = s.trim().trim_end_matches('.').to_string();
        if s.is_empty() { "Screenshot".into() } else { s }
    }
}

/// Görev yöneticisi (`carlui-taskmgr.exe`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct TaskmgrConfig {
    /// Grafiklerin gösterdiği süre (saniye; 60 ya da 300). Saniyede bir örnek alınır.
    pub history_secs: u32,
}

impl Default for TaskmgrConfig {
    fn default() -> Self {
        Self { history_secs: 60 }
    }
}

/// Carl Vault (yerel şifreli kasa, `carlui-vault.exe`; kısayol: `shortcuts.vault`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct VaultConfig {
    /// Bu kadar dakika boyunca klavye/fare kullanılmazsa kasa kilitlenir (en az 1).
    pub auto_lock_minutes: u32,
    /// Bilgisayar uykuya geçerken ya da oturum kilitlenirken kilitle.
    pub lock_on_sleep: bool,
    /// Kopyalanan alan bu kadar saniye sonra panodan silinir (hâlâ oradaysa). 0 = silinmez.
    pub clear_clipboard_seconds: u64,
    /// Kasa penceresi ekran görüntülerinde ve ekran paylaşımında görünmesin.
    pub hide_from_capture: bool,
    /// Kopyalanan alan panoya değer yerine tek kullanımlık belirteç olarak konur;
    /// değer yalnızca CarlUI panosundan (Win+V) seçilince hedef pencereye yazılır.
    /// Kapalıysa değer doğrudan panoya konur (eski davranış).
    pub token_paste: bool,
    /// Tarayıcı eklentisi giriş sayfalarını kasadan doldurabilsin (kullanıcı
    /// eklentide kaydı seçince; yalnızca adresi uyan kayıtlar).
    pub browser_fill: bool,
    /// Masaüstü uygulamalarının (Steam, Discord…) giriş ekranında "Vault"
    /// düğmesi görünsün; tıklanınca kasa bağlı kaydı uygulamaya yazar.
    pub app_fill: bool,
    /// Pano belirtecinin geçerlilik süresi (saniye, 15-300).
    pub token_seconds: u32,
    /// Kasa Windows Hello (yüz, parmak izi, PIN) ile açılabilsin; Hello yoksa gizlenir.
    pub windows_hello: bool,
}

impl VaultConfig {
    /// Belirteç ömrü milisaniye; ayar dosyasındaki uç değerler sınırlanır.
    pub fn token_ms(&self) -> i64 {
        self.token_seconds.clamp(15, 300) as i64 * 1000
    }
}

impl Default for VaultConfig {
    fn default() -> Self {
        Self { auto_lock_minutes: 5, lock_on_sleep: true, clear_clipboard_seconds: 30, hide_from_capture: true, token_paste: true, browser_fill: true, app_fill: true, token_seconds: 60, windows_hello: true }
    }
}

/// Sıcaklık ve disk uyarıları: sınır aşılınca adada bildirim.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct AlertsConfig {
    /// CPU sıcaklığı (°C); yalnızca CarlUI Sensors çalışıyorsa okunur.
    pub cpu: bool,
    pub cpu_temp: u32,
    /// GPU sıcaklığı (°C; NVIDIA).
    pub gpu: bool,
    pub gpu_temp: u32,
    /// SSD/disk sıcaklığı (°C).
    pub disk: bool,
    pub disk_temp: u32,
    /// Bir sürücüde (C:, D: …) boş alan bu yüzdenin altına inince.
    pub space: bool,
    pub space_pct: u32,
}

impl Default for AlertsConfig {
    fn default() -> Self {
        Self { cpu: true, cpu_temp: 90, gpu: true, gpu_temp: 85, disk: true, disk_temp: 70, space: true, space_pct: 10 }
    }
}

/// Adanın indirme hapında hangi bilgiler görünsün.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct DownloadConfig {
    pub name: bool,
    pub percent: bool,
    /// İnen / toplam ("1,2 GB / 3,5 GB").
    pub size: bool,
    pub speed: bool,
    /// Kalan süre ("2 dk kaldı").
    pub eta: bool,
    /// Başka programların (Steam, Epic, torrent…) indirmeleri: ağ alımı ve
    /// disk yazımından tahmin edilir.
    pub others: bool,
}

impl Default for DownloadConfig {
    fn default() -> Self {
        Self { name: true, percent: true, size: true, speed: true, eta: true, others: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CursorStyle {
    /// Renkli degrade, beyaz kenar, isteğe bağlı ışıma.
    Neon,
    /// Koyu (ya da seçilen renkte) gövde, kalın kontrast kenar.
    Ink,
    /// Yumuşak: kenarsız, yuvarlak köşeli düz gövde ve yumuşak gölge.
    Soft,
    /// Zen: gümüş metalik gövde, mürekkep dalgası ve sakura; ışıma rengi seçilir.
    Zen,
}

/// CarlUI imleci (ok + bağlantı eli). Çalışırken Windows'un imleçlerinin yerine
/// geçer; kapanınca kullanıcının kendi şeması geri gelir (bkz. `cursor`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct CursorConfig {
    pub enabled: bool,
    pub style: CursorStyle,
    /// Neon rengi (#rrggbb).
    pub color: String,
    /// Mürekkep gövde rengi (#rrggbb).
    pub ink_color: String,
    /// Yumuşak gövde rengi (#rrggbb).
    pub soft_color: String,
    /// Zen ışıma rengi (#rrggbb).
    pub zen_color: String,
    /// Neon / Zen ışıması.
    pub glow: bool,
    /// Dış kenar rengi: "auto" (gövdeye göre beyaz/koyu) ya da #rrggbb.
    pub edge: String,
    /// Boyut çarpanı; Windows'un imleç boyutuna (erişilebilirlik × ölçek) uygulanır.
    pub scale: f32,
    /// Fare hızlıca sallanınca imleç bir an büyür (bulmak kolaylaşsın). CarlUI
    /// imleci kapalıyken de çalışır.
    pub shake: bool,
    /// Tıklayınca imleç bir an küçülüp geri büyür. CarlUI imleci kapalıyken de çalışır.
    pub click: bool,
}

impl Default for CursorConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            style: CursorStyle::Neon,
            color: "#ff4fd8".into(),
            ink_color: "#1c1c22".into(),
            soft_color: "#f7f7f8".into(),
            zen_color: "#bcd6ff".into(),
            glow: true,
            edge: "auto".into(),
            scale: 0.75,
            shake: true,
            click: true,
        }
    }
}

impl CursorConfig {
    /// Seçili stilin renk ayarı.
    pub fn style_color(&self) -> &str {
        match self.style {
            CursorStyle::Neon => &self.color,
            CursorStyle::Ink => &self.ink_color,
            CursorStyle::Soft => &self.soft_color,
            CursorStyle::Zen => &self.zen_color,
        }
    }
}

/// Adanın üstüne gelince açılan küçük sistem göstergesi: hangileri görünsün.
/// Hepsi kapalıysa ada üzerine gelince genişlemez.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct StatsConfig {
    pub cpu_temp: bool,
    pub gpu_temp: bool,
    pub ram: bool,
    /// Fare adanın üstünde bu kadar ms kalınca genişler.
    pub hover_ms: u32,
}

impl Default for StatsConfig {
    fn default() -> Self {
        Self { cpu_temp: true, gpu_temp: true, ram: true, hover_ms: 350 }
    }
}

/// Pano geçmişi (adada açılır, kısayol: `shortcuts.clipboard`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct ClipboardConfig {
    pub enabled: bool,
    /// En fazla bu kadar kayıt tutulur (sabitlenenler hariç silinir).
    pub max_items: usize,
    /// Enter: seçileni önceki pencereye yapıştır. Kapalıysa yalnızca panoya kopyalar.
    pub paste_on_enter: bool,
    /// Şifre/anahtar gibi görünen kopyalar bu kadar saniye sonra geçmişten
    /// silinir (sabitlenenler kalır). 0 = silinmez, yalnızca maskelenir.
    pub secret_seconds: u64,
    /// Kopyalanan görseller de geçmişe kaydedilsin.
    pub images: bool,
    /// Bundan büyük görseller (MB) kaydedilmez.
    pub max_image_mb: u32,
    /// Bu uygulamalardan (exe adı) kopyalananlar geçmişe girmez.
    pub excluded_apps: Vec<String>,
    /// Kartın üstünde bu kadar durunca önizleme açılır (ms).
    pub hover_ms: u32,
    /// Silinen kaydı geri alma süresi (ms).
    pub undo_ms: u32,
}

impl Default for ClipboardConfig {
    fn default() -> Self {
        Self { enabled: true, max_items: 200, paste_on_enter: true, secret_seconds: 60, images: true, max_image_mb: 25, excluded_apps: Vec::new(), hover_ms: 550, undo_ms: 6000 }
    }
}

/// Tüm genel kısayollar tek yerde. Boş metin = kapalı. Geçersiz değer
/// (sol tık, değiştiricisiz tek tuş, Windows'un temel kısayolu …) gelirse
/// varsayılan kullanılır ve loga yazılır; bkz. `keys` modülü.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct ShortcutsConfig {
    /// Aramayı aç/kapat, ör. "Ctrl+Space", "Alt+Space", "Ctrl+Shift+K".
    pub search: String,
    /// Windows tuşuna tek başına basınca ne açılsın: CarlUI menüsü, arama ya da Windows'un Başlat menüsü.
    pub win_key: WinKey,
    /// Dock'taki 1.–9. uygulamayı açan değiştirici: "Win" → Win+1…9, "Ctrl+Alt" → Ctrl+Alt+1…9.
    pub app_numbers: String,
    /// Pano geçmişini aç/kapat, ör. "Win+V" (Windows'un kendi pano geçmişinin yerine), "Ctrl+Shift+V".
    pub clipboard: String,
    /// Bölgesel ekran görüntüsü, ör. "Alt+X", "PrintScreen", "Win+Shift+S".
    pub screenshot: String,
    /// Dönüştürücü: yalnızca değiştiriciler, birlikte basılıp bırakılınca açılır (ör. "Win+Alt").
    pub converter: String,
    /// Carl Vault penceresini aç, ör. "Ctrl+Alt+P".
    pub vault: String,
    /// Renk seçici (ekrandan renk al); varsayılan boş = kapalı.
    pub color_picker: String,
    /// Toplu yeniden adlandırma (yalnızca Gezgin/masaüstü öndeyken).
    pub rename: String,
    /// Disk alanı analizörü; varsayılan boş = kapalı.
    pub disk: String,
    /// Dosya kilidi açıcı: Gezgin'de seçili öğeyi kimin tuttuğunu gösterir.
    pub unlock: String,
    /// Pencere düzenleri penceresi: kaydet ve uygula.
    pub layouts: String,
    /// Süren alan kaydını durdurur.
    pub record_stop: String,
    /// Sesle yazma (dikte): bas, konuş, yeniden bas; metin imlecin olduğu yere yazılır.
    pub dictate: String,
    /// Sesli okuma: seçili metni (yoksa panodakini) okur; yeniden basınca susar.
    pub speak: String,
    /// Sesli asistan: basılı tut, komutu söyle, bırak ("YouTube'u aç", "sesi 30 yap").
    pub assist: String,
    /// Çark dock: basılı tutunca imlecin çevresinde uygulamalar açılır
    /// (yalnızca dock ayarlarında çark açıksa). Varsayılan yan fare tuşu.
    pub radial: String,
}

impl Default for ShortcutsConfig {
    fn default() -> Self {
        Self {
            search: "Ctrl+Space".into(),
            win_key: WinKey::Menu,
            app_numbers: "Win".into(),
            clipboard: "Win+V".into(),
            screenshot: "Alt+X".into(),
            converter: "Win+Alt".into(),
            vault: "Ctrl+Alt+P".into(),
            color_picker: String::new(),
            rename: "Ctrl+Shift+R".into(),
            disk: String::new(),
            unlock: "Ctrl+Alt+U".into(),
            layouts: "Ctrl+Alt+L".into(),
            record_stop: "Ctrl+Alt+R".into(),
            dictate: "Ctrl+Alt+D".into(),
            speak: "Ctrl+Alt+S".into(),
            assist: "Ctrl+Alt+A".into(),
            radial: "Mouse5".into(),
        }
    }
}

impl ShortcutsConfig {
    /// Ekran görüntüsü kısayolu (kapalıysa None).
    pub fn screenshot_combo(&self) -> Option<crate::keys::Combo> {
        if self.screenshot.trim().is_empty() {
            return None;
        }
        crate::keys::parse_combo(&self.screenshot).or_else(|e| {
            crate::warn!("ekran görüntüsü kısayolu '{}' kullanılamaz: {e}; varsayılan (Alt+X) kullanılıyor", self.screenshot);
            crate::keys::parse_combo(&Self::default().screenshot)
        }).ok()
    }

    /// Dönüştürücü değiştiricileri (kapalıysa None). Shift'li ya da tek Win olamaz.
    pub fn converter_mods(&self) -> Option<crate::keys::Mods> {
        if self.converter.trim().is_empty() {
            return None;
        }
        crate::keys::parse_mods(&self.converter)
            .and_then(|m| {
                let n = [m.ctrl, m.alt, m.shift, m.win].iter().filter(|b| **b).count();
                if n < 2 { Err(t!("en az iki değiştirici gerekli (tek başına Win/Alt başka işlere ait)", "at least two modifiers needed (Win/Alt alone are taken)").to_string()) } else { Ok(m) }
            })
            .or_else(|e| {
                crate::warn!("dönüştürücü kısayolu '{}' kullanılamaz: {e}; varsayılan (Win+Alt) kullanılıyor", self.converter);
                crate::keys::parse_mods("Win+Alt")
            })
            .ok()
    }

    /// Pano kısayolu (kapalıysa None).
    pub fn clipboard_combo(&self) -> Option<crate::keys::Combo> {
        if self.clipboard.trim().is_empty() {
            return None;
        }
        crate::keys::parse_combo(&self.clipboard).or_else(|e| {
            crate::warn!("pano kısayolu '{}' kullanılamaz: {e}; varsayılan (Win+V) kullanılıyor", self.clipboard);
            crate::keys::parse_combo(&Self::default().clipboard)
        }).ok()
    }

    /// Arama kısayolu (kapalıysa None).
    pub fn search_combo(&self) -> Option<crate::keys::Combo> {
        if self.search.trim().is_empty() {
            return None;
        }
        crate::keys::parse_combo(&self.search).or_else(|e| {
            crate::warn!("arama kısayolu '{}' kullanılamaz: {e}; varsayılan (Ctrl+Space) kullanılıyor", self.search);
            crate::keys::parse_combo(&Self::default().search)
        }).ok()
    }

    /// Carl Vault kısayolu (kapalıysa None).
    pub fn vault_combo(&self) -> Option<crate::keys::Combo> {
        if self.vault.trim().is_empty() {
            return None;
        }
        crate::keys::parse_combo(&self.vault).or_else(|e| {
            crate::warn!("Vault kısayolu '{}' kullanılamaz: {e}; varsayılan (Ctrl+Alt+P) kullanılıyor", self.vault);
            crate::keys::parse_combo(&Self::default().vault)
        }).ok()
    }

    /// Çark dock kısayolu (kapalıysa ya da geçersizse None).
    pub fn radial_combo(&self) -> Option<crate::keys::Combo> {
        if self.radial.trim().is_empty() {
            return None;
        }
        crate::keys::parse_combo(&self.radial).map_err(|e| crate::warn!("çark dock kısayolu '{}' kullanılamaz: {e}", self.radial)).ok()
    }

    /// Uygulama numaraları değiştiricisi (kapalıysa None).
    pub fn app_number_mods(&self) -> Option<crate::keys::Mods> {
        if self.app_numbers.trim().is_empty() {
            return None;
        }
        crate::keys::parse_mods(&self.app_numbers).or_else(|e| {
            crate::warn!("uygulama numarası kısayolu '{}' kullanılamaz: {e}; varsayılan (Win) kullanılıyor", self.app_numbers);
            crate::keys::parse_mods("Win")
        }).ok()
    }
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
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self { hide_taskbar: true, top_monitor: 0, start_with_windows: true, language: "auto".into(), check_updates: true, welcomed: true }
    }
}

impl Config {
    /// Gerçekten ilk kurulumda yazılan ayar: varsayılanlar + karşılama bekliyor.
    pub fn fresh() -> Self {
        let mut c = Self::default();
        c.general.welcomed = false;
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
            palette: Palette::BluePurple,
            glass_density: 0.5,
            corner_radius: 1.0,
            animation_speed: 1.0,
            mode: ThemeMode::Dark,
            accent_source: AccentSource::Palette,
            custom_accent: String::new(),
            wallpaper_accent: String::new(),
            reduce_motion: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum WinKey {
    /// CarlUI'nin kompakt menüsü (`carlui-start`).
    #[default]
    Menu,
    /// Üstteki adanın araması.
    Search,
    /// Windows'un kendi Başlat menüsü.
    Windows,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum DockBehavior {
    #[default]
    AlwaysVisible,
    /// Bir pencere dock'un üstüne gelince gizlen.
    Intellihide,
    AutoHide,
}

/// Görev çubuğu görünümünün boyutu (Minimal, görev çubuğu kapalı olan normal dock'tur).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum TaskbarSize {
    /// Ortada; sağı solu kesik.
    Compact,
    /// Kenardan kenara.
    #[default]
    Full,
}

/// Dock'un yaslandığı ekran kenarı.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum DockPosition {
    #[default]
    Bottom,
    /// Sol kenarda dikey.
    Left,
    /// Sağ kenarda dikey.
    Right,
}

impl DockPosition {
    pub fn vertical(self) -> bool {
        self != DockPosition::Bottom
    }
}

/// Dock'a eklenebilen hazır klasör yığınları (`stacks` içinde ad ya da tam yol).
pub const STACK_PRESETS: [&str; 5] = ["desktop", "documents", "pictures", "music", "videos"];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct DockConfig {
    /// Ekranın hangi kenarında (alt, sol, sağ).
    pub position: DockPosition,
    /// Başlat/arama ile uygulamalar ve yerler arasındaki ince bölme çizgileri.
    pub separators: bool,
    /// Açık uygulama göstergesi: false = noktalar, true = pencere sayısınca bölünen çizgi.
    pub line_indicator: bool,
    /// Görev çubuğu görünümü (yalnızca altta): ortada sık simgeler, sağda durum ve saat.
    pub taskbar: bool,
    /// Görev çubuğu görünümünün boyutu: minimal, compact, full.
    pub taskbar_size: TaskbarSize,
    /// Görev çubuğu görünümünde Bluetooth simgesi dock'un durum alanında mı
    /// gösterilsin (varsayılan: tepsiye, ok panelinin içine gizlenir).
    pub bluetooth_in_dock: bool,
    /// Dock'un üstünde pil sekmesi: üstüne gelince şarjlı fare/kulaklığın
    /// pil yüzdeleri görünür (varsayılan açık).
    pub battery_tab: bool,
    /// Pil panelinde gösterilmeyecek cihaz adları.
    pub battery_hidden: Vec<String>,
    /// Diğer ekranlarda da kendi pencerelerini gösteren ayrı bir dock.
    pub other_screens: bool,
    /// Çark dock: kısayolla (`shortcuts.radial`) imlecin çevresinde açılır.
    pub radial: bool,
    /// Klasör yığınları: hazır adlar (`STACK_PRESETS`) ya da tam klasör yolları.
    pub stacks: Vec<String>,
    /// Simge boyutu (DIP, 100% ölçekte piksel).
    pub icon_size: f32,
    /// Ekranın alt kenarından uzaklık (DIP).
    pub bottom_margin: f32,
    pub behavior: DockBehavior,
    pub show_running_apps: bool,
    /// Başlat düğmesinin yanındaki arama (büyüteç) düğmesi.
    pub show_search: bool,
    /// Sağ uçta İndirilenler yığını (tıklayınca son indirilenler listesi).
    pub downloads_stack: bool,
    /// Sağ uçta Geri Dönüşüm Kutusu (sağ tıkla boşaltılabilir).
    pub recycle_bin: bool,
    pub show_labels: bool,
    pub show_previews: bool,
    /// Sağ tık menüsündeki kategori başlıklarının rengi: "system" (Windows
    /// vurgu rengi), "off" (renksiz) ya da "#RRGGBB".
    pub menu_accent: String,
    /// Sağ tık menüsünde uygulamanın "Sık ziyaret edilenler / Son oynanan" gibi
    /// listeleri de gösterilsin mi (Görevler her zaman görünür).
    pub menu_lists: bool,
    /// İlk açılışta görev çubuğundaki sabitlenmişler içeri aktarıldı mı?
    pub imported_taskbar_pins: bool,
    /// Canlı dock: evcil hayvan ve sahneler (varsayılan kapalı).
    pub live: crate::live::LiveConfig,
    pub pinned: Vec<Pinned>,
}

impl DockConfig {
    /// Menü başlık rengi (0xRRGGBB); `None` = renksiz. Tanınmayan değer
    /// sistem rengine düşer.
    pub fn menu_accent_color(&self, system: impl FnOnce() -> u32) -> Option<u32> {
        let v = self.menu_accent.trim().to_lowercase();
        let hex = v.trim_start_matches('#');
        match v.as_str() {
            "off" | "kapalı" | "kapali" | "none" => None,
            _ if hex.len() == 6 => u32::from_str_radix(hex, 16).ok().or_else(|| Some(system())),
            _ => Some(system()),
        }
    }
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            position: DockPosition::Bottom,
            separators: true,
            line_indicator: true,
            taskbar: false,
            taskbar_size: TaskbarSize::Full,
            bluetooth_in_dock: false,
            battery_tab: true,
            battery_hidden: Vec::new(),
            other_screens: false,
            radial: false,
            stacks: Vec::new(),
            icon_size: 30.0,
            bottom_margin: 12.0,
            behavior: DockBehavior::AlwaysVisible,
            show_running_apps: true,
            show_search: true,
            downloads_stack: true,
            recycle_bin: true,
            show_labels: true,
            show_previews: true,
            menu_accent: "system".into(),
            menu_lists: false,
            imported_taskbar_pins: false,
            live: crate::live::LiveConfig::default(),
            pinned: Vec::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Pinned {
    pub name: String,
    /// Exe yolu, .lnk ya da `shell:AppsFolder\<AUMID>`.
    pub path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub args: String,
    /// İkon farklı bir dosyadan alınacaksa (ör. başlatıcı exe'nin ikonu yoksa).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// Açık pencerelerle eşleştirme için uygulama kimliği (AppUserModelID).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub aumid: String,
    /// Açık pencerelerle eşleştirme için hedef exe yolu (kısayolun gösterdiği).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub exe: String,
}

/// Üstteki adada saatin ne zaman görüneceği.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ClockMode {
    #[default]
    Always,
    /// Yalnızca bir uygulama öndeyken (masaüstündeyken ada gizlenir).
    WhenAppActive,
    /// Ada yalnızca bildirim ya da çalan medya varken görünür.
    Never,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct ClockConfig {
    pub mode: ClockMode,
    /// Saatin biçimi: 24 saat ya da 12 saat (ÖÖ/ÖS).
    pub hour: HourFormat,
    /// Adada saate tıklayınca görünen tarihin biçimi.
    pub date: DateFormat,
    /// Fare adanın üstüne gelince açılan kısımdaki tarihin biçimi.
    pub hub_date: DateFormat,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum HourFormat {
    /// "15:47"
    #[default]
    H24,
    /// "3:47 PM"
    H12,
    /// "3:47" (ÖÖ/ÖS yazmadan)
    H12Plain,
}

impl HourFormat {
    /// Saat ve dakikayı bu biçimde yazar.
    pub fn time(self, h: u16, m: u16) -> String {
        let h12 = if h % 12 == 0 { 12 } else { h % 12 };
        match self {
            Self::H24 => format!("{h:02}:{m:02}"),
            Self::H12 => format!("{h12}:{m:02} {}", if h < 12 { "AM" } else { "PM" }),
            Self::H12Plain => format!("{h12}:{m:02}"),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum DateFormat {
    /// "5 Kasım Perşembe"
    #[default]
    Long,
    /// "Per 05.11"
    Short,
    /// Tarih gösterilmez.
    Hidden,
    /// "5 Kasım 2026 Perşembe"
    Full,
    /// "05.11.2026"
    Numeric,
    /// "2026-11-05"
    Iso,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct IslandConfig {
    /// Ekranın üst kenarından uzaklık (DIP).
    pub top_margin: f32,
    /// Öndeki pencere maksimize iken adayı yukarı sakla (fare üst kenara gelince çıkar).
    /// Kapalıyken ada her zaman sabit durur.
    pub hide_over_maximized: bool,
    /// Şarkı/video çalarken ada, kapağın rengini alsın.
    pub media_tint: bool,
    /// Adanın görünümü.
    pub style: IslandStyle,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum IslandStyle {
    /// Ekranın biraz altında yüzen yuvarlak hap.
    #[default]
    Pill,
    /// Ekranın üst kenarına yapışık; üst köşeler düz, alt köşeler yuvarlak.
    Notch,
    /// Yüzen ama köşeleri az yuvarlak, kart gibi.
    Card,
}

impl Default for IslandConfig {
    fn default() -> Self {
        Self { top_margin: 6.0, hide_over_maximized: false, media_tint: true, style: IslandStyle::Pill }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct NotifyConfig {
    pub enabled: bool,
    pub media_bar: bool,
    pub volume_osd: bool,
    /// Bildirimin ekranda kalma süresi (ms).
    pub duration_ms: u32,
    /// Maksimize pencere varken de göster.
    pub over_maximized: bool,
    /// Bildirimler adada gösterilirken Windows'un sağ alttaki balonlarını kapat
    /// (Bildirim Merkezi'ne düşmeye devam ederler).
    pub hide_windows_banners: bool,
    /// Bildirim gelince çalan ses.
    pub sound: NotifySound,
    /// `sound = "file"` iken çalınacak .wav dosyası.
    pub sound_file: String,
    /// Bu uygulamaların bildirimleri adada gösterilmez (ad, büyük/küçük harf duyarsız).
    pub blocked_apps: Vec<String>,
    /// Bildirim kartında dock'un sahne efekti (yağmur, kar, gece, bulut…) çizilir.
    /// Sahne `dock.live.scene` ayarından gelir; o kapalıysa hiçbir şey çizilmez.
    #[serde(default = "default_true")]
    pub notif_scene: bool,
    /// Sahne efekti adanın her hâlinde (saat, medya…) de çizilir; `notif_scene`
    /// açık değilse yok sayılır.
    pub scene_always: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum NotifySound {
    /// Windows'un kendi davranışı (değiştirilmez).
    #[default]
    Windows,
    /// Bildirim sesleri kapalı.
    Silent,
    /// Windows sesleri kapalı; ada her bildirimde `sound_file`'ı çalar.
    File,
}

impl NotifyConfig {
    /// Uygulama engelli mi (ad ya da kimlik eşleşmesi).
    pub fn is_blocked(&self, app: &str, aumid: &str) -> bool {
        let (app, aumid) = (app.trim().to_lowercase(), aumid.trim().to_lowercase());
        self.blocked_apps.iter().map(|b| b.trim().to_lowercase()).filter(|b| !b.is_empty()).any(|b| b == app || (!aumid.is_empty() && b == aumid))
    }
}

impl Default for NotifyConfig {
    fn default() -> Self {
        Self { enabled: true, media_bar: true, volume_osd: true, duration_ms: 2500, over_maximized: false, hide_windows_banners: true, sound: NotifySound::Windows, sound_file: String::new(), blocked_apps: Vec::new(), notif_scene: true, scene_always: false }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct GameConfig {
    /// Tam ekran algılanınca tüm arayüzü gizle.
    pub hide_on_fullscreen: bool,
    /// Oyundayken gelen bildirimleri sakla, oyundan çıkınca göster
    /// (kapalıysa oyunda gelenler hiç gösterilmez).
    pub hold_notes: bool,
    /// Tam ekranda gizliyken şarkı değişince ve ses açılıp kısılınca ada kısa süre görünür.
    pub show_osd: bool,
    /// Oyun sayılan programlar (exe adı). Pencere sınıfından tanınmayan oyunlar
    /// (ör. Roblox) büyütülmüş pencerede de oyun sayılsın, kısayollar çalışmasın.
    pub apps: Vec<String>,
}

impl Default for GameConfig {
    fn default() -> Self {
        Self { hide_on_fullscreen: true, hold_notes: true, show_osd: true, apps: vec!["RobloxPlayerBeta.exe".into()] }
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

pub fn save(cfg: &Config) {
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
