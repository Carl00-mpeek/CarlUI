use super::*;

#[test]
fn short_names() {
    assert_eq!(short_name("rapor.pdf", 26), "rapor.pdf");
    assert_eq!(short_name("ubuntu-24.04.3-desktop-amd64.iso", 20), "ubuntu-24.04.3-d…iso");
    assert_eq!(short_name("çok-uzun-bir-dosya-adı-uzantısız", 10), "çok-uzun-…");
}

#[test]
fn etas() {
    carlui_core::lang::apply("tr");
    assert_eq!(eta(45), "45 sn kaldı");
    assert_eq!(eta(185), "3 dk kaldı");
    assert_eq!(eta(3900), "1 sa 5 dk kaldı");
}

/// Arka planda inen dosya, sonradan "Farklı kaydet" ile seçilen yere taşınır
/// ve sonradan seçim gelince de (dosya çoktan indiyse) aynısı olur.
#[test]
fn settle_moves_to_chosen_path() {
    let dir = std::env::temp_dir().join(format!("carlui-early-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a.bin"), dir.join("b.bin"));
    std::fs::write(&a, b"veri").unwrap();
    let j = Job::new(1, "http://x/a.bin".into(), String::new(), "a.bin".into(), None, None);
    *j.moveto.lock().unwrap() = (Some(b.clone()), false);
    early::settle(&j, a.clone());
    assert!(!a.exists());
    assert_eq!(std::fs::read(&b).unwrap(), b"veri");
    assert_eq!(j.name(), "b.bin");
    assert!(j.moveto.lock().unwrap().1, "dosya yerine oturdu");
    // Aynı yer: dokunulmaz.
    assert_eq!(early::relocate(&b, &b), b);
    assert!(b.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Haptaki halkanın oranı: toplam bilinmiyorsa 0, aşarsa 1'de durur.
#[test]
fn ring_fraction() {
    assert_eq!(super::mini::frac(0, 0), 0.0);
    assert_eq!(super::mini::frac(50, 200), 0.25);
    assert_eq!(super::mini::frac(300, 200), 1.0);
}

/// İptal istenen iş, bağlantıları kapanmadan listeden kalkar ve geçmişe
/// "iptal" olarak yazılır.
#[test]
fn cancelling_job_leaves_list_at_once() {
    let j = Job::new(u64::MAX - 7, "http://x/c.bin".into(), String::new(), "c.bin".into(), None, None);
    j.ctl.pause.store(true, Ordering::Relaxed);
    assert_eq!(keep::item(&j).state, carlui_dl::store::State::Paused);
    j.ctl.cancel.store(true, Ordering::Relaxed);
    assert!(j.cancelling());
    assert_eq!(keep::item(&j).state, carlui_dl::store::State::Cancelled);
}

/// Seçilen klasör kullanılır; açılamıyorsa dosya İndirilenler'e iner.
#[test]
fn chosen_folder_then_fallback() {
    let dir = std::env::temp_dir().join(format!("carlui-dlfolder-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (pick, down, broken) = (dir.join("secilen"), dir.join("indirilenler"), dir.join("dosya"));
    std::fs::write(&broken, b"x").unwrap();
    assert_eq!(run::ready(Some(pick.clone()), Some(down.clone()), "a.bin", true), Ok(pick.clone()));
    assert!(pick.is_dir() && !down.exists());
    // Bir dosyanın altına klasör açılamaz: erişilemeyen sürücü gibi.
    assert_eq!(run::ready(Some(broken.join("alt")), Some(down.clone()), "a.bin", true), Ok(down));
    assert!(run::ready(Some(broken.join("alt")), None, "a.bin", true).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn folder_from_settings() {
    use carlui_core::config::DownloadConfig;
    let c = DownloadConfig { folder: r"D:\Inen".into(), sort: false, ..Default::default() };
    assert_eq!(folder_for(&c, "x.exe"), Some(PathBuf::from(r"D:\Inen")));
    assert_eq!(DownloadConfig::default().base(), carlui_core::win::downloads_dir());
}
