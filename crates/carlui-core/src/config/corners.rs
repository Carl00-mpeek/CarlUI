//! Ekran kenarında boşluk (`[corners] gap`). Pencere köşelerini yuvarlama
//! özelliği kaldırıldı (Windows 10'da güvenilir değildi: `SetWindowRgn`
//! başlık çubuğunu üstte yuvarlayamıyor, DWM enjeksiyonu ise yönetici
//! istiyordu). Geriye yalnızca kenar boşluğu kaldı. Asıl iş ana süreçteki
//! `corners` modülünde; burada ayar ve saf hesaplar (Windows olmadan da test
//! edilebilsin diye). Ayar bölümü uyumluluk için `[corners]` adıyla kalır.

use super::*;

/// En büyük kenar boşluğu (96 DPI pikseli; ekran ölçeğiyle büyür).
pub const GAP_MAX: u32 = 20;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct CornersConfig {
    /// Ekran kenarında bırakılan boşluk (0-20); çalışma alanı daraltılarak yapılır.
    pub gap: u32,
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
    pub fn gap_px(&self) -> u32 {
        self.gap.min(GAP_MAX)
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
    fn calisma_alani_daralir() {
        assert_eq!(shrink([0, 0, 1920, 1040], 10), [10, 10, 1910, 1030]);
        assert_eq!(shrink([0, 0, 40, 40], 30), [10, 10, 30, 30]);
        assert_eq!(shrink([0, 0, 100, 100], -5), [0, 0, 100, 100]);
        assert_eq!(scaled(10, 1.5), 15);
    }

    #[test]
    fn bosluk_okunur_eski_alanlar_yoksayilir() {
        // Eski ayar dosyasındaki köşe alanları (mode/radius/…) artık yok
        // sayılır; yalnızca gap okunur.
        let c: CornersConfig = toml::from_str("mode = \"safe\"\nradius = 10\ngap = 8").unwrap();
        assert_eq!(c.gap, 8);
        assert_eq!(CornersConfig::default().gap, 0);
    }
}
