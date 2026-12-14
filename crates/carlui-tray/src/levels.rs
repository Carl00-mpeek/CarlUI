//! Bu modül "uygulamanın sesini kıstım, kapatıp açınca yine %100" sorununu
//! çözüyor. Uygulama başına sesi normalde Windows hatırlar; ama bazı
//! bilgisayarlarda hatırlamıyor (oturum kapanınca düzey kayboluyor). Bu yüzden
//! CarlUI kendi kaydını tutar (`%LOCALAPPDATA%\CarlUI\app-volumes.json`):
//! - Yeni bir ses oturumu açılınca o uygulamanın kayıtlı düzeyi uygulanır.
//! - Açık bir oturumun düzeyi değişince (panelden, medya kartından ya da
//!   Windows'un karıştırıcısından) yeni düzey kaydedilir.
//!
//! Kayıt exe'nin tam yoluyla değil dosya adıyla tutulur: Discord ve Roblox gibi
//! uygulamaların klasörü her sürümde değişir.

use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

const TICK: Duration = Duration::from_millis(500);
/// Uygulamalar açılırken kendi sesini kurabilir; bu süredeki değişiklikler
/// kullanıcının seçimi sayılmaz.
const GRACE: Duration = Duration::from_secs(5);
/// Sistem seslerinin anahtarı (gerçek bir exe adıyla çakışmaz).
const SYSTEM: &str = ":system";

#[derive(Clone, Copy, Debug)]
pub struct Level {
    pub volume: f32,
    pub muted: bool,
}

impl Level {
    fn same(self, o: Level) -> bool {
        self.muted == o.muted && (self.volume - o.volume).abs() < 0.005
    }
}

/// Exe yolundan kayıt anahtarı; boş yol sistem sesleridir.
pub fn key(exe: &str) -> String {
    if exe.is_empty() {
        return SYSTEM.into();
    }
    exe.rsplit(['\\', '/']).next().unwrap_or(exe).to_lowercase()
}

/// Kayıtlı düzeyler.
#[derive(Default)]
struct Store {
    map: BTreeMap<String, Level>,
    dirty: bool,
}

impl Store {
    fn parse(text: &str) -> Self {
        let mut map = BTreeMap::new();
        if let Ok(serde_json::Value::Object(o)) = serde_json::from_str(text) {
            for (k, v) in o {
                let Some(volume) = v["volume"].as_f64() else { continue };
                map.insert(k, Level { volume: (volume as f32).clamp(0.0, 1.0), muted: v["muted"].as_bool().unwrap_or(false) });
            }
        }
        Self { map, dirty: false }
    }

    fn json(&self) -> String {
        let o: serde_json::Map<String, serde_json::Value> =
            self.map.iter().map(|(k, l)| (k.clone(), serde_json::json!({ "volume": l.volume, "muted": l.muted }))).collect();
        serde_json::Value::Object(o).to_string()
    }

    fn put(&mut self, key: &str, l: Level) {
        if !self.map.get(key).is_some_and(|old| old.same(l)) {
            self.map.insert(key.into(), l);
            self.dirty = true;
        }
    }
}

/// İzlenen bir ses oturumu.
struct Seen {
    key: String,
    since: Instant,
    /// Önceki yoklamadaki düzey.
    last: Level,
    /// Hesaba katılmış son düzey.
    settled: Level,
}

/// Açık oturumlar (oturum kimliğine göre).
#[derive(Default)]
struct Tracker {
    seen: HashMap<String, Seen>,
}

impl Tracker {
    /// Bir oturumun şu anki düzeyini işler. Oturum yeniyse ve uygulamanın
    /// kaydı varsa uygulanması gereken düzeyi döndürür.
    fn observe(&mut self, store: &mut Store, id: &str, now: Level, at: Instant, exe_key: impl FnOnce() -> Option<String>) -> Option<Level> {
        let Some(s) = self.seen.get_mut(id) else {
            let key = exe_key()?;
            let saved = store.map.get(&key).copied();
            let l = saved.unwrap_or(now);
            self.seen.insert(id.into(), Seen { key, since: at, last: l, settled: l });
            return saved.filter(|l| !l.same(now));
        };
        if at.duration_since(s.since) < GRACE {
            s.settled = now;
        } else if now.same(s.last) && !now.same(s.settled) {
            // Düzey iki yoklamada aynı: sürükleme ya da kısılarak kapanma bitti.
            s.settled = now;
            store.put(&s.key, now);
        }
        s.last = now;
        None
    }

    fn keep(&mut self, alive: &[String]) {
        self.seen.retain(|id, _| alive.contains(id));
    }
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);

fn file() -> PathBuf {
    carlui_core::paths::data_dir().join("app-volumes.json")
}

fn lock() -> MutexGuard<'static, Option<Store>> {
    STORE.lock().unwrap_or_else(|e| e.into_inner())
}

fn load() -> Store {
    Store::parse(&std::fs::read_to_string(file()).unwrap_or_default())
}

/// Panelden seçilen düzeyi kaydeder (diske izleyici yazar).
pub fn remember(exe: &str, volume: f32, muted: bool) {
    lock().get_or_insert_with(load).put(&key(exe), Level { volume, muted });
}

/// Yazılmamış değişiklik varsa diske yazar.
pub fn flush() {
    let mut g = lock();
    let Some(s) = g.as_mut().filter(|s| s.dirty) else { return };
    // Yazılamazsa her yoklamada yeniden denenip günlük dolmasın.
    s.dirty = false;
    if let Err(e) = write(&file(), &s.json()) {
        carlui_core::warn!("uygulama ses düzeyleri kaydedilemedi: {e}");
    }
}

