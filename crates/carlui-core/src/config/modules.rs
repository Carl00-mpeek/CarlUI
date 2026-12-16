//! Tek tek modüllerin ayarları: ekran görüntüsü, görev yöneticisi, kasa,
//! uyarılar, indirmeler, imleç, istatistik ve pano.

use super::*;

/// Ekran görüntüsü (adadaki düzenleyici; kısayol: `shortcuts.screenshot`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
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
    /// Win+X: ekrandaki yazıyı seçip Ctrl+C ile kopyalama (Windows'un Win+X
    /// menüsünün yerine).
    pub text_select: bool,
    /// Alan seçilince araç çubuğu beklenmeden panoya kopyala (varsayılan kapalı).
    pub copy_on_select: bool,
}

impl Default for ShotsConfig {
    fn default() -> Self {
        Self { action: ShotAction::default(), name: String::new(), format: ShotFormat::default(), select_in_fullscreen: false, text_select: true, copy_on_select: false }
    }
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
    /// Bir indirme için en çok bağlantı (8, 16, 32, 64).
    pub connections: u32,
    /// İndirilenler\Programlar, Sıkıştırılmış… tür klasörleri.
    pub sort: bool,
    /// Bitince "Aç / Klasörü aç" penceresi (kapalıysa ada bildirimi).
    pub done_window: bool,
    /// Karar beklerken (İndir'e basılmadan) arka planda inmeye başlar.
    pub early: bool,
    /// Dosyaların ineceği klasör; boşsa Windows'un İndirilenler klasörü.
    pub folder: String,
}

impl DownloadConfig {
    /// İndirmelerin ana klasörü (tür klasörleri bunun altında açılır).
    pub fn base(&self) -> Option<std::path::PathBuf> {
        match self.folder.trim() {
            "" => crate::win::downloads_dir(),
            f => Some(expand_env(f).into()),
        }
    }
}

impl Default for DownloadConfig {
    fn default() -> Self {
        Self { name: true, percent: true, size: true, speed: true, eta: true, others: true, connections: 16, sort: true, done_window: true, early: true, folder: String::new() }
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
    /// Mikrofonu/kamerayı kullanan uygulama ("● Mikrofon Discord").
    pub privacy: bool,
    /// Fare adanın üstünde bu kadar ms kalınca genişler.
    pub hover_ms: u32,
}

impl Default for StatsConfig {
    fn default() -> Self {
        Self { cpu_temp: true, gpu_temp: true, ram: true, privacy: true, hover_ms: 350 }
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
