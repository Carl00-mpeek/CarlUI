//! Çalma listesi içeriği: şarkıları okuma, şarkı arama, liste açma ve listeye
//! ekleme (Playlist Aktarıcı kullanır). Uzun işlerde Spotify hız sınırına
//! takılınca iş kesilmez, beklenip sürdürülür.

use crate::{
    api::{call, get, str_of, API},
    auth::enc,
    Error,
};
use serde_json::{json, Value};
use std::time::Duration;

/// 429 sürerse denemeler arasındaki beklemeler (saniye).
const RATE_WAITS: [u64; 4] = [5, 15, 30, 60];
/// Sonsuz sayfalamaya karşı sınır (×100 şarkı; Spotify listesi en çok 10.000).
const MAX_PAGES: usize = 110;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub title: String,
    pub artists: Vec<String>,
    pub album: String,
    /// Saniye; bilinmiyorsa 0.
    pub secs: u32,
    pub isrc: String,
    pub uri: String,
}

/// Kullanıcının listesi; `own` değilse yalnızca takip ediliyordur.
#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub id: String,
    pub name: String,
    pub count: Option<u32>,
    pub own: bool,
}

fn patient<T>(mut f: impl FnMut() -> Result<T, Error>) -> Result<T, Error> {
    for w in RATE_WAITS {
        match f() {
            Err(Error::Api(429, _)) => std::thread::sleep(Duration::from_secs(w)),
            r => return r,
        }
    }
    f()
}

fn parse_song(t: &Value) -> Option<Song> {
    let uri = str_of(t, "uri");
    if !uri.starts_with("spotify:track:") {
        return None; // podcast bölümü ya da yerel dosya
    }
    let artists = t.get("artists").and_then(Value::as_array).map(|a| a.iter().map(|x| str_of(x, "name")).filter(|n| !n.is_empty()).collect()).unwrap_or_default();
    Some(Song {
        title: str_of(t, "name"),
        artists,
        album: t.get("album").map(|a| str_of(a, "name")).unwrap_or_default(),
        secs: (t.get("duration_ms").and_then(Value::as_u64).unwrap_or(0) / 1000) as u32,
        isrc: t.get("external_ids").map(|e| str_of(e, "isrc")).unwrap_or_default(),
        uri,
    })
}

/// Bir sayfadaki şarkılar; alan adı hesaba göre `item` ya da (eski) `track`.
fn parse_items(v: &Value) -> Vec<Song> {
    let rows = v.get("items").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    rows.iter().filter_map(|r| r.get("item").filter(|t| t.is_object()).or_else(|| r.get("track")).and_then(parse_song)).collect()
}

/// Kullanıcının listeleri, sayıları ve sahipliğiyle.
pub fn lists() -> Result<Vec<List>, Error> {
    let me = patient(|| get(&format!("{API}/me")))?;
    let me = str_of(&me, "id");
    let mut out = Vec::new();
    let mut url = format!("{API}/me/playlists?limit=50");
    for _ in 0..MAX_PAGES {
        let v = patient(|| get(&url))?;
        out.extend(parse_lists(&v, &me));
        match v.get("next").and_then(Value::as_str) {
            Some(n) if n.starts_with(API) => url = n.to_string(),
            _ => break,
        }
    }
    Ok(out)
}

fn parse_lists(v: &Value, me: &str) -> Vec<List> {
    let rows = v.get("items").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    rows.iter()
        .filter(|p| !str_of(p, "id").is_empty())
        .map(|p| List {
            id: str_of(p, "id"),
            name: str_of(p, "name"),
            count: p.get("items").or_else(|| p.get("tracks")).and_then(|t| t.get("total")).and_then(Value::as_u64).map(|n| n as u32),
            own: p.get("collaborative").and_then(Value::as_bool).unwrap_or(false) || p.get("owner").is_some_and(|o| !me.is_empty() && str_of(o, "id") == me),
        })
        .collect()
}

