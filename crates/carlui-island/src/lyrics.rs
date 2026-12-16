//! Şarkı sözleri: Spotify/Soloist çalarken medya panelinde şarkıyla birlikte
//! akan, zamanlı (LRC) sözler. Kaynak LRCLIB (lrclib.net, açık ve ücretsiz).
//! İstekte yalnızca şarkı adı, sanatçı ve süre gider; hesap ya da başka bir
//! bilgi gönderilmez. Her şarkı oturumda bir kez sorulur; bulunamayan da
//! hatırlanır, tekrar sorulmaz. Ayar: `[island] lyrics`.

use carlui_core::{info, warn};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::PostMessageW,
};

/// Zamanlı bir söz satırı (saniye, metin). Boş metin = müzik arası.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub at: f64,
    pub text: String,
}

#[derive(Debug, PartialEq)]
pub struct Lyrics {
    pub lines: Vec<Line>,
}

impl Lyrics {
    /// `pos` anında söylenen satır (ilk satırdan önce `None`).
    pub fn index_at(&self, pos: f64) -> Option<usize> {
        self.lines.partition_point(|l| l.at <= pos).checked_sub(1)
    }
}

type Cache = HashMap<String, Option<Arc<Lyrics>>>;
static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
static PENDING: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn key(title: &str, artist: &str) -> String {
    format!("{}\n{}", artist.trim().to_lowercase(), title.trim().to_lowercase())
}

/// Önbellekteki sözler (henüz gelmediyse ya da bulunamadıysa `None`).
pub fn get(title: &str, artist: &str) -> Option<Arc<Lyrics>> {
    CACHE.lock().ok()?.as_ref()?.get(&key(title, artist)).cloned().flatten()
}

