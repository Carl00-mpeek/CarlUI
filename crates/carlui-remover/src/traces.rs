//! Windows'un uygulama adına tuttuğu dağınık izler: dosya ilişkilendirmeleri,
//! COM/kabuk eklentileri, "son çalıştırılanlar" önbellekleri, uyumluluk
//! kayıtları, kurulum klasörü sayaçları ve güvenlik duvarı kuralları.
//!
//! Hepsi yalnızca çapa (uygulamanın tek başına sahip olduğu kurulum klasörü)
//! varsa ve kaydın kendisi o klasörün içini gösteriyorsa sayılır; ad
//! benzerliği tek başına yetmez. Silinebilecek anahtar ve değerlerin son
//! denetimi yine `safety`'dedir.

use crate::{
    leftovers::{points, Kind, Left},
    names::{norm, Names},
    reg::Key,
    safety,
};
use std::collections::HashSet;

/// Değer ADI bir dosya/klasör yolu olan izler (`C:\Foo\foo.exe.FriendlyAppName`).
pub const NAME_IS_PATH: &[&str] = &[
    r"HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache",
    r"HKCU\Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store",
    r"HKCU\Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers",
    r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers",
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\Folders",
];

/// Değer VERİSİNDEKİ `App=` alanı programı gösteren güvenlik duvarı kuralları.
pub const FIREWALL: &str = r"HKLM\SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules";

const CLASS_ROOTS: &[&str] = &[r"HKCU\Software\Classes", r"HKLM\SOFTWARE\Classes"];

