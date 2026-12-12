//! Bu modül "Steam, Epic, torrent gibi başka programların indirmeleri de
//! adada görünsün" sorununu yönetici izni gerektirmeden şu yöntemle çözüyor:
//! saniyede bir fiziksel ağ bağdaştırıcılarının aldığı bayt ile her sürecin
//! diske yazdığı bayt okunur. İnternetten hızla veri gelirken aynı anda diske
//! de yazan süreç büyük olasılıkla o veriyi indirendir; üç saniye üst üste
//! aynı süreç çıkarsa hapta "↓ Steam · 1,2 GB · 48 MB/sn" görünür. Bu bir
//! tahmindir: dosya adı ve yüzde bilinmez, hız tüm bilgisayarın alım hızıdır.

use crate::notify::Note;
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::{PostMessageW, WM_TIMER},
};

const MB: f64 = 1024.0 * 1024.0;
/// Başlamak için en az bu alım hızı…
const START_RX: f64 = 1.0 * MB;
/// …ve en az bu yazma hızı.
const START_W: f64 = 0.5 * MB;
/// Başladıktan sonra bu hızın altı "durdu" sayılır.
const KEEP_RX: f64 = 0.125 * MB;
/// Sürmesi için süreç de en az bu hızla yazmalı. Steam, Discord gibi
/// programlar oyun/sesli sohbet sırasında hep biraz yazar; bu kırıntılar ve
/// oyunun ağ trafiği indirmeyi sonsuza dek açık tutmasın.
const KEEP_W: f64 = 0.25 * MB;
/// Bu kadar saniye üst üste aynı süreç çıkınca gösterilir.
const CONFIRM: u8 = 3;
/// Bu kadar saniye iz kalmazsa biter.
const GRACE: u8 = 6;

/// Diske yazsa da indirici olamayacak süreçler.
const SKIP: &[&str] = &["system", "registry", "memory compression", "msmpeng.exe", "searchindexer.exe", "mssense.exe"];

/// Gösterilen indirme: (ad, inen bayt, toplam (0 = bilinmiyor), bayt/sn).
static CUR: Mutex<Option<(String, u64, u64, f64)>> = Mutex::new(None);

pub fn current() -> Option<(String, u64, u64, f64)> {
    CUR.lock().ok().and_then(|c| c.clone())
}

/// Steam'in son yazdığı (oyun, inen) ve o andan beri ölçülen alım.
static STEAM: Mutex<Option<(String, u64, f64)>> = Mutex::new(None);

/// Program kendi ilerlemesini bir dosyaya yazıyorsa oradan ayrıntı alınır
/// (şimdilik Steam: oyunun adı, inen ve toplam bayt). Steam inen miktarı
/// yalnızca başlarken/dururken yazar; aradaki ilerleme ağ alımından eklenir.
fn detail(app: &str, got: u64, rx: f64, dt: f64) -> (String, u64, u64, f64) {
    match app {
        "Steam" => match crate::steam::downloading() {
            Some((game, base, total)) => {
                let Ok(mut s) = STEAM.lock() else { return (game, base, total, rx) };
                let extra = match s.as_mut() {
                    Some((g, b, e)) if *g == game && *b == base => {
                        *e += rx * dt;
                        *e
                    }
                    _ => {
                        *s = Some((game.clone(), base, 0.0));
                        0.0
                    }
                };
                (game, (base + extra as u64).min(total.saturating_sub(1)), total, rx)
            }
            None => (app.into(), got, 0, rx),
        },
        // Epic: yalnızca oyunun adı bilinir; inen ve hız ağdan.
        "Epic Games" => (crate::epic::downloading().unwrap_or_else(|| app.into()), got, 0, rx),
        _ => (app.into(), got, 0, rx),
    }
}

/// Oyun mağazası indirmeyi bitirdi mi (kendi kaydına göre). `None`: bu
/// program için kayıt okunmuyor, alımın kesilmesi yeterli.
fn launcher_done(app: &str, game: &str) -> Option<bool> {
    match app {
        "Steam" => Some(crate::steam::complete(game)),
        "Epic Games" if game != app => Some(crate::epic::complete(game)),
        _ => None,
    }
}

