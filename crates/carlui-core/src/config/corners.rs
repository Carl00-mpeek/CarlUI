//! Pencere köşeleri ve kenar boşluğu (`[corners]`). Asıl iş ana süreçteki
//! `corners` modülünde; burada yalnızca ayarlar ve saf hesaplar var (Windows
//! olmadan da test edilebilsin diye).

use super::*;

/// En büyük köşe yarıçapı ve kenar boşluğu (96 DPI pikseli; ekran ölçeğiyle büyür).
pub const CORNER_MAX: u32 = 20;
pub const GAP_MAX: u32 = 20;

/// Köşeler nasıl yuvarlatılsın.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum CornerMode {
    /// Pencerelere dokunulmaz.
    #[default]
    Off,
    /// Pencere bölgesi (`SetWindowRgn`) ile; yönetici yetkisi gerekmez.
    Safe,
    /// Deneysel: DWM'nin kendisi yuvarlatır (yönetici gerekir). Desteklenmeyen
    /// sistemde ya da DWM çökünce kendiliğinden güvenli kipe dönülür.
    Advanced,
}

/// Uygulamaya özel yarıçap (exe adı, ör. "code.exe").
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AppRadius {
    pub app: String,
    pub radius: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct CornersConfig {
    pub mode: CornerMode,
    /// Köşe yarıçapı (0-20).
    pub radius: u32,
    /// Uygulamaya özel yarıçaplar; genel değerin yerine geçer.
    pub apps: Vec<AppRadius>,
    /// Köşelerine dokunulmayacak uygulamalar (exe adı).
    pub excluded: Vec<String>,
    /// Ekran kenarında bırakılan boşluk (0-20); çalışma alanı daraltılarak yapılır.
    pub gap: u32,
}

impl Default for CornersConfig {
    fn default() -> Self {
        Self {
            mode: CornerMode::Off,
            radius: 8,
            apps: Vec::new(),
            // Kendi şeklini çizen ya da bölgeyle sorun çıkaran bilinen programlar.
            excluded: vec!["mstsc.exe".into(), "vmconnect.exe".into()],
            gap: 0,
        }
    }
}

/// Tam yoldan ya da yalnızca addan exe adı (küçük harf, ".exe" eklenmiş).
pub fn exe_name(s: &str) -> String {
    let name = s.trim().trim_matches('"').rsplit(['\\', '/']).next().unwrap_or_default().to_ascii_lowercase();
    if name.is_empty() || name.ends_with(".exe") {
        name
    } else {
        format!("{name}.exe")
    }
}

impl CornersConfig {
    /// Ayar dosyasındaki uç değerler sınırlanmış genel yarıçap.
    pub fn base_radius(&self) -> u32 {
        self.radius.min(CORNER_MAX)
    }

    pub fn gap_px(&self) -> u32 {
        self.gap.min(GAP_MAX)
    }

    /// Bu exe'nin penceresine uygulanacak yarıçap; hariçse `None`.
    /// `exe` tam yol ya da ad olabilir.
    pub fn radius_for(&self, exe: &str) -> Option<u32> {
        let name = exe_name(exe);
        if self.excluded.iter().any(|e| exe_name(e) == name) {
            return None;
        }
        let r = self.apps.iter().find(|a| exe_name(&a.app) == name).map(|a| a.radius).unwrap_or(self.radius);
        Some(r.min(CORNER_MAX))
    }

    /// Uygulamaya özel yarıçap ekler ya da günceller.
    pub fn set_app(&mut self, exe: &str, radius: u32) {
        let name = exe_name(exe);
        if name.is_empty() {
            return;
        }
        let radius = radius.min(CORNER_MAX);
        match self.apps.iter_mut().find(|a| exe_name(&a.app) == name) {
            Some(a) => a.radius = radius,
            None => self.apps.push(AppRadius { app: name, radius }),
        }
    }
}

/// Ekran ölçeğine göre piksel (96 DPI'da 1).
pub fn scaled(px: u32, scale: f32) -> i32 {
    (px as f32 * scale.max(0.5)).round() as i32
}

/// Çalışma alanını her kenardan `gap` kadar daraltır; çok küçük ekranda
/// alanın yarısından fazlası gitmez.
pub fn shrink(work: [i32; 4], gap: i32) -> [i32; 4] {
    let g = gap.max(0).min((work[2] - work[0]) / 4).min((work[3] - work[1]) / 4);
    [work[0] + g, work[1] + g, work[2] - g, work[3] - g]
}

/// Pencere bölgesi için yuvarlatılacak dikdörtgen, pencerenin kendi
/// koordinatlarında (sol üst = 0,0). `window`: `GetWindowRect`; `frame`:
/// görünen kenarlar (`DWMWA_EXTENDED_FRAME_BOUNDS`, Win10'un görünmez
/// kenarlıkları hariç); `clip`: büyütülmüş pencerede çalışma alanı (taşan
/// kenarlık kırpılsın diye).
pub fn region_rect(window: [i32; 4], frame: [i32; 4], clip: Option<[i32; 4]>) -> Option<[i32; 4]> {
    let mut f = frame;
    if let Some(c) = clip {
        f = [f[0].max(c[0]), f[1].max(c[1]), f[2].min(c[2]), f[3].min(c[3])];
    }
    // Görünen alan pencerenin dışına taşamaz.
    f = [f[0].max(window[0]), f[1].max(window[1]), f[2].min(window[2]), f[3].min(window[3])];
    if f[2] - f[0] < 8 || f[3] - f[1] < 8 {
        return None;
    }
    Some([f[0] - window[0], f[1] - window[1], f[2] - window[0], f[3] - window[1]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_adi_bicimlenir() {
        assert_eq!(exe_name("C:\\Program Files\\Code\\Code.exe"), "code.exe");
        assert_eq!(exe_name("\"notepad\""), "notepad.exe");
        assert_eq!(exe_name("  "), "");
    }

    #[test]
    fn yaricap_uygulamaya_gore() {
        let mut c = CornersConfig { radius: 50, ..Default::default() };
        assert_eq!(c.radius_for("x.exe"), Some(CORNER_MAX));
        c.radius = 6;
        c.set_app("Code", 12);
        c.set_app("code.exe", 14);
        assert_eq!(c.apps.len(), 1);
        assert_eq!(c.radius_for("c:\\a\\CODE.EXE"), Some(14));
        assert_eq!(c.radius_for("notepad.exe"), Some(6));
        c.excluded.push("Notepad".into());
        assert_eq!(c.radius_for("C:\\Windows\\notepad.exe"), None);
    }

    #[test]
    fn calisma_alani_daralir() {
        assert_eq!(shrink([0, 0, 1920, 1040], 10), [10, 10, 1910, 1030]);
        assert_eq!(shrink([0, 0, 40, 40], 30), [10, 10, 30, 30]);
        assert_eq!(shrink([0, 0, 100, 100], -5), [0, 0, 100, 100]);
        assert_eq!(scaled(10, 1.5), 15);
    }

    #[test]
    fn bolge_gorunmez_kenarlik_haric() {
        // Win10: pencere 7 px görünmez kenarlıkla görünen alandan geniş.
        let win = [93, 100, 1007, 707];
        let frame = [100, 100, 1000, 700];
        assert_eq!(region_rect(win, frame, None), Some([7, 0, 907, 600]));
        // Büyütülmüş: kenarlık çalışma alanının dışına taşar, kırpılır.
        let win = [-8, -8, 1928, 1048];
        let frame = [-8, -8, 1928, 1048];
        assert_eq!(region_rect(win, frame, Some([10, 10, 1910, 1030])), Some([18, 18, 1918, 1038]));
        assert_eq!(region_rect([0, 0, 5, 5], [0, 0, 5, 5], None), None);
    }

    #[test]
    fn varsayilan_kapali_ve_toml_okunur() {
        let c: CornersConfig = toml::from_str("mode = \"safe\"\nradius = 10\napps = [{ app = \"code.exe\", radius = 4 }]").unwrap();
        assert_eq!(c.mode, CornerMode::Safe);
        assert_eq!(c.radius_for("code.exe"), Some(4));
        assert_eq!(c.gap, 0);
        assert_eq!(CornersConfig::default().mode, CornerMode::Off);
    }
}
