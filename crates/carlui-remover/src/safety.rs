//! Silme öncesi son denetim. Tarama da yönetici geçişi de buradan geçer, yani
//! dosyadan okunan yol da aynı kurala tabidir.

use std::path::PathBuf;
use windows::{
    core::GUID,
    Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Videos, SHGetKnownFolderPath, KNOWN_FOLDER_FLAG},
    },
};

const SEALED_KEYS: &[&str] = &["MICROSOFT", "CLASSES", "POLICIES", "CLIENTS", "REGISTEREDAPPLICATIONS", "ODBC", "WOW6432NODE", "CARLUI"];

fn low(p: &str) -> String {
    p.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

fn lows(v: Vec<PathBuf>) -> Vec<String> {
    v.iter().map(|p| low(&p.to_string_lossy())).collect()
}

fn under(p: &str, root: &str) -> bool {
    p.len() > root.len() && p.starts_with(root) && p.as_bytes()[root.len()] == b'\\'
}

/// `a` ile `b` aynı klasör mü, biri ötekinin içinde mi?
pub fn overlaps(a: &str, b: &str) -> bool {
    let (a, b) = (low(a), low(b));
    a == b || under(&a, &b) || under(&b, &a)
}

fn env(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn known(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

pub fn desktops() -> Vec<PathBuf> {
    known(&FOLDERID_Desktop).into_iter().chain(env("PUBLIC").map(|p| p.join("Desktop"))).collect()
}

pub fn documents() -> Option<PathBuf> {
    known(&FOLDERID_Documents)
}

pub fn menus() -> Vec<PathBuf> {
    let tail = r"Microsoft\Windows\Start Menu\Programs";
    [env("APPDATA"), env("ProgramData")].into_iter().flatten().map(|d| d.join(tail)).collect()
}

/// Görev çubuğuna sabitlenenlerin de durduğu Hızlı Başlat klasörü.
pub fn quick_launch() -> Option<PathBuf> {
    env("APPDATA").map(|d| d.join(r"Microsoft\Internet Explorer\Quick Launch"))
}

/// Kısayolların hedefine bakılan yerler.
pub fn link_places() -> Vec<PathBuf> {
    menus().into_iter().chain(desktops()).chain(quick_launch()).collect()
}

/// Başlangıç kayıtları: yalnızca bu anahtarlardaki adlı değerler silinebilir.
const RUN_KEYS: &[&str] = &[
    r"Software\Microsoft\Windows\CurrentVersion\Run",
    r"Software\Microsoft\Windows\CurrentVersion\RunOnce",
    r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
    r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\RunOnce",
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32",
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder",
];

/// Taranacak başlangıç anahtarları. İkinci öğe: Görev Yöneticisi'nin açık/kapalı
/// kaydı mı (bunlar başka bir kayda ya da kısayola bağlıdır).
pub fn run_keys() -> Vec<(String, bool)> {
    let mut out = Vec::new();
    for hive in ["HKCU", "HKLM"] {
        for k in RUN_KEYS {
            // HKCU'da WOW6432Node yoktur.
            if hive == "HKCU" && k.contains("WOW6432Node") {
                continue;
            }
            out.push((format!(r"{hive}\{k}"), k.contains("StartupApproved")));
        }
    }
    out
}

/// Bir kaydı silmek uygun mu? Başlangıç kayıtları, `traces`'teki iz anahtarları
/// ve uzantıların "Birlikte aç" listesi; başka hiçbir yerde değer silinmez.
pub fn value_ok(key: &str, name: &str) -> bool {
    let Some((hive, rest)) = key.split_once('\\') else { return false };
    if !matches!(hive.to_ascii_uppercase().as_str(), "HKCU" | "HKLM") || name.trim().is_empty() {
        return false;
    }
    RUN_KEYS.iter().any(|k| k.eq_ignore_ascii_case(rest))
        || crate::traces::NAME_IS_PATH.iter().chain([&crate::traces::FIREWALL]).any(|k| k.eq_ignore_ascii_case(key))
        || open_with_key(rest)
}

/// `Software\Classes\.ext\OpenWithProgids`.
fn open_with_key(rest: &str) -> bool {
    let up = rest.to_uppercase();
    let p: Vec<&str> = up.split('\\').collect();
    matches!(p.as_slice(), ["SOFTWARE", "CLASSES", ext, "OPENWITHPROGIDS"] if ext.len() > 1 && ext.starts_with('.') && plain_name(&ext[1..]))
}

/// `{8 4 4 4 12}` biçiminde bir GUID.
fn guid(s: &str) -> bool {
    let Some(inner) = s.strip_prefix('{').and_then(|s| s.strip_suffix('}')) else { return false };
    let parts: Vec<&str> = inner.split('-').collect();
    parts.len() == 5 && parts.iter().zip([8, 4, 4, 4, 12]).all(|(p, n)| p.len() == n && p.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Uygulamanın kendi dosya türü: `Foo.Document`, `VLC.mp4`. Noktasız sistem
/// türleri (`txtfile`), uzantılar (`.txt`) ve Windows'unkiler sayılmaz.
fn progid_ok(s: &str) -> bool {
    let Some((head, tail)) = s.split_once('.') else { return false };
    !head.is_empty() && !tail.is_empty() && !s.ends_with('.') && plain_name(s) && !["MICROSOFT", "WINDOWS", "CARLUI", "SHELL", "SYSTEM", "INTERNET", "MSEDGE", "APPX"].iter().any(|d| head.starts_with(d))
}

fn plain_name(s: &str) -> bool {
    !s.trim().is_empty() && !s.starts_with('-') && !s.contains("..") && s.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.' | '(' | ')' | '{' | '}' | '@' | '$' | '+'))
}

/// Hizmet adı: komut satırına güvenle verilebilecek düz bir ad.
pub fn service_ok(name: &str) -> bool {
    plain_name(name)
}

/// Görev yolu: `\Klasör\Ad`; Windows'un kendi görevleri (`\Microsoft\…`) sayılmaz.
pub fn task_ok(path: &str) -> bool {
    let Some(rest) = path.strip_prefix('\\') else { return false };
    let parts: Vec<&str> = rest.split('\\').collect();
    !parts[0].eq_ignore_ascii_case("microsoft") && parts.iter().all(|p| plain_name(p))
}

pub struct Guard {
    /// Kendisi ve üst klasörleri silinemez, içindekiler silinebilir.
    keep: Vec<String>,
    /// İçindeki hiçbir şey silinemez.
    sealed: Vec<String>,
    /// Mühürlü klasörün içinde kalsa da kısayollarına dokunulabilen yerler.
    menus: Vec<String>,
}

impl Guard {
    pub fn system() -> Self {
        let pf: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"].iter().filter_map(|n| env(n)).collect();
        let (appdata, local, data) = (env("APPDATA"), env("LOCALAPPDATA"), env("ProgramData"));
        let own = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from));
        let mut menus = menus();
        let quick = quick_launch();

        let mut keep: Vec<PathBuf> = pf.clone();
        if let Some(q) = &quick {
            keep.push(q.clone());
            keep.extend(["User Pinned", r"User Pinned\TaskBar", r"User Pinned\StartMenu", r"User Pinned\ImplicitAppShortcuts"].iter().map(|s| q.join(s)));
        }
        keep.extend(["USERPROFILE", "PUBLIC", "SystemRoot"].iter().filter_map(|n| env(n)));
        keep.extend([appdata.clone(), local.clone(), data.clone(), own.clone()].into_iter().flatten());
        keep.extend(local.as_ref().map(|l| l.with_file_name("LocalLow")));
        keep.extend(local.as_ref().map(|l| l.join("Programs")));
        keep.extend(desktops());
        keep.extend([&FOLDERID_Documents, &FOLDERID_Downloads, &FOLDERID_Music, &FOLDERID_Pictures, &FOLDERID_Videos].into_iter().filter_map(known));
        keep.extend(menus.iter().cloned());
        keep.extend(menus.iter().map(|m| m.join("Startup")));

        let mut sealed: Vec<PathBuf> = env("SystemRoot").into_iter().collect();
        for p in &pf {
            sealed.push(p.join("Common Files"));
            sealed.push(p.join("WindowsApps"));
        }
        for d in [&appdata, &local, &data].into_iter().flatten() {
            sealed.push(d.join("Microsoft"));
            sealed.push(d.join("CarlUI"));
        }
        sealed.extend(own);
        menus.extend(quick);

        Self { keep: lows(keep), sealed: lows(sealed), menus: lows(menus) }
    }

    pub fn path_ok(&self, path: &str) -> bool {
        let p = low(path);
        let b = p.as_bytes();
        if b.len() < 4 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
            return false;
        }
        // Joker karakterler: Windows'un silme işlemi bunları genişletir.
        if p[2..].contains(['*', '?', '"', '<', '>', '|', ':']) || p.split('\\').any(|c| c.is_empty() || c == "." || c == "..") {
            return false;
        }
        if self.keep.iter().any(|k| *k == p || under(k, &p)) {
            return false;
        }
        self.menus.iter().any(|m| under(&p, m)) || !self.sealed.iter().any(|s| *s == p || under(&p, s))
    }
}

/// Yalnızca `Software` altındaki uygulama anahtarları ve bir uygulamanın kendi
/// kaldırma kaydı silinebilir.
pub fn key_ok(key: &str) -> bool {
    let up = key.to_uppercase();
    let parts: Vec<&str> = up.split('\\').collect();
    if parts.len() < 3 || parts.iter().any(|s| s.is_empty()) || !matches!(parts[0], "HKCU" | "HKLM") || parts[1] != "SOFTWARE" {
        return false;
    }
    let rest = if parts[2] == "WOW6432NODE" { &parts[3..] } else { &parts[2..] };
    match rest {
        [] => false,
        ["MICROSOFT", "WINDOWS", "CURRENTVERSION", "UNINSTALL", entry] => !entry.starts_with("CARLUI"),
        // Uygulamanın kendi "uygulama yolu" ve "Birlikte aç" kaydı.
        ["MICROSOFT", "WINDOWS", "CURRENTVERSION", "APP PATHS", entry] | ["CLASSES", "APPLICATIONS", entry] => !entry.starts_with("CARLUI"),
        // Uygulamanın COM sunucusu / kabuk eklentisi ve kendi dosya türü.
        ["CLASSES", "CLSID", g] | ["CLASSES", "WOW6432NODE", "CLSID", g] => guid(g),
        ["CLASSES", progid] => progid_ok(progid),
        [first, ..] => !SEALED_KEYS.contains(first),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guard() -> Guard {
        let menu = r"C:\Users\A\AppData\Roaming\Microsoft\Windows\Start Menu\Programs";
        let v = |l: &[&str]| l.iter().map(|s| low(s)).collect();
        Guard {
            keep: v(&[r"C:\Program Files", r"C:\Users\A", r"C:\Users\A\AppData\Roaming", r"C:\Users\A\Desktop", r"C:\Windows", menu]),
            sealed: v(&[r"C:\Windows", r"C:\Program Files\Common Files", r"C:\Users\A\AppData\Roaming\Microsoft", r"C:\CarlUI"]),
            menus: v(&[menu]),
        }
    }

    #[test]
    fn app_folders_pass() {
        let g = guard();
        assert!(g.path_ok(r"C:\Program Files\Foo"));
        assert!(g.path_ok(r"C:\Users\A\AppData\Roaming\Foo\"));
        assert!(g.path_ok(r"D:\Games\Foo"));
        assert!(g.path_ok(r"C:\Users\A\Desktop\Foo.lnk"));
        assert!(g.path_ok(r"C:\Users\A\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Foo"));
    }

    #[test]
    fn roots_and_their_parents_are_refused() {
        let g = guard();
        for p in [r"C:\", "C:", r"D:\", r"C:\Program Files", r"C:\Users", r"C:\Users\A", r"C:\Users\A\AppData", r"C:\USERS\a\Desktop\", r"C:\Windows", r"C:\Users\A\AppData\Roaming\Microsoft\Windows\Start Menu\Programs", r"C:\Users\A\AppData\Roaming\Microsoft\Windows\Start Menu"] {
            assert!(!g.path_ok(p), "{p}");
        }
    }

    #[test]
    fn sealed_trees_are_refused() {
        let g = guard();
        for p in [r"C:\Windows\System32\drivers", r"C:\Program Files\Common Files\Foo", r"C:\Users\A\AppData\Roaming\Microsoft\Teams", r"C:\CarlUI\carlui.exe"] {
            assert!(!g.path_ok(p), "{p}");
        }
    }

    #[test]
    fn tricky_paths_are_refused() {
        let g = guard();
        for p in [r"\\server\share\Foo", r"C:\Program Files\Foo\..\..\Windows", r"C:\Program Files\*", r"C:\Program Files\Fo?", "Foo", "", r"C:\Program Files\Foo:stream", r"C:\Foo\\Bar"] {
            assert!(!g.path_ok(p), "{p}");
        }
    }

    #[test]
    fn keys() {
        for k in [r"HKCU\Software\Foo", r"HKLM\SOFTWARE\Foo\Bar", r"HKLM\SOFTWARE\WOW6432Node\Foo", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Foo"] {
            assert!(key_ok(k), "{k}");
        }
        for k in [r"HKCU\Software", r"HKLM\SOFTWARE\Microsoft", r"HKLM\SOFTWARE\Microsoft\Windows", r"HKLM\SYSTEM\CurrentControlSet", r"HKCU\Software\Classes\Foo", r"HKLM\SOFTWARE\WOW6432Node", r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Foo", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Foo\Bar", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\CarlUI", r"HKCR\Foo", r"HKCU\Software\Foo\\"] {
            assert!(!key_ok(k), "{k}");
        }
    }

    #[test]
    fn app_registrations() {
        for k in [r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\foo.exe", r"HKCU\Software\Classes\Applications\foo.exe", r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths\foo.exe"] {
            assert!(key_ok(k), "{k}");
        }
        for k in [r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths", r"HKCU\Software\Classes\Applications", r"HKCU\Software\Classes\Applications\foo.exe\shell", r"HKCU\Software\Classes\.txt"] {
            assert!(!key_ok(k), "{k}");
        }
    }

    #[test]
    fn class_keys() {
        for k in [r"HKCU\Software\Classes\VLC.mp4", r"HKLM\SOFTWARE\Classes\Foo.Project.1", r"HKLM\SOFTWARE\Classes\CLSID\{0A1B2C3D-0000-1111-2222-333344445555}", r"HKLM\SOFTWARE\Classes\WOW6432Node\CLSID\{0a1b2c3d-0000-1111-2222-333344445555}", r"HKLM\SOFTWARE\WOW6432Node\Classes\CLSID\{0A1B2C3D-0000-1111-2222-333344445555}"] {
            assert!(key_ok(k), "{k}");
        }
        for k in [r"HKCU\Software\Classes\txtfile", r"HKCU\Software\Classes\.mp4", r"HKCU\Software\Classes\Microsoft.PowerShellScript.1", r"HKCU\Software\Classes\Windows.Foo", r"HKCU\Software\Classes\VLC.", r"HKCU\Software\Classes\CLSID", r"HKCU\Software\Classes\CLSID\notaguid", r"HKCU\Software\Classes\CLSID\{0A1B2C3D-0000-1111-2222-333344445555}\InprocServer32", r"HKCU\Software\Classes\VLC.mp4\shell", r"HKCU\Software\Classes\*", r"HKCU\Software\Classes\CarlUI.File"] {
            assert!(!key_ok(k), "{k}");
        }
    }

    #[test]
    fn open_with_values() {
        assert!(value_ok(r"HKCU\Software\Classes\.mp4\OpenWithProgids", "VLC.mp4"));
        assert!(value_ok(r"HKLM\SOFTWARE\Classes\.foo\OpenWithProgids", "Foo.File"));
        assert!(!value_ok(r"HKCU\Software\Classes\.mp4", "VLC.mp4"));
        assert!(!value_ok(r"HKCU\Software\Classes\.\OpenWithProgids", "x"));
        assert!(!value_ok(r"HKCU\Software\Classes\mp4\OpenWithProgids", "x"));
        assert!(!value_ok(r"HKLM\SYSTEM\CurrentControlSet\Services\Foo", "ImagePath"));
    }

    #[test]
    fn startup_values() {
        assert!(value_ok(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "Foo"));
        assert!(value_ok(r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run", "Foo"));
        assert!(value_ok(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder", "Foo.lnk"));
        assert!(!value_ok(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", ""));
        assert!(!value_ok(r"HKCU\Software\Microsoft\Windows\CurrentVersion", "Foo"));
        assert!(!value_ok(r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager", "PendingFileRenameOperations"));
        assert_eq!(run_keys().len(), 12);
    }

    #[test]
    fn services_and_tasks() {
        assert!(service_ok("FooUpdater") && service_ok("Foo Update Service"));
        for s in ["", "-x", "a\\b", "a\"b", "a&b"] {
            assert!(!service_ok(s), "{s}");
        }
        assert!(task_ok(r"\FooUpdate") && task_ok(r"\Foo\Daily Check"));
        for t in [r"FooUpdate", r"\Microsoft\Windows\Defrag", r"\", r"\Foo\..\Microsoft", r"\Foo\\Bar", "\\Foo\"x"] {
            assert!(!task_ok(t), "{t}");
        }
    }

    #[test]
    fn overlap() {
        assert!(overlaps(r"C:\A\B", r"c:\a\b\"));
        assert!(overlaps(r"C:\A", r"C:\A\B"));
        assert!(overlaps(r"C:\A\B", r"C:\A"));
        assert!(!overlaps(r"C:\A\B", r"C:\A\BC"));
    }
}
