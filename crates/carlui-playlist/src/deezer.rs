//! Deezer: herkese açık listeler ve arama, anahtarsız. Deezer Ekim 2025'ten
//! beri yeni API uygulaması açtırmadığından hesaba yazılamaz; hedef olarak
//! bağlantı sayfası üretilir (`export.rs`).

use crate::{
    model::{List, ListRef, Service, Track},
    net::{get, list_at, msg, num_at, str_at, Stop},
};
use carlui_spotify::oauth::enc;
use serde_json::Value;

const API: &str = "https://api.deezer.com";
const MAX_PAGES: usize = 110;

/// Deezer hatayı 200 ile gövdede döner.
fn call(url: &str) -> Result<Value, Stop> {
    for wait in [1, 3, 6, 0] {
        let v = get(url, "")?;
        match num_at(&v, "/error/code") {
            0 if v.get("error").is_none() => return Ok(v),
            // Kota: 5 saniyede 50 istek.
            4 if wait > 0 => std::thread::sleep(std::time::Duration::from_secs(wait)),
            800 => return msg(t!("Deezer'da bulunamadı ya da liste gizli.", "Not found on Deezer, or the playlist is private.")),
            _ => return msg(format!("Deezer: {}", str_at(&v, "/error/message"))),
        }
    }
    msg("Deezer")
}

fn parse(t: &Value) -> Option<Track> {
    let id = str_at(t, "/id");
    let title = str_at(t, "/title");
    (!id.is_empty() && !title.is_empty()).then(|| Track {
        title,
        artists: vec![str_at(t, "/artist/name")],
        album: str_at(t, "/album/title"),
        secs: num_at(t, "/duration") as u32,
        isrc: str_at(t, "/isrc"),
        link: format!("https://www.deezer.com/track/{id}"),
        id,
    })
}

pub fn read(id: &str, on: &mut dyn FnMut(usize) -> bool) -> Result<List, Stop> {
    let name = str_at(&call(&format!("{API}/playlist/{id}?limit=1"))?, "/title");
    let mut tracks = Vec::new();
    let mut url = format!("{API}/playlist/{id}/tracks?limit=100");
    for _ in 0..MAX_PAGES {
        let v = call(&url)?;
        tracks.extend(list_at(&v, "/data").iter().filter_map(parse));
        if !on(tracks.len()) {
            return Err(Stop::Cancelled);
        }
        match str_at(&v, "/next") {
            n if n.starts_with(API) => url = n,
            _ => break,
        }
    }
    Ok(List { name, tracks, note: None })
}

/// Profildeki herkese açık listeler.
pub fn lists(user: &str) -> Result<Vec<ListRef>, Stop> {
    let v = call(&format!("{API}/user/{user}/playlists?limit=200"))?;
    Ok(list_at(&v, "/data")
        .iter()
        .map(|p| ListRef { service: Service::Deezer, id: str_at(p, "/id"), name: str_at(p, "/title"), count: Some(num_at(p, "/nb_tracks") as u32), own: false })
        .filter(|l| !l.id.is_empty())
        .collect())
}

pub fn by_isrc(isrc: &str) -> Option<Track> {
    parse(&call(&format!("{API}/track/isrc:{}", enc(isrc))).ok()?)
}

pub fn search(query: &str) -> Result<Vec<Track>, Stop> {
    let v = call(&format!("{API}/search?limit=15&q={}", enc(query)))?;
    Ok(list_at(&v, "/data").iter().filter_map(parse).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sarki() {
        let t = parse(&serde_json::json!({"id": 5, "title": "A", "duration": 200, "isrc": "X", "artist": {"name": "B"}, "album": {"title": "C"}})).unwrap();
        assert_eq!((t.id.as_str(), t.secs, t.link.as_str()), ("5", 200, "https://www.deezer.com/track/5"));
    }
}