/// Listenin adı.
pub fn list_name(id: &str) -> Result<String, Error> {
    Ok(str_of(&patient(|| get(&format!("{API}/playlists/{}?fields=name", enc(id))))?, "name"))
}

/// Listedeki bütün şarkılar; `on` her sayfada okunan sayıyı alır, `false`
/// dönerse durulur.
pub fn songs(id: &str, mut on: impl FnMut(usize) -> bool) -> Result<Vec<Song>, Error> {
    let mut out = Vec::new();
    let mut url = format!("{API}/playlists/{}/items?limit=100", enc(id));
    for _ in 0..MAX_PAGES {
        let v = patient(|| get(&url))?;
        out.extend(parse_items(&v));
        if !on(out.len()) {
            break;
        }
        match v.get("next").and_then(Value::as_str) {
            Some(n) if n.starts_with(API) => url = n.to_string(),
            _ => break,
        }
    }
    Ok(out)
}

/// Arama (`isrc:…` süzgeci de geçer); en çok 10 sonuç.
pub fn find(query: &str) -> Result<Vec<Song>, Error> {
    let q: String = query.chars().take(240).collect();
    let v = patient(|| get(&format!("{API}/search?type=track&limit=10&q={}", enc(&q))))?;
    let rows = v.get("tracks").and_then(|t| t.get("items")).and_then(Value::as_array).cloned().unwrap_or_default();
    Ok(rows.iter().filter_map(parse_song).collect())
}

/// Boş, gizli bir liste açar; kimliğini döner.
pub fn create(name: &str, description: &str) -> Result<String, Error> {
    let body = json!({ "name": name, "description": description, "public": false });
    let r = patient(|| call("POST", &format!("{API}/me/playlists"), Some(&body)))?;
    let id = str_of(&serde_json::from_slice(&r).unwrap_or_default(), "id");
    if id.is_empty() {
        return Err(Error::Api(200, "id".into()));
    }
    crate::api::forget(); // başlatıcının liste önbelleği eskidi
    Ok(id)
}

/// En çok 100 şarkıyı listenin sonuna ekler.
pub fn add(id: &str, uris: &[String]) -> Result<(), Error> {
    debug_assert!(uris.len() <= 100);
    let body = json!({ "uris": uris });
    patient(|| call("POST", &format!("{API}/playlists/{}/items", enc(id)), Some(&body))).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sayfa_iki_alan_adini_da_okur() {
        let v = json!({"items": [
            {"item": {"uri": "spotify:track:a", "name": "A", "artists": [{"name": "X"}, {"name": "Y"}], "album": {"name": "L"}, "duration_ms": 61500, "external_ids": {"isrc": "TR1"}}},
            {"track": {"uri": "spotify:track:b", "name": "B", "artists": []}},
            {"item": null, "track": {"uri": "spotify:local:c", "name": "C"}},
            {"item": {"uri": "spotify:episode:d", "name": "D"}},
            {"track": null}
        ]});
        let s = parse_items(&v);
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].artists.len(), s[0].secs, s[0].isrc.as_str(), s[0].album.as_str()), (2, 61, "TR1", "L"));
        assert_eq!(s[1].uri, "spotify:track:b");
    }

    #[test]
    fn sahiplik() {
        let v = json!({"items": [
            {"id": "1", "name": "Benim", "owner": {"id": "ben"}, "tracks": {"total": 7}},
            {"id": "2", "name": "Takip", "owner": {"id": "o"}, "items": {"total": 3}},
            {"id": "3", "name": "Ortak", "owner": {"id": "o"}, "collaborative": true},
            null
        ]});
        let l = parse_lists(&v, "ben");
        assert_eq!(l.iter().map(|x| x.own).collect::<Vec<_>>(), [true, false, true]);
        assert_eq!((l[0].count, l[1].count, l[2].count), (Some(7), Some(3), None));
    }
}