/// Yarım kalan yazma eski kaydı bozmasın: önce geçici dosya, sonra yer değiştirme.
fn write(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// Ses oturumlarını izlemeye başlar.
pub fn start() {
    std::thread::spawn(|| {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut tracker = Tracker::default();
        loop {
            tick(&mut tracker);
            flush();
            std::thread::sleep(TICK);
        }
    });
}

fn tick(tracker: &mut Tracker) {
    // Aygıt o an yoksa (kulaklık kapandı) oturumlar da kapanmıştır.
    let sessions = crate::audio::sessions();
    let mut alive = Vec::with_capacity(sessions.len());
    for s in &sessions {
        let now = Level { volume: s.volume, muted: s.muted };
        let apply = tracker.observe(lock().get_or_insert_with(load), &s.id, now, Instant::now(), || s.exe().map(|e| key(&e)));
        if let Some(l) = apply {
            s.apply(l.volume, l.muted);
        }
        alive.push(s.id.clone());
    }
    tracker.keep(&alive);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(volume: f32) -> Level {
        Level { volume, muted: false }
    }

    fn discord() -> Option<String> {
        Some(key(r"C:\Users\x\AppData\Local\Discord\app-1.0.9\Discord.exe"))
    }

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn anahtar_surum_klasorunden_etkilenmez() {
        assert_eq!(key(r"C:\a\app-1.0.9\Discord.exe"), key(r"C:\a\app-1.1.0\discord.exe"));
        assert_eq!(key(""), SYSTEM);
    }

    #[test]
    fn kapatilip_acilan_uygulamanin_sesi_geri_gelir() {
        let (mut st, mut tr, t) = (Store::default(), Tracker::default(), Instant::now());
        assert!(tr.observe(&mut st, "a", l(1.0), t, discord).is_none(), "kaydı olmayana dokunulmaz");
        // Kullanıcı sonradan kısar; düzey oturunca kaydedilir.
        tr.observe(&mut st, "a", l(0.4), t + secs(20), discord);
        assert!(st.map.is_empty(), "değişirken kaydedilmez");
        tr.observe(&mut st, "a", l(0.4), t + secs(21), discord);
        assert!(st.dirty);
        // Uygulama kapanır, %100'de yeni oturumla açılır.
        tr.keep(&[]);
        assert!(tr.seen.is_empty());
        let back = tr.observe(&mut st, "b", l(1.0), t + secs(60), discord).expect("kayıtlı düzey uygulanmalı");
        assert!(back.same(l(0.4)));
        assert!(tr.observe(&mut st, "b", l(0.4), t + secs(61), discord).is_none(), "yalnızca bir kez uygulanır");
    }

    #[test]
    fn acilista_kendi_sesini_kuran_uygulama_kaydi_ezmez() {
        let (mut st, mut tr, t) = (Store::default(), Tracker::default(), Instant::now());
        st.put("discord.exe", l(0.3));
        tr.observe(&mut st, "a", l(1.0), t, discord);
        for n in 1..20 {
            tr.observe(&mut st, "a", l(1.0), t + secs(n), discord);
        }
        assert!(st.map["discord.exe"].same(l(0.3)));
    }

    #[test]
    fn exe_adi_okunamayan_oturum_atlanir() {
        let (mut st, mut tr) = (Store::default(), Tracker::default());
        assert!(tr.observe(&mut st, "a", l(1.0), Instant::now(), || None).is_none());
        assert!(tr.seen.is_empty() && st.map.is_empty());
    }

    #[test]
    fn kayit_dosyasi_gidip_gelir_ve_bozuk_dosya_bos_sayilir() {
        let mut st = Store::default();
        st.put("a.exe", Level { volume: 0.25, muted: true });
        let back = Store::parse(&st.json());
        assert!(back.map["a.exe"].same(Level { volume: 0.25, muted: true }));
        assert!(Store::parse("{yarım").map.is_empty());
        assert!(Store::parse(r#"{"a.exe":5,"b.exe":{"volume":9}}"#).map["b.exe"].same(l(1.0)));
    }

    /// Gerçek WASAPI oturumuyla: `CARLUI_SES_TEST` ile adı verilen exe dışındaki
    /// hiçbir uygulamaya dokunmaz.
    #[test]
    #[ignore = "ses aygıtı ve çalışan bir deneme uygulaması ister"]
    fn canli_oturuma_kayitli_duzey_uygulanir() {
        let want = std::env::var("CARLUI_SES_TEST").expect("CARLUI_SES_TEST").to_lowercase();
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut st = Store::default();
        st.put(&want, l(0.35));
        let mut tr = Tracker::default();
        let find = || crate::audio::sessions().into_iter().find(|s| s.exe().is_some_and(|e| key(&e) == want));
        let s = (0..100).find_map(|_| find().or_else(|| { std::thread::sleep(Duration::from_millis(200)); None })).expect("deneme oturumu bulunamadı");
        let before = Level { volume: s.volume, muted: s.muted };
        let a = tr.observe(&mut st, &s.id, before, Instant::now(), || s.exe().map(|e| key(&e))).expect("uygulanmalı");
        s.apply(a.volume, a.muted);
        let after = find().expect("oturum kapandı");
        println!("önce {:.2}, sonra {:.2}", before.volume, after.volume);
        assert!(after.id == s.id && (after.volume - 0.35).abs() < 0.005);
    }
}
