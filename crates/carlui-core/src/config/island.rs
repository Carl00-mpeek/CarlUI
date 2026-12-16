//! Ada ayarları: saat ve tarih biçimi, adanın görünüşü, bildirimler (sesler,
//! engellenen uygulamalar) ve oyun/tam ekran davranışı.

use super::*;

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
        let h12 = if h.is_multiple_of(12) { 12 } else { h % 12 };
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
    /// Spotify/Soloist çalarken medya panelinde şarkıyla birlikte akan sözler
    /// (LRCLIB'den; istekte yalnızca şarkı adı, sanatçı ve süre gider).
    pub lyrics: bool,
    /// Sözler varken adanın küçük hâlinde de o anki satır akar.
    pub lyric_line: bool,
    /// Ctrl+Alt+→/←/↓/↑: sonraki, önceki, oynat/duraklat, karıştır.
    pub media_keys: bool,
    /// Kapağın rengi dock'taki çalan uygulama noktasına ve tepsideki ses
    /// çubuğuna da geçsin (`media_tint` açıkken).
    pub tint_everywhere: bool,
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
        Self { top_margin: 6.0, hide_over_maximized: false, media_tint: true, style: IslandStyle::Pill, lyrics: true, lyric_line: true, media_keys: true, tint_everywhere: false }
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
