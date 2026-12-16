//! Karşılama işareti: yalnızca gerçekten ilk kurulumda (dosya yokken yazılan
//! `Config::fresh`) karşılama beklenir; eski ayar dosyaları "karşılandı" sayılır.

use super::Config;

#[test]
fn varsayilan_karsilanmis_sayilir() {
    assert!(Config::default().general.welcomed);
    assert!(!Config::default().needs_welcome());
}

/// Yükselten kullanıcı: dosyada alan yok → karşılama gösterilmez.
#[test]
fn eski_ayar_dosyasi_karsilama_istemez() {
    let empty: Config = toml::from_str("").unwrap();
    assert!(!empty.needs_welcome());
    let old: Config = toml::from_str("[general]\nlanguage = \"tr\"\nhide_taskbar = false\n").unwrap();
    assert!(!old.needs_welcome());
    assert_eq!(old.general.language, "tr");
}

/// İlk kurulum: `fresh` karşılama bekler, kaydedilip okununca da bekler.
#[test]
fn ilk_kurulum_karsilama_bekler_ve_korunur() {
    let fresh = Config::fresh();
    assert!(fresh.needs_welcome());
    let text = toml::to_string_pretty(&fresh).unwrap();
    let back: Config = toml::from_str(&text).unwrap();
    assert!(back.needs_welcome());
    // Kaydedip okuyunca başlangıç ayarı aynen kalır.
    assert_eq!(back, fresh);
}

/// İlk kurulum önerilen görünümle gelir; kasa ve imleç varsayılanda kalır,
/// Carl Dosyalar seçicisi kapalıdır.
#[test]
fn ilk_kurulum_onerilen_gorunum() {
    let f = Config::fresh();
    let d = Config::default();
    assert_eq!(f.dock.live.pet, "lizard");
    assert!(f.dock.taskbar);
    assert!(!f.stats.privacy);
    assert!(!f.tools.dialog_button && !f.tools.dialog_direct);
    assert_eq!(f.vault, d.vault);
    assert_eq!(f.cursor, d.cursor);
    assert!(f.dock.pinned.is_empty());
    assert!(f.download.folder.is_empty());
}

/// İşaret yazılınca bir daha istenmez (geri dönüş de korunur).
#[test]
fn isaret_yazilinca_kalici() {
    let mut c = Config::fresh();
    c.general.welcomed = true;
    let back: Config = toml::from_str(&toml::to_string_pretty(&c).unwrap()).unwrap();
    assert!(!back.needs_welcome());
}
