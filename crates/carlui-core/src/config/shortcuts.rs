//! Genel kısayol ayarları ve bunları doğrulanmış tuş birleşimlerine çeviren
//! yardımcılar.

use super::*;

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
