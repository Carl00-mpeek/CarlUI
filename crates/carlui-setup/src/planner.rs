//! Bu modül "Carl Takvim ile Carl Saat kurucuda tek seçenek olsun" sorununu
//! çözüyor: ikisi birlikte kurulur ya da birlikte kaldırılır. Seçim Programlar
//! kaydında hatırlanır, güncelleme onu bozmaz. Seçim kaldırılınca yalnızca
//! exe'ler ve kısayollar gider; hatırlatma ve alarm verisi yerinde kalır.

use crate::shell::{self, Val};
use std::path::Path;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

const CALENDAR: &str = "carlui-calendar.exe";
const CLOCK: &str = "carlui-clock.exe";
/// Dil değişmiş olabilir: kaldırırken iki dildeki kısayol da silinir.
pub const LINKS: [&str; 4] = ["Carl Takvim.lnk", "Carl Calendar.lnk", "Carl Saat.lnk", "Carl Clock.lnk"];
const CHOICE: &str = "PlannerModule";

/// Dosya bu seçeneğe mi ait?
pub fn owns(name: &str) -> bool {
    name == CALENDAR || name == CLOCK
}

/// Önceki seçim; kayıt yoksa (ilk kurulum ya da eski sürüm) evet.
pub fn wanted() -> bool {
    shell::reg_get(HKEY_CURRENT_USER, shell::UNINSTALL_KEY, CHOICE).is_none_or(|v| v != "0")
}

pub fn remember(on: bool) {
    let _ = shell::reg_set(shell::UNINSTALL_KEY, &[(CHOICE, Val::Str(if on { "1" } else { "0" }))]);
}

/// Başlat menüsü kısayolları. İkisi de oluştuysa true.
pub fn shortcuts(menu: &Path, dir: &Path) -> bool {
    let cal = shell::shortcut(&menu.join(t!("Carl Takvim.lnk", "Carl Calendar.lnk")), &dir.join(CALENDAR), "", t!("Takvim ve hatırlatmalar", "Calendar and reminders"));
    let clk = shell::shortcut(&menu.join(t!("Carl Saat.lnk", "Carl Clock.lnk")), &dir.join(CLOCK), "", t!("Alarm, kronometre ve geri sayım", "Alarms, stopwatch and countdown"));
    cal && clk
}

/// Seçim kaldırıldıysa exe'leri ve kısayolları geri alır.
pub fn remove(dir: &Path) {
    if let Some(m) = shell::menu_dir() {
        for l in LINKS {
            let _ = std::fs::remove_file(m.join(l));
        }
    }
    for n in [CALENDAR, CLOCK] {
        let exe = dir.join(n);
        if exe.exists() && !shell::recycle(std::slice::from_ref(&exe)) && std::fs::remove_file(&exe).is_err() {
            // Açık uygulama silinemez: kenara alınır, sonraki kurulum `.old`'u temizler.
            let _ = std::fs::rename(&exe, dir.join(format!("{n}.old")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn option_covers_exactly_both_apps() {
        assert!(owns("carlui-calendar.exe") && owns("carlui-clock.exe"));
        assert!(!owns("carlui.exe") && !owns(crate::office::EXE));
        // Kurucunun gömdüğü exe listesinde ikisi de olmalı. `payload::FILES`'a
        // bakılmaz: CI'da testler exe'ler derlenmeden çalışır, liste boş kalır.
        let exes = include_str!("../build.rs").lines().find(|l| l.starts_with("const EXES")).unwrap();
        for n in [CALENDAR, CLOCK] {
            assert!(exes.contains(&format!("\"{}\"", n.trim_end_matches(".exe"))), "{n}");
        }
    }
}