/// `%ProgramFiles%\Foo` → `C:\Program Files\Foo`. Bilinmeyen değişken olduğu gibi kalır.
pub fn expand(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        match tail.find('%') {
            Some(j) if j > 0 => {
                let name = &tail[..j];
                match std::env::var(name) {
                    Ok(v) => out.push_str(&v),
                    Err(_) => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &tail[j + 1..];
            }
            _ => {
                out.push('%');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Güvenlik duvarı kural metnindeki program yolu: `…|App=C:\Foo\foo.exe|…`.
pub fn firewall_app(rule: &str) -> Option<String> {
    rule.split('|').find_map(|f| {
        let (k, v) = f.split_once('=')?;
        (k.eq_ignore_ascii_case("app") && !v.trim().is_empty()).then(|| expand(v.trim()))
    })
}

/// `VLC.mp4`, `Foo.Project.1` gibi bir ProgID'nin ilk parçası uygulamanın adı mı?
pub fn progid_of(progid: &str, want: &Names) -> bool {
    let Some((head, tail)) = progid.split_once('.') else { return false };
    let h = norm(head);
    !tail.is_empty() && !h.is_empty() && (want.top.contains(&h) || want.scoped.contains(&h) || want.pubs.contains(&h))
}

fn default_points(path: &str, anchor: &str) -> bool {
    Key::open(path).and_then(|k| k.string("")).is_some_and(|d| points(&expand(&d), anchor))
}

/// Uygulamanın dosya türleri (ProgID) ve COM sunucuları (CLSID). Bulunan
/// ProgID adları `progids`'e eklenir: uzantıların "Birlikte aç" listesinden
/// de temizlenirler.
pub fn class_keys(anchor: &str, want: &Names, out: &mut Vec<String>, progids: &mut HashSet<String>) {
    for root in CLASS_ROOTS {
        let Some(k) = Key::open(root) else { continue };
        for sub in k.subkeys() {
            if sub.starts_with('.') || !progid_of(&sub, want) {
                continue;
            }
            let p = format!(r"{root}\{sub}");
            if default_points(&format!(r"{p}\shell\open\command"), anchor) || default_points(&format!(r"{p}\DefaultIcon"), anchor) {
                progids.insert(sub.to_lowercase());
                out.push(p);
            }
        }
        for clsid in [format!(r"{root}\CLSID"), format!(r"{root}\WOW6432Node\CLSID")] {
            let Some(k) = Key::open(&clsid) else { continue };
            for g in k.subkeys() {
                let p = format!(r"{clsid}\{g}");
                if ["InprocServer32", "LocalServer32"].iter().any(|s| default_points(&format!(r"{p}\{s}"), anchor)) {
                    out.push(p);
                }
            }
        }
    }
}

/// Uzantıların `OpenWithProgids` listesinde kalan, silinen ProgID'ler.
pub fn open_with(progids: &HashSet<String>, on: bool) -> Vec<Left> {
    let mut out = Vec::new();
    if progids.is_empty() {
        return out;
    }
    for root in CLASS_ROOTS {
        let Some(k) = Key::open(root) else { continue };
        for ext in k.subkeys().into_iter().filter(|s| s.starts_with('.')) {
            let p = format!(r"{root}\{ext}\OpenWithProgids");
            let Some(o) = Key::open(&p) else { continue };
            for v in o.values() {
                if progids.contains(&v.to_lowercase()) && safety::value_ok(&p, &v) {
                    out.push(Left { value: v, ..Left::new(Kind::Value, p.clone(), on) });
                }
            }
        }
    }
    out
}

/// Önbellek, uyumluluk, kurulum sayacı ve güvenlik duvarı izleri.
pub fn values(anchor: &str, on: bool) -> Vec<Left> {
    let mut out = Vec::new();
    for key in NAME_IS_PATH {
        let Some(k) = Key::open(key) else { continue };
        for v in k.values() {
            if points(&v, anchor) && safety::value_ok(key, &v) {
                out.push(Left { value: v, ..Left::new(Kind::Value, key.to_string(), on) });
            }
        }
    }
    if let Some(k) = Key::open(FIREWALL) {
        for v in k.values() {
            let hit = k.string(&v).and_then(|r| firewall_app(&r)).is_some_and(|app| points(&app, anchor));
            if hit && safety::value_ok(FIREWALL, &v) {
                out.push(Left { value: v, ..Left::new(Kind::Value, FIREWALL.to_string(), on) });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_vars_expand() {
        std::env::set_var("CARLUI_TEST_PF", r"C:\Program Files");
        assert_eq!(expand(r"%CARLUI_TEST_PF%\Foo\foo.exe"), r"C:\Program Files\Foo\foo.exe");
        assert_eq!(expand(r"%NO_SUCH_VAR_X%\a"), r"%NO_SUCH_VAR_X%\a");
        assert_eq!(expand("100% sure"), "100% sure");
        assert_eq!(expand("%%"), "%%");
        assert_eq!(expand("plain"), "plain");
    }

    #[test]
    fn firewall_rule_program() {
        let r = r"v2.30|Action=Allow|Active=TRUE|Dir=In|Protocol=6|App=C:\Games\Foo\foo.exe|Name=Foo|";
        assert_eq!(firewall_app(r).as_deref(), Some(r"C:\Games\Foo\foo.exe"));
        assert!(points(&firewall_app(r).unwrap(), r"C:\Games\Foo"));
        assert_eq!(firewall_app("v2.30|Action=Allow|Name=Core Networking|"), None);
        assert_eq!(firewall_app("v2.30|App=|"), None);
    }

    #[test]
    fn progid_needs_app_name() {
        let app = crate::apps::App { name: "VLC media player".into(), publisher: "VideoLAN".into(), location: r"C:\Program Files\VideoLAN\VLC".into(), ..Default::default() };
        let want = Names::of(&app);
        assert!(progid_of("VLC.mp4", &want));
        assert!(progid_of("VideoLAN.VLC.1", &want));
        assert!(!progid_of("txtfile", &want));
        assert!(!progid_of("Word.Document.8", &want));
        assert!(!progid_of("VLC.", &want));
    }

    #[test]
    fn name_is_path_values_match_folder() {
        assert!(points(r"C:\Program Files\Foo\foo.exe.FriendlyAppName", r"C:\Program Files\Foo"));
        assert!(points(r"C:\Program Files\Foo\", r"C:\Program Files\Foo"));
        assert!(!points(r"C:\Program Files\FooBar\x.exe.ApplicationCompany", r"C:\Program Files\Foo"));
    }

    /// Gerçek kayıt defterini okur (yazmaz): var olmayan bir klasör için hiçbir
    /// iz çıkmamalı ve tüm sınıf ağacını gezmek makul sürmeli.
    #[test]
    fn real_registry_finds_nothing_for_missing_folder() {
        let anchor = r"C:\CarlUI-test-yok-7f3a";
        let app = crate::apps::App { name: "CarlUI Test Yok".into(), location: anchor.into(), ..Default::default() };
        let want = Names::of(&app);
        let t = std::time::Instant::now();
        let (mut keys, mut ids) = (Vec::new(), HashSet::new());
        class_keys(anchor, &want, &mut keys, &mut ids);
        assert!(keys.is_empty() && ids.is_empty(), "{keys:?}");
        assert!(values(anchor, true).is_empty());
        assert!(t.elapsed() < std::time::Duration::from_secs(20), "{:?}", t.elapsed());
    }

    /// Elle çalıştırılan tanı: `CARLUI_TRACE_APP="Ad|Yayıncı|Klasör"` için bulunan izler.
    /// `cargo test -p carlui-remover --release trace_probe -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn trace_probe() {
        let spec = std::env::var("CARLUI_TRACE_APP").unwrap_or_else(|_| r"Mozilla Firefox|Mozilla|C:\Program Files\Mozilla Firefox".into());
        let mut it = spec.split('|');
        let (name, publisher, location) = (it.next().unwrap_or(""), it.next().unwrap_or(""), it.next().unwrap_or(""));
        let app = crate::apps::App { name: name.into(), publisher: publisher.into(), location: location.into(), ..Default::default() };
        let want = Names::of(&app);
        let (mut keys, mut ids) = (Vec::new(), HashSet::new());
        class_keys(location, &want, &mut keys, &mut ids);
        keys.iter().for_each(|k| println!("anahtar  {k}"));
        open_with(&ids, true).iter().chain(values(location, true).iter()).for_each(|v| println!("değer    {}", v.label()));
    }

    #[test]
    fn trace_keys_are_allowed_values() {
        for k in NAME_IS_PATH.iter().chain([&FIREWALL]) {
            assert!(safety::value_ok(k, "x"), "{k}");
        }
    }
}
