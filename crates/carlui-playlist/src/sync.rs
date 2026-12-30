//! Eşitleme: iki liste eşlenir; birine eklenen şarkı ötekine de eklenir.
//! Silinenler taşınmaz (yanlışlıkla silinen liste ötekini de boşaltmasın).
//! Yazılamayan taraf (başkasının listesi, Deezer, iTunes) yalnızca kaynaktır.
//!
//! Eşlemeler `playlist-sync.json`'da durur. Açık eşleme varken
//! `playlist-sync.on` dosyası da vardır: `carlui` onun yaşına bakıp saatte
//! bir `carlui-playlist.exe --sync` çalıştırır, dosyayı biz tazeleriz.

use crate::{
    accounts::write,
    matching::{best, SURE},
    model::{ListRef, Track},
    net::Stop,
    services,
};
use carlui_core::paths;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0},
        System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
    },
};

const KEEP_MISSING: usize = 100;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pair {
    pub a: ListRef,
    pub b: ListRef,
    pub on: bool,
    /// İşlenmiş şarkıların anahtarları.
    #[serde(default)]
    pub seen_a: BTreeSet<String>,
    #[serde(default)]
    pub seen_b: BTreeSet<String>,
    /// Son çalışma (Unix saniyesi); 0 = hiç.
    #[serde(default)]
    pub last: u64,
    /// Son çalışmada eklenen.
    #[serde(default)]
    pub added: usize,
    /// Son çalışmanın hatası.
    #[serde(default)]
    pub error: Option<String>,
    /// Karşı tarafta bulunamayanlar.
    #[serde(default)]
    pub missing: Vec<String>,
}

impl Pair {
    pub fn new(a: ListRef, b: ListRef) -> Self {
        Pair { a, b, on: true, seen_a: BTreeSet::new(), seen_b: BTreeSet::new(), last: 0, added: 0, error: None, missing: Vec::new() }
    }

    pub fn same(&self, o: &Pair) -> bool {
        let k = |l: &ListRef| (l.service, l.id.clone());
        (k(&self.a), k(&self.b)) == (k(&o.a), k(&o.b)) || (k(&self.a), k(&self.b)) == (k(&o.b), k(&o.a))
    }

    pub fn two_way(&self) -> bool {
        services::writable(&self.a) && services::writable(&self.b)
    }
}

/// Süreçler arası kilit; bırakılınca açılır.
struct Guard(HANDLE);

