//! Windows 10'da bütün pencerelere yuvarlak köşe (deneysel): ayarların ve
//! kaldırıcının `carlui-corners.exe` ile ortak dili. Kanca dwm.exe içinde
//! çalıştığı için durum ayar dosyasında değil, yalnız yöneticinin yazabildiği
//! klasördeki bir satırda durur; ayarlar onu yetkisiz okur.

use std::{path::PathBuf, sync::OnceLock};
use windows::core::{w, PCWSTR};

pub const EXE: &str = "carlui-corners.exe";
pub const TASK: &str = "CarlUI Corners";
/// İzleyici çalıştığı sürece tuttuğu mutex.
pub const MUTEX: PCWSTR = w!("Local\\CarlUI.Corners");

/// Desteklenen tek uDWM.dll'in (10.0.19041.3758) PDB kimliği, dosyadaki bayt
/// sırasıyla. hook.cpp'deki adresler yalnız bunun içindir.
const UDWM: [u8; 20] = *b"RSDS\x3B\xAD\x1C\xE9\x0B\xFF\x1B\x1F\x72\x65\xB7\x36\xFC\x1C\xCD\x1F";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    /// Görev kuruldu, izleyici henüz başlamadı.
    Starting,
    /// Kanca yükleniyor. İzleyici açılışta bunu görürse önceki deneme yarıda kalmıştır.
    Loading,
    On,
    /// Vanguard çalışıyor; kapanınca açılacak.
    Vanguard,
    /// Başka bir hile koruması çalışıyor; bu oturumda açılmayacak.
    AntiCheat,
    /// Kanca açıkken hile koruması başladı.
    Late,
    /// Eski bir kanca bellekte; yeniden başlatınca açılır.
    Restart,
    Crashed,
    Unsupported,
    Failed,
}

impl State {
    const ALL: [(State, &'static str); 10] = [
        (State::Starting, "starting"),
        (State::Loading, "loading"),
        (State::On, "on"),
        (State::Vanguard, "vanguard"),
        (State::AntiCheat, "anticheat"),
        (State::Late, "late"),
        (State::Restart, "restart"),
        (State::Crashed, "crashed"),
        (State::Unsupported, "unsupported"),
        (State::Failed, "failed"),
    ];

    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|(s, _)| *s == self).map_or("failed", |(_, n)| n)
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, n)| *n == s.trim()).map(|(s, _)| *s)
    }

    /// Ayar açık mı görünmeli? Kalanlarda görev silinmiştir.
    pub fn enabled(self) -> bool {
        !matches!(self, State::Crashed | State::Unsupported | State::Failed)
    }
}

/// Exe'nin ve DLL'in yüklendiği klasör; yalnız yönetici yazabilir.
pub fn dir() -> PathBuf {
    let pf = std::env::var_os("ProgramFiles").filter(|s| !s.is_empty()).unwrap_or_else(|| r"C:\Program Files".into());
    PathBuf::from(pf).join("CarlUI Corners")
}

pub fn state_file() -> PathBuf {
    dir().join("state.txt")
}

/// Son durum; hiç açılmadıysa `None`.
pub fn state() -> Option<State> {
    State::parse(&std::fs::read_to_string(state_file()).ok()?)
}

/// Bu Windows'un uDWM.dll'i tanınıyor mu? Windows 11'de her zaman hayır.
pub fn supported() -> bool {
    static S: OnceLock<bool> = OnceLock::new();
    *S.get_or_init(|| {
        let root = std::env::var_os("SystemRoot").filter(|s| !s.is_empty()).unwrap_or_else(|| r"C:\Windows".into());
        !crate::os::is_win11() && std::fs::read(PathBuf::from(root).join(r"System32\uDWM.dll")).is_ok_and(|d| known(&d))
    })
}

fn known(dll: &[u8]) -> bool {
    dll.windows(UDWM.len()).any(|w| w == UDWM)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_round_trip() {
        for (s, n) in State::ALL {
            assert_eq!(s.name(), n);
            assert_eq!(State::parse(&format!("{n}\r\n")), Some(s));
        }
        assert_eq!(State::parse("baska"), None);
        assert!(State::Vanguard.enabled() && State::Restart.enabled());
        assert!(!State::Crashed.enabled());
    }

    #[test]
    fn only_the_known_build_matches() {
        let mut d = vec![0u8; 64];
        d.extend(UDWM);
        d.extend([0; 9]);
        assert!(known(&d));
        d[70] ^= 1;
        assert!(!known(&d));
        assert!(!known(b""));
    }
}
