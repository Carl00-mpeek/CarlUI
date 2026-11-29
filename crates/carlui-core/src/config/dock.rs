//! Dock ve görev çubuğu ayarları: Win tuşu, davranış, boyut, konum, yığınlar
//! ve sabitlenen uygulamalar.

use super::*;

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
