use super::hook::{shortcut, Shortcut, Win};
use super::task::command;
use carlui_core::keys::{parse_combo, parse_mods, Mods};

/// Tek başına basılıp bırakılan Win menüyü açar; Win+E gibi birleşimler açmaz.
#[test]
fn win_alone_only() {
    let mut w = Win::default();
    assert!(!w.on(true, true));
    assert!(w.on(true, false));
    assert!(!w.on(true, true));
    assert!(!w.on(false, true));
    assert!(!w.on(true, false));
    // Tuş tekrarı (Win basılı tutulunca) "kullanılmış" saymaz.
    assert!(!w.on(true, true));
    assert!(!w.on(true, true));
    assert!(w.on(true, false));
}

#[test]
fn task_command_quotes_path() {
    assert_eq!(command(r"C:\Program Files\CarlUI\carlui-dock.exe"), r#""C:\Program Files\CarlUI\carlui-dock.exe" --admin-keys"#);
}

/// Uygulama numaraları ve pano yalnızca değiştiriciler tam uyunca çalışır.
#[test]
fn shortcuts_need_exact_mods() {
    let win = parse_mods("Win").ok();
    let clip = parse_combo("Win+V").ok();
    let w = Mods { win: true, ..Default::default() };
    assert_eq!(shortcut(0x31, w, win, clip), Some(Shortcut::App(1)));
    assert_eq!(shortcut(0x39, w, win, clip), Some(Shortcut::App(9)));
    assert_eq!(shortcut(0x56, w, win, clip), Some(Shortcut::Clipboard));
    assert_eq!(shortcut(0x30, w, win, clip), None);
    assert_eq!(shortcut(0x31, Mods { shift: true, ..w }, win, clip), None);
    assert_eq!(shortcut(0x31, Mods::default(), win, clip), None);
    // Ayarda kapalıysa tuş Windows'a kalır.
    assert_eq!(shortcut(0x31, w, None, None), None);
}