/// Exe adından okunur program adı.
fn label(exe: &str) -> String {
    known(exe).map_or_else(|| default_label(exe), Into::into)
}

/// Tanınan programın adı.
fn known(exe: &str) -> Option<&'static str> {
    let stem = exe.strip_suffix(".exe").or_else(|| exe.strip_suffix(".EXE")).unwrap_or(exe);
    let known = match stem.to_lowercase().as_str() {
        "steam" | "steamservice" => "Steam",
        "epicgameslauncher" | "epicwebhelper" => "Epic Games",
        "utorrent" => "µTorrent",
        "utweb" => "µTorrent Web",
        "bittorrent" => "BitTorrent",
        "qbittorrent" => "qBittorrent",
        "battle.net" | "agent" => "Battle.net",
        "eadesktop" | "eabackgroundservice" => "EA app",
        "upc" | "ubisoftconnect" => "Ubisoft Connect",
        "galaxyclient" | "galaxycommunication" => "GOG Galaxy",
        "riotclientservices" => "Riot Client",
        "firefox" => "Firefox",
        "chrome" => "Chrome",
        "msedge" => "Edge",
        "svchost" | "tiworker" | "mousocoreworker" | "wuauclt" => "Windows Update",
        "winstore.app" | "wsappx" => "Microsoft Store",
        _ => "",
    };
    (!known.is_empty()).then_some(known)
}

/// En çok yazan süreç, alımla birlikte indirme gibi görünüyorsa. `game`:
/// önde tam ekran oyun var; o sırada yalnızca bilinen indiriciler sayılır
/// (oyun, ses/sohbet ve kayıt programları yazarken ağdan da veri alır).
fn pick(rx: f64, writes: &[(u32, String, f64)], game: bool) -> Option<usize> {
    if rx < START_RX {
        return None;
    }
    let (i, w) = writes.iter().enumerate().max_by(|a, b| a.1 .2.total_cmp(&b.1 .2))?;
    // Video ve yayın izlerken bu programlar önbelleğe de yazar; 4K akış ~3 MB/sn'yi geçmez.
    let streaming = is_streaming(&w.1);
    if streaming && (rx < STREAM_RX || game) {
        return None;
    }
    if game && !is_downloader(&w.1) {
        return None;
    }
    (w.2 >= START_W && w.2 >= rx * 0.2).then_some(i)
}

/// Sürüyor mu: alım ve sürecin kendi yazımı birlikte devam etmeli.
fn keeps(rx: f64, write: f64, exe: &str) -> bool {
    let min_rx = if is_streaming(exe) { STREAM_KEEP_RX } else { KEEP_RX };
    rx >= min_rx && write >= KEEP_W
}

fn is_streaming(exe: &str) -> bool {
    STREAMING.contains(&exe.to_lowercase().as_str())
}

/// Bilinen indirme programı (oyun mağazası, torrent, Windows Update…).
fn is_downloader(exe: &str) -> bool {
    !is_streaming(exe) && known(exe).is_some()
}