impl Guard {
    fn take(name: PCWSTR, wait_ms: u32) -> Option<Guard> {
        unsafe {
            let h = CreateMutexW(None, false, name).ok()?;
            let r = WaitForSingleObject(h, wait_ms);
            if r == WAIT_OBJECT_0 || r == WAIT_ABANDONED {
                return Some(Guard(h));
            }
            let _ = CloseHandle(h);
            None
        }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

fn file() -> PathBuf {
    paths::data_dir().join("playlist-sync.json")
}

fn flag() -> PathBuf {
    paths::data_dir().join("playlist-sync.on")
}

pub fn load() -> Vec<Pair> {
    std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Dosyayı kilit altında okuyup değiştirir: pencere ve arka plan birbirini ezmez.
fn change(f: impl FnOnce(&mut Vec<Pair>)) -> bool {
    let Some(_g) = Guard::take(w!("Local\\CarlUI.PlaylistSync.File"), 5000) else { return false };
    let mut v = load();
    f(&mut v);
    let ok = write(&file(), &v);
    if v.iter().any(|p| p.on) {
        if !flag().exists() {
            let _ = std::fs::write(flag(), b"");
        }
    } else {
        let _ = std::fs::remove_file(flag());
    }
    ok
}

/// Eşlemeyi ekler; aynısı varsa yenisiyle değiştirir.
pub fn put(p: Pair) -> bool {
    change(|v| {
        v.retain(|x| !x.same(&p));
        v.push(p);
    })
}

pub fn remove(p: &Pair) -> bool {
    change(|v| v.retain(|x| !x.same(p)))
}

pub fn set_on(p: &Pair, on: bool) -> bool {
    change(|v| v.iter_mut().filter(|x| x.same(p)).for_each(|x| x.on = on))
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Hedefte arama ve ekleme (testte sahtesi kullanılır).
trait Side {
    fn find(&mut self, t: &Track) -> Result<Option<Track>, Stop>;
    fn add(&mut self, t: &Track) -> Result<bool, Stop>;
}

struct Live<'a>(&'a ListRef, &'a AtomicBool);

impl Side for Live<'_> {
    fn find(&mut self, t: &Track) -> Result<Option<Track>, Stop> {
        if self.1.load(Ordering::Relaxed) {
            return Err(Stop::Cancelled);
        }
        Ok(services::find(self.0.service, t, &[])?.map(|(t, _)| t))
    }

    fn add(&mut self, t: &Track) -> Result<bool, Stop> {
        Ok(services::add(self.0, std::slice::from_ref(&t.id))? > 0)
    }
}

/// `from`'daki yeni şarkıları `to`'ya geçirir. Yarıda kalırsa işlenenler
/// işaretlidir, kalanlar sonraki çalışmada sürer.
fn pass(from: &[Track], seen_from: &mut BTreeSet<String>, to: &mut Vec<Track>, seen_to: &mut BTreeSet<String>, side: &mut dyn Side, missing: &mut Vec<String>) -> Result<usize, (usize, Stop)> {
    let mut added = 0;
    for t in from {
        if seen_from.contains(&t.key()) {
            continue;
        }
        // Karşıda zaten var mı?
        let mut there = best(t, to).filter(|(_, s)| *s >= SURE).map(|(h, _)| h);
        if there.is_none() {
            match side.find(t).map_err(|e| (added, e))? {
                Some(h) => {
                    if !to.iter().any(|x| x.key() == h.key()) {
                        if side.add(&h).map_err(|e| (added, e))? {
                            added += 1;
                            to.push(h.clone());
                        } else {
                            missing.push(t.label());
                        }
                    }
                    there = Some(h);
                }
                None => missing.push(t.label()),
            }
        }
        seen_from.insert(t.key());
        if let Some(h) = there {
            seen_to.insert(h.key());
        }
    }
    Ok(added)
}

fn run_pair(p: &mut Pair, cancel: &AtomicBool) -> Result<(), Stop> {
    p.added = 0;
    let mut go = |_: usize| !cancel.load(Ordering::Relaxed);
    let mut a = services::read(&p.a, &mut go)?.tracks;
    let mut b = services::read(&p.b, &mut go)?.tracks;
    if services::writable(&p.b) {
        let r = pass(&a, &mut p.seen_a, &mut b, &mut p.seen_b, &mut Live(&p.b, cancel), &mut p.missing);
        p.added += r.as_ref().map_or_else(|(n, _)| *n, |n| *n);
        r.map_err(|(_, e)| e)?;
    }
    if services::writable(&p.a) {
        let r = pass(&b, &mut p.seen_b, &mut a, &mut p.seen_a, &mut Live(&p.a, cancel), &mut p.missing);
        p.added += r.as_ref().map_or_else(|(n, _)| *n, |n| *n);
        r.map_err(|(_, e)| e)?;
    }
    Ok(())
}

/// Açık eşlemeleri (ya da yalnız `only`'yi) çalıştırır. Başka bir eşitleme
/// sürüyorsa bir şey yapmaz ve `false` döner.
pub fn run(only: Option<&Pair>, cancel: &AtomicBool, on: &dyn Fn()) -> bool {
    let Some(_g) = Guard::take(w!("Local\\CarlUI.PlaylistSync.Run"), 0) else { return false };
    if flag().exists() {
        // Sonraki saatlik çalışma bu andan sayılır.
        let _ = std::fs::write(flag(), now().to_string());
    }
    for mut p in load().into_iter().filter(|p| only.map_or(p.on, |o| p.same(o))) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let r = run_pair(&mut p, cancel);
        p.last = now();
        p.error = r.err().map(|e| e.text());
        let extra = p.missing.len().saturating_sub(KEEP_MISSING);
        p.missing.drain(..extra);
        info!("eşitleme {} ↔ {}: {} eklendi{}", p.a.service.name(), p.b.service.name(), p.added, p.error.as_ref().map(|e| format!(", {e}")).unwrap_or_default());
        // Bu arada kapatıldı ya da silindiyse o karar korunur.
        change(|v| {
            if let Some(x) = v.iter_mut().find(|x| x.same(&p)) {
                let on = x.on;
                *x = Pair { on, ..p };
            }
        });
        on();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Service;

    fn t(id: &str, title: &str) -> Track {
        Track { id: id.into(), title: title.into(), artists: vec!["Tarkan".into()], ..Default::default() }
    }

    /// Katalog: aranan ad varsa "y:ad" kimliğiyle bulunur; `left` ekleme sonrası kota biter.
    struct Fake {
        songs: Vec<&'static str>,
        left: usize,
        finds: usize,
    }

    impl Side for Fake {
        fn find(&mut self, x: &Track) -> Result<Option<Track>, Stop> {
            self.finds += 1;
            Ok(self.songs.iter().find(|s| **s == x.title).map(|s| t(&format!("y:{s}"), s)))
        }
        fn add(&mut self, _: &Track) -> Result<bool, Stop> {
            if self.left == 0 {
                return Err(Stop::Quota);
            }
            self.left -= 1;
            Ok(true)
        }
    }

    #[test]
    fn yeni_sarki_gecer_geri_donmez() {
        let a = vec![t("1", "Dudu"), t("2", "Kuzu Kuzu"), t("3", "Yok Böyle")];
        let mut b = vec![t("y:Dudu", "Dudu")];
        let (mut sa, mut sb, mut miss) = (BTreeSet::new(), BTreeSet::new(), Vec::new());
        let mut f = Fake { songs: vec!["Dudu", "Kuzu Kuzu"], left: 9, finds: 0 };
        // Dudu karşıda var, Kuzu Kuzu eklenir, üçüncüsü bulunamaz.
        assert_eq!(pass(&a, &mut sa, &mut b, &mut sb, &mut f, &mut miss), Ok(1));
        assert_eq!((sa.len(), sb.len(), miss.len(), b.len(), f.finds), (3, 2, 1, 2, 2));
        // İkinci çalışma hiçbir şey aramaz; ters yön eklenenleri geri göndermez.
        assert_eq!(pass(&a, &mut sa, &mut b, &mut sb, &mut f, &mut miss), Ok(0));
        let mut a2 = a.clone();
        assert_eq!(pass(&b.clone(), &mut sb, &mut a2, &mut sa, &mut f, &mut miss), Ok(0));
        assert_eq!((a2.len(), f.finds), (3, 2));
    }

    #[test]
    fn kota_bitince_kalan_sonra_surer() {
        let a = vec![t("1", "Dudu"), t("2", "Kuzu Kuzu")];
        let (mut b, mut sa, mut sb, mut miss) = (Vec::new(), BTreeSet::new(), BTreeSet::new(), Vec::new());
        let mut f = Fake { songs: vec!["Dudu", "Kuzu Kuzu"], left: 1, finds: 0 };
        assert_eq!(pass(&a, &mut sa, &mut b, &mut sb, &mut f, &mut miss), Err((1, Stop::Quota)));
        f.left = 5;
        assert_eq!(pass(&a, &mut sa, &mut b, &mut sb, &mut f, &mut miss), Ok(1));
        assert_eq!((b.len(), miss.len()), (2, 0));
    }

    #[test]
    fn yon_ve_aynilik() {
        let l = |s, id: &str, own| ListRef { service: s, id: id.into(), name: String::new(), count: None, own };
        let p = Pair::new(l(Service::Deezer, "1", false), l(Service::Spotify, "2", true));
        assert!(!p.two_way());
        assert!(Pair::new(l(Service::Spotify, "2", true), l(Service::YouTube, "3", true)).two_way());
        assert!(p.same(&Pair::new(p.b.clone(), p.a.clone())));
    }
}
