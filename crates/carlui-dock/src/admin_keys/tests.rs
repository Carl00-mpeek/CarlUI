use super::hook::Win;
use super::task::command;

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