fn default_label(exe: &str) -> String {
    let stem = exe.strip_suffix(".exe").or_else(|| exe.strip_suffix(".EXE")).unwrap_or(exe);
    let mut c = stem.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// Tarayıcılar ve yayın/görüşme uygulamaları: asıl işleri akış olduğu için
/// yalnızca akışın çıkamayacağı bir hızda indirme sayılırlar.
const STREAMING: &[&str] = &[
    "firefox.exe",
    "chrome.exe",
    "msedge.exe",
    "opera.exe",
    "brave.exe",
    "vivaldi.exe",
    "discord.exe",
    "discordptb.exe",
    "discordcanary.exe",
    "ms-teams.exe",
    "teams.exe",
    "zoom.exe",
    "slack.exe",
    "spotify.exe",
    // Steam'in arayüzü (mağaza, yayın, arkadaş listesi); asıl indirici steam.exe.
    "steamwebhelper.exe",
    "epicwebhelper.exe",
    "claude.exe",
    "whatsapp.exe",
    "telegram.exe",
    "lunar client.exe",
];
const STREAM_RX: f64 = 5.0 * MB;
/// Akış programı bir kez indirme sayıldıysa sürmesi için gereken alım.
const STREAM_KEEP_RX: f64 = 1.0 * MB;

struct Active {
    pid: u32,
    name: String,
    exe: String,
    got: f64,
    miss: u8,
}

#[derive(Default)]
struct Watch {
    rx: u64,
    w: HashMap<u32, u64>,
    cand: Option<(u32, u8)>,
    active: Option<Active>,
}

impl Watch {
    /// Bir ölçüm; `dt` saniye. Gösterilecek (program, inen, hız) döner.
    fn step(&mut self, dt: f64) -> Option<(String, u64, f64)> {
        let rx_now = carlui_sys::net::rx_total();
        let rx = if self.rx == 0 { 0.0 } else { rx_now.saturating_sub(self.rx) as f64 / dt };
        self.rx = rx_now;
        let me = std::process::id();
        let mut writes = Vec::new();
        let mut seen = HashMap::new();
        for p in carlui_sys::process::list() {
            if p.pid <= 4 || p.pid == me {
                continue;
            }
            let lower = p.name.to_lowercase();
            if lower.starts_with("carlui") || SKIP.contains(&lower.as_str()) {
                continue;
            }
            if let Some(&old) = self.w.get(&p.pid) {
                writes.push((p.pid, p.name.clone(), p.write_bytes.saturating_sub(old) as f64 / dt));
            }
            seen.insert(p.pid, p.write_bytes);
        }
        self.w = seen;

        if let Some(a) = &mut self.active {
            let wrote = writes.iter().find(|w| w.0 == a.pid).map_or(0.0, |w| w.2);
            // Steam kendi kaydında indirme yokken (oyun oynarken önbellek,
            // atölye, arayüz) yazsa da indirmiyordur.
            let steam_ok = a.name != "Steam" || crate::steam::downloading().is_some();
            if steam_ok && keeps(rx, wrote, &a.exe) {
                a.miss = 0;
            } else {
                a.miss += 1;
            }
            if a.miss >= GRACE || !self.w.contains_key(&a.pid) {
                self.active = None;
                self.cand = None;
                return None;
            }
            a.got += rx * dt;
            return Some((a.name.clone(), a.got as u64, rx));
        }
        let game = rx >= START_RX && carlui_core::win::game_in_front();
        let Some(i) = pick(rx, &writes, game) else {
            self.cand = None;
            return None;
        };
        let pid = writes[i].0;
        let n = match self.cand {
            Some((p, n)) if p == pid => n + 1,
            _ => 1,
        };
        self.cand = Some((pid, n));
        if n < CONFIRM {
            return None;
        }
        let name = label(&writes[i].1);
        if name == "Steam" && crate::steam::downloading().is_none() {
            self.cand = None;
            return None;
        }
        carlui_core::info!("indirme sezildi: {name} ({:.1} MB/sn)", rx / MB);
        self.active = Some(Active { pid, name: name.clone(), exe: writes[i].1.clone(), got: rx * dt * CONFIRM as f64, miss: 0 });
        Some((name, (rx * dt * CONFIRM as f64) as u64, rx))
    }
}

/// Bildirim için en az bu kadar inmiş olmalı (kısa güncelleme yoklamaları sayılmasın).
const NOTE_MIN: u64 = 20 * 1024 * 1024;
/// Steam/Epic indirme bitince bir süre dosyaları yerleştirir; kayıt bu kadar beklenir.
const LAUNCHER_WAIT: Duration = Duration::from_secs(20 * 60);

fn note(hwnd: isize, msg: u32, notes: &Mutex<VecDeque<Note>>, body: String) {
    if !carlui_core::config::load().download.others {
        return;
    }
    carlui_core::info!("indirme bitti (sezilen): {body}");
    if let Ok(mut q) = notes.lock() {
        q.push_back(Note { app: t!("İndirmeler", "Downloads").into(), title: t!("İndirme tamamlandı", "Download complete").into(), body, ..Default::default() });
    }
    unsafe {
        let _ = PostMessageW(HWND(hwnd as _), msg, WPARAM(0), LPARAM(0));
    }
}

/// Saniyede bir ölçer; bir şey göründükçe adaya `TIMER_DL` gönderir ki hap
/// tazelensin. İndirme bitince `notes`'a bildirim eklenip `msg` gönderilir:
/// Steam'de yalnızca manifest "tamamlandı" deyince (durdurmak bildirim
/// getirmez), diğerlerinde alım kesilince.
pub fn start(hwnd: isize, msg: u32, notes: Arc<Mutex<VecDeque<Note>>>) {
    std::thread::Builder::new()
        .name("netwatch".into())
        .spawn(move || {
            let mut w = Watch::default();
            let mut last = Instant::now();
            let mut was = false;
            let mut prev: Option<(String, (String, u64, u64, f64))> = None;
            // Oyun mağazası kaydının "tamamlandı" demesi beklenen indirme: (program, oyun, inen, başlangıç).
            let mut wait: Option<(String, String, u64, Instant)> = None;
            // Ayar kapalıyken her saniye tüm süreçleri taramaya gerek yok;
            // ayar birkaç saniyede bir yeniden okunur (yeniden başlatma gerekmez).
            let mut enabled = carlui_core::config::load().download.others;
            let mut since_check = 0u32;
            loop {
                std::thread::sleep(Duration::from_secs(1));
                since_check += 1;
                if since_check >= 5 {
                    since_check = 0;
                    enabled = carlui_core::config::load().download.others;
                }
                if !enabled {
                    if w.active.is_some() || w.rx != 0 || prev.is_some() || wait.is_some() {
                        w = Watch::default();
                        prev = None;
                        wait = None;
                        if let Ok(mut c) = CUR.lock() {
                            *c = None;
                        }
                    }
                    if was {
                        unsafe {
                            let _ = PostMessageW(HWND(hwnd as _), WM_TIMER, WPARAM(crate::dlman::TIMER_DL), LPARAM(0));
                        }
                        was = false;
                    }
                    last = Instant::now();
                    continue;
                }
                let dt = last.elapsed().as_secs_f64().max(0.1);
                last = Instant::now();
                let cur = w.step(dt).map(|(app, got, rx)| {
                    let d = detail(&app, got, rx, dt);
                    (app, d)
                });
                match (&prev, &cur) {
                    (Some((app, (name, got, total, _))), None) => {
                        let size = if *total > 0 { *total } else { *got };
                        if launcher_done(app, name).is_some() {
                            wait = Some((app.clone(), name.clone(), size, Instant::now()));
                        } else if *got >= NOTE_MIN {
                            note(hwnd, msg, &notes, format!("{name} · {}", carlui_sys::bytes(*got as f64)));
                        }
                    }
                    // Aynı oyun yeniden inmeye başladıysa bekleyen denetim gereksiz.
                    (_, Some((_, (name, ..)))) if wait.as_ref().is_some_and(|w| &w.1 == name) => wait = None,
                    _ => {}
                }
                if let Some((app, game, size, since)) = &wait {
                    if launcher_done(app, game) == Some(true) {
                        note(hwnd, msg, &notes, format!("{game} · {app} · {}", carlui_sys::bytes(*size as f64)));
                        wait = None;
                    } else if since.elapsed() > LAUNCHER_WAIT {
                        wait = None;
                    }
                }
                let now = cur.as_ref().map(|c| c.1.clone());
                prev = cur;
                let on = now.is_some();
                if let Ok(mut c) = CUR.lock() {
                    *c = now;
                }
                if on || was {
                    unsafe {
                        let _ = PostMessageW(HWND(hwnd as _), WM_TIMER, WPARAM(crate::dlman::TIMER_DL), LPARAM(0));
                    }
                }
                was = on;
            }
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(label("steam.exe"), "Steam");
        assert_eq!(label("EpicGamesLauncher.exe"), "Epic Games");
        assert_eq!(label("qbittorrent.exe"), "qBittorrent");
        assert_eq!(label("aria2c.exe"), "Aria2c");
    }

    #[test]
    fn picks() {
        let w = |v: &[(u32, f64)]| v.iter().map(|&(p, r)| (p, format!("p{p}.exe"), r * MB)).collect::<Vec<_>>();
        // Hızlı alım + hızlı yazım: en çok yazan seçilir.
        assert_eq!(pick(40.0 * MB, &w(&[(1, 0.2), (2, 38.0)]), false), Some(1));
        // Alım yok: yazım ne kadar çok olursa olsun indirme değil.
        assert_eq!(pick(0.1 * MB, &w(&[(2, 300.0)]), false), None);
        // Video izlerken: alım var ama kimse kayda değer yazmıyor.
        assert_eq!(pick(8.0 * MB, &w(&[(2, 0.3)]), false), None);
        // Yazım alımın çok altında (başka bir şey yazıyor).
        assert_eq!(pick(50.0 * MB, &w(&[(2, 4.0)]), false), None);
        // Tarayıcıda 4K video: önbelleğe yazsa da indirme sayılmaz.
        let ff = vec![(9, "firefox.exe".to_string(), 3.0 * MB)];
        assert_eq!(pick(3.0 * MB, &ff, false), None);
        assert_eq!(pick(30.0 * MB, &[(9, "firefox.exe".to_string(), 30.0 * MB)], false), Some(0));
        // Discord'da yayın izlemek indirme değil; gerçekten hızlı inerse sayılır.
        let dc = |r: f64| vec![(7, "Discord.exe".to_string(), r * MB)];
        assert_eq!(pick(2.0 * MB, &dc(1.5), false), None);
        assert_eq!(pick(20.0 * MB, &dc(20.0), false), Some(0));
        // Steam arayüzü ve Electron sohbet uygulamaları da akış sayılır.
        let one = |exe: &str, r: f64| vec![(5, exe.to_string(), r * MB)];
        assert_eq!(pick(1.2 * MB, &one("steamwebhelper.exe", 1.0), false), None);
        assert_eq!(pick(1.1 * MB, &one("claude.exe", 1.0), false), None);
    }

    #[test]
    fn in_game() {
        let one = |exe: &str, r: f64| vec![(5, exe.to_string(), r * MB)];
        // Oyun önde: bilinmeyen süreç ya da Discord indirme sayılmaz…
        assert_eq!(pick(30.0 * MB, &one("cs2.exe", 20.0), true), None);
        assert_eq!(pick(30.0 * MB, &one("Discord.exe", 20.0), true), None);
        assert_eq!(pick(30.0 * MB, &one("obs64.exe", 20.0), true), None);
        // …Steam güncellemesi ya da torrent sayılır.
        assert_eq!(pick(30.0 * MB, &one("steam.exe", 25.0), true), Some(0));
        assert_eq!(pick(30.0 * MB, &one("qbittorrent.exe", 25.0), true), Some(0));
    }

    #[test]
    fn keep() {
        // Sürekli küçük yazım + oyun trafiği indirmeyi açık tutmaz.
        assert!(!keeps(0.5 * MB, 0.05 * MB, "steam.exe"));
        assert!(!keeps(0.3 * MB, 0.01 * MB, "Discord.exe"));
        // Gerçek indirme sürer.
        assert!(keeps(20.0 * MB, 18.0 * MB, "steam.exe"));
        assert!(keeps(0.5 * MB, 0.4 * MB, "aria2c.exe"));
        // Akış programı yavaşlayınca biter.
        assert!(!keeps(0.6 * MB, 0.6 * MB, "Discord.exe"));
        assert!(keeps(8.0 * MB, 8.0 * MB, "Discord.exe"));
    }

    /// Canlı: `cargo test -p carlui-island -- --ignored live --nocapture`
    #[test]
    #[ignore]
    fn live() {
        let mut w = Watch::default();
        for _ in 0..12 {
            std::thread::sleep(Duration::from_secs(1));
            println!("{:?}", w.step(1.0));
        }
    }
}