/// Sözler önbellekte yoksa arka planda ister; gelince pencereye `msg` gider.
pub fn ensure(title: &str, artist: &str, duration: f64, hwnd: HWND, msg: u32) {
    if title.trim().is_empty() {
        return;
    }
    let k = key(title, artist);
    if CACHE.lock().ok().and_then(|c| c.as_ref().map(|c| c.contains_key(&k))).unwrap_or(false) {
        return;
    }
    {
        let Ok(mut p) = PENDING.lock() else { return };
        if !p.get_or_insert_with(HashSet::new).insert(k.clone()) {
            return;
        }
    }
    let (title, artist) = (title.to_string(), artist.to_string());
    let hwnd = hwnd.0 as isize;
    std::thread::spawn(move || {
        let found = fetch(&title, &artist, duration).map(Arc::new);
        match &found {
            Some(l) => info!("şarkı sözleri bulundu: {} satır", l.lines.len()),
            None => info!("şarkı sözü bulunamadı"),
        }
        if let Ok(mut c) = CACHE.lock() {
            c.get_or_insert_with(HashMap::new).insert(k.clone(), found);
        }
        if let Ok(mut p) = PENDING.lock() {
            if let Some(p) = p.as_mut() {
                p.remove(&k);
            }
        }
        unsafe {
            let _ = PostMessageW(HWND(hwnd as _), msg, WPARAM(0), LPARAM(0));
        }
    });
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Aramada eşleşmeyi bozan ekler: " - Remastered 2011", "(feat. X)", "[Live]".
fn clean_title(t: &str) -> String {
    let mut s = t.split(" - ").next().unwrap_or(t).to_string();
    for (open, close) in [('(', ')'), ('[', ']')] {
        while let (Some(a), Some(b)) = (s.find(open), s.find(close)) {
            if b <= a {
                break;
            }
            s.replace_range(a..=b, "");
        }
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "A, B & C" → "A": aramada ilk sanatçı yeter.
fn first_artist(a: &str) -> &str {
    a.split([',', '&']).next().unwrap_or(a).split(" feat").next().unwrap_or(a).trim()
}

fn fetch(title: &str, artist: &str, duration: f64) -> Option<Lyrics> {
    let mut tries = vec![(title.to_string(), artist.to_string())];
    let (ct, fa) = (clean_title(title), first_artist(artist).to_string());
    if (ct.as_str(), fa.as_str()) != (title, artist) {
        tries.push((ct, fa));
    }
    for (t, a) in tries {
        let url = format!("https://lrclib.net/api/search?track_name={}&artist_name={}", percent_encode(&t), percent_encode(&a));
        let r = match carlui_dl::http::request("GET", &url, "Accept: application/json\r\n", &[]) {
            Ok(r) if r.ok() => r,
            Ok(r) => {
                warn!("şarkı sözü sunucusu {} döndü", r.status);
                return None;
            }
            Err(_) => {
                warn!("şarkı sözü sunucusuna ulaşılamadı");
                return None;
            }
        };
        if let Some(l) = pick(&r.text(), duration) {
            return Some(l);
        }
    }
    None
}

/// Arama sonuçlarından zamanlı sözü olan, süresi en yakın kaydı seçer.
fn pick(json: &str, duration: f64) -> Option<Lyrics> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let mut best: Option<(f64, &str)> = None;
    for item in v.as_array()? {
        let Some(lrc) = item.get("syncedLyrics").and_then(|s| s.as_str()).filter(|s| !s.trim().is_empty()) else { continue };
        let d = item.get("duration").and_then(|d| d.as_f64()).unwrap_or(0.0);
        let off = if duration > 0.0 && d > 0.0 { (d - duration).abs() } else { 0.0 };
        // Süresi çok farklı kayıt başka bir sürümdür (canlı, uzun mix…): sözler kayar.
        if duration > 0.0 && d > 0.0 && off > 4.0 {
            continue;
        }
        if best.is_none_or(|(o, _)| off < o) {
            best = Some((off, lrc));
        }
    }
    let lines = parse_lrc(best?.1);
    (!lines.is_empty()).then_some(Lyrics { lines })
}

/// LRC metnini zamanlı satırlara çevirir. Bir satırda birden çok zaman
/// damgası olabilir; üst bilgi etiketleri ([ar:], [ti:]…) atlanır.
pub fn parse_lrc(s: &str) -> Vec<Line> {
    let mut out = Vec::new();
    for raw in s.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        while let Some(body) = rest.strip_prefix('[') {
            let Some(end) = body.find(']') else { break };
            match stamp(&body[..end]) {
                Some(t) => stamps.push(t),
                None => break,
            }
            rest = body[end + 1..].trim_start();
        }
        let text = rest.trim().to_string();
        out.extend(stamps.into_iter().map(|at| Line { at, text: text.clone() }));
    }
    out.sort_by(|a, b| a.at.total_cmp(&b.at));
    // Baştaki ve art arda gelen boş satırlar tek araya iner.
    out.dedup_by(|b, a| a.text.is_empty() && b.text.is_empty());
    while out.first().is_some_and(|l| l.text.is_empty()) {
        out.remove(0);
    }
    out
}

/// "mm:ss.xx" → saniye.
fn stamp(s: &str) -> Option<f64> {
    let (m, sec) = s.split_once(':')?;
    let m: f64 = m.trim().parse().ok()?;
    let sec: f64 = sec.trim().parse().ok()?;
    (m >= 0.0 && (0.0..60.0).contains(&sec)).then_some(m * 60.0 + sec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_cozulur() {
        let l = parse_lrc("[ar:Biri]\n[00:12.50]Merhaba\n[00:10.00][00:20.00]Nakarat\n[00:15.00]\n[00:16.00]\n[00:18.00]Son");
        let t: Vec<_> = l.iter().map(|l| (l.at, l.text.as_str())).collect();
        assert_eq!(t, vec![(10.0, "Nakarat"), (12.5, "Merhaba"), (15.0, ""), (18.0, "Son"), (20.0, "Nakarat")]);
    }

    #[test]
    fn satir_bulunur() {
        let l = Lyrics { lines: parse_lrc("[00:05.00]a\n[00:10.00]b") };
        assert_eq!(l.index_at(1.0), None);
        assert_eq!(l.index_at(5.0), Some(0));
        assert_eq!(l.index_at(9.9), Some(0));
        assert_eq!(l.index_at(99.0), Some(1));
    }

    #[test]
    fn arama_temizlenir() {
        assert_eq!(clean_title("Song (feat. X) - Remastered 2011"), "Song");
        assert_eq!(clean_title("Böyle Sever [Live]"), "Böyle Sever");
        assert_eq!(first_artist("A, B & C"), "A");
        assert_eq!(first_artist("A feat. B"), "A");
    }

    #[test]
    fn suresi_yakin_kayit_secilir() {
        let j = r#"[{"duration":300,"syncedLyrics":"[00:01.00]uzun"},{"duration":200,"syncedLyrics":"[00:01.00]dogru"},{"duration":201,"syncedLyrics":null}]"#;
        assert_eq!(pick(j, 199.0).unwrap().lines[0].text, "dogru");
        assert!(pick(j, 500.0).is_none());
    }
}
