//! Servis farklarını tek yerde toplar: bağlantıdan liste, kendi listeler,
//! okuma, arama, liste açma ve ekleme.

use crate::{
    apple, deezer, google, itunes, matching,
    model::{List, ListRef, Service, Track},
    net::{list_at, msg, num_at, page, script, str_at, Stop},
    youtube, ytfind,
};
use carlui_spotify::library as sp;
use serde_json::Value;
use std::path::PathBuf;

/// Spotify'ın gömme sayfası en çok bu kadar şarkı verir.
const EMBED_MAX: usize = 100;

fn sp_err(e: carlui_spotify::Error) -> Stop {
    use carlui_spotify::Error::*;
    match e {
        NotConnected | Auth(_) | Scope => Stop::Account(match e {
            Scope => t!("Spotify bağlantın liste yazma iznini içermiyor; Spotify'ı yeniden bağla.", "Your Spotify connection doesn't include playlist editing; reconnect Spotify.").into(),
            e => e.text(),
        }),
        e => Stop::Msg(e.text()),
    }
}

fn sp_track(s: sp::Song) -> Track {
    let link = s.uri.strip_prefix("spotify:track:").map(|i| format!("https://open.spotify.com/track/{i}")).unwrap_or_default();
    Track { title: s.title, artists: s.artists, album: s.album, secs: s.secs, isrc: s.isrc, id: s.uri, link }
}

pub fn music_dir() -> PathBuf {
    use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::*};
    unsafe {
        if let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Music, KF_FLAG_DEFAULT, None) {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as _));
            if !s.is_empty() {
                return s.into();
            }
        }
    }
    std::env::temp_dir()
}

/// Hesap bağlı mı? Hesap istemeyenlerde hep `false`.
pub fn connected(s: Service) -> bool {
    match s {
        Service::Spotify => carlui_spotify::connected(),
        Service::YouTube => google::connected(),
        Service::Apple => apple::connected(),
        _ => false,
    }
}

/// Uygulama bu listeye şarkı ekleyebilir mi?
pub fn writable(l: &ListRef) -> bool {
    l.own && matches!(l.service, Service::Spotify | Service::YouTube | Service::Apple)
}

#[derive(Debug, PartialEq)]
pub enum Link {
    List(ListRef),
    /// Deezer profili: herkese açık listeleri gösterilir.
    Deezer(String),
}

fn listref(service: Service, id: impl Into<String>) -> Link {
    Link::List(ListRef { service, id: id.into(), name: String::new(), count: None, own: false })
}

/// Bağlantıyı ağa çıkmadan tanır.
pub fn parse_link(s: &str) -> Option<Link> {
    let s = s.trim();
    if let Some(id) = s.strip_prefix("spotify:playlist:") {
        return id_part(id).map(|i| listref(Service::Spotify, i));
    }
    let rest = s.strip_prefix("https://").or_else(|| s.strip_prefix("http://")).unwrap_or(s);
    let (host, path) = rest.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let after = |k: &str| path.split_once(k).and_then(|(_, r)| id_part(r));
    match host.as_str() {
        "open.spotify.com" => after("playlist/").map(|i| listref(Service::Spotify, i)),
        "youtu.be" | "youtube.com" | "www.youtube.com" | "m.youtube.com" | "music.youtube.com" => youtube::list_id(s).map(|i| listref(Service::YouTube, i)),
        "music.apple.com" => {
            let p = path.split(['?', '#']).next().unwrap_or("");
            (p.contains("playlist/") && p.contains("/pl.")).then(|| listref(Service::Apple, format!("https://music.apple.com/{p}")))
        }
        "www.deezer.com" | "deezer.com" => {
            let digits = |i: &String| i.bytes().all(|b| b.is_ascii_digit());
            after("playlist/").filter(digits).map(|i| listref(Service::Deezer, i)).or_else(|| after("profile/").filter(digits).map(Link::Deezer))
        }
        _ => None,
    }
}

fn id_part(s: &str) -> Option<String> {
    let id: String = s.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    (!id.is_empty()).then_some(id)
}

/// Bağlantı; paylaşım kısaltmaları (link.deezer.com, spotify.link) izlenir.
pub fn open_link(s: &str) -> Result<Link, Stop> {
    if let Some(l) = parse_link(s) {
        return Ok(l);
    }
    let s = s.trim();
    let short = ["https://link.deezer.com/", "https://deezer.page.link/", "https://spotify.link/", "https://spotify.app.link/"];
    if short.iter().any(|p| s.starts_with(p)) {
        if let Some(l) = page(s).ok().and_then(|(_, url)| parse_link(&url)) {
            return Ok(l);
        }
    }
    msg(t!("Bu bağlantı bir çalma listesi bağlantısı değil.", "This isn't a playlist link."))
}

/// Bağlı hesaptaki listeler; yazılabilenler önce.
pub fn my_lists(s: Service) -> Result<Vec<ListRef>, Stop> {
    match s {
        Service::Spotify => Ok(sp::lists().map_err(sp_err)?.into_iter().map(|l| ListRef { service: s, id: l.id, name: l.name, count: l.count, own: l.own }).collect()),
        Service::YouTube => google::lists(),
        Service::Apple => apple::lists(),
        _ => Ok(Vec::new()),
    }
}

/// Listenin bütün şarkıları; `on` okunan sayıyı alır, `false` dönerse durulur.
pub fn read(l: &ListRef, on: &mut dyn FnMut(usize) -> bool) -> Result<List, Stop> {
    match l.service {
        Service::Spotify => read_spotify(l, on),
        Service::YouTube if l.own => google::read(&l.id, &l.name, on),
        Service::YouTube => youtube::read(&l.id, on),
        Service::Apple if l.id.starts_with("https://") => apple::read_page(&l.id),
        Service::Apple => apple::read(&l.id, &l.name, on),
        Service::Deezer => deezer::read(&l.id, on),
        Service::Itunes => itunes::read(&l.id),
    }
}

fn read_spotify(l: &ListRef, on: &mut dyn FnMut(usize) -> bool) -> Result<List, Stop> {
    if connected(Service::Spotify) {
        let mut go = true;
        let r = sp::songs(&l.id, |n| {
            go = on(n);
            go
        });
        if !go {
            return Err(Stop::Cancelled);
        }
        match r {
            Ok(s) if l.own || !s.is_empty() => {
                let name = if l.name.is_empty() { sp::list_name(&l.id).unwrap_or_default() } else { l.name.clone() };
                return Ok(List { name, tracks: s.into_iter().map(sp_track).collect(), note: None });
            }
            Err(e) if l.own => return Err(sp_err(e)),
            // Başkasının listesinin içeriğini API vermeyebilir: herkese açık sayfadan.
            _ => {}
        }
    }
    let (html, _) = page(&format!("https://open.spotify.com/embed/playlist/{}", l.id))?;
    match script(&html, "__NEXT_DATA__").and_then(|v| parse_embed(&v)) {
        Some(l) => Ok(l),
        None => msg(t!("Spotify listesi okunamadı. Liste gizliyse Spotify hesabını bağla.", "Couldn't read the Spotify playlist. If it is private, connect your Spotify account.")),
    }
}

fn parse_embed(v: &Value) -> Option<List> {
    let e = v.pointer("/props/pageProps/state/data/entity")?;
    let rows = list_at(e, "/trackList");
    let tracks: Vec<Track> = rows
        .iter()
        .filter(|t| str_at(t, "/uri").starts_with("spotify:track:"))
        .map(|t| {
            sp_track(sp::Song {
                title: str_at(t, "/title"),
                // Sanatçılar kırılmaz boşlukla ayrılır: "A,\u{a0}B".
                artists: str_at(t, "/subtitle").replace('\u{a0}', " ").split(", ").filter(|a| !a.is_empty()).map(Into::into).collect(),
                secs: (num_at(t, "/duration") / 1000) as u32,
                uri: str_at(t, "/uri"),
                ..Default::default()
            })
        })
        .collect();
    let note = (rows.len() >= EMBED_MAX).then(|| {
        t!(
            "Spotify hesapsız yalnızca ilk 100 şarkıyı verir; liste uzunsa hesabını bağla.",
            "Without an account Spotify only gives the first 100 songs; connect your account for longer playlists."
        )
        .to_string()
    });
    (!tracks.is_empty()).then(|| List { name: str_at(e, "/name"), tracks, note })
}

/// Şarkının servisteki karşılığı ve puanı.
pub fn find(s: Service, t: &Track, library: &[Track]) -> Result<Option<(Track, f32)>, Stop> {
    let q = matching::query(t);
    let found = match s {
        Service::Spotify => {
            if !t.isrc.is_empty() {
                let hit = sp::find(&format!("isrc:{}", t.isrc)).map_err(sp_err)?;
                if let Some(h) = hit.into_iter().next() {
                    return Ok(Some((sp_track(h), 1.0)));
                }
            }
            sp::find(&q).map_err(sp_err)?.into_iter().map(sp_track).collect()
        }
        Service::YouTube => ytfind::search(&q)?,
        Service::Apple if apple::connected() => apple::find(t, &q)?,
        Service::Apple => apple::search(&q)?,
        Service::Deezer => {
            if let Some(h) = (!t.isrc.is_empty()).then(|| deezer::by_isrc(&t.isrc)).flatten() {
                return Ok(Some((h, 1.0)));
            }
            deezer::search(&q)?
        }
        Service::Itunes => return Ok(matching::best(t, library)),
    };
    Ok(matching::best(t, &found))
}

/// Bağlı hesapta boş liste açar.
pub fn create(s: Service, name: &str) -> Result<ListRef, Stop> {
    let id = match s {
        Service::Spotify => sp::create(name, "CarlUI · Playlist Aktarıcı").map_err(sp_err)?,
        Service::YouTube => google::create(name)?,
        Service::Apple => apple::create(name)?,
        _ => return msg(t!("Bu serviste liste açılamıyor.", "Playlists can't be created on this service.")),
    };
    Ok(ListRef { service: s, id, name: name.into(), count: Some(0), own: true })
}

/// Tek istekte eklenebilen şarkı.
pub fn batch(s: Service) -> usize {
    match s {
        Service::YouTube => 1,
        _ => 100,
    }
}

/// En çok `batch` şarkı ekler; eklenen sayıyı döner.
pub fn add(l: &ListRef, ids: &[String]) -> Result<usize, Stop> {
    match l.service {
        Service::Spotify => sp::add(&l.id, ids).map_err(sp_err)?,
        Service::YouTube => {
            let mut n = 0;
            for i in ids {
                n += google::add(&l.id, i)? as usize;
            }
            return Ok(n);
        }
        Service::Apple => apple::add(&l.id, ids)?,
        _ => return msg(t!("Bu servise yazılamıyor.", "This service can't be written to.")),
    }
    Ok(ids.len())
}

/// Listenin tarayıcıdaki adresi.
pub fn web(l: &ListRef) -> Option<String> {
    match l.service {
        Service::Spotify => Some(format!("https://open.spotify.com/playlist/{}", l.id)),
        Service::YouTube => Some(format!("https://www.youtube.com/playlist?list={}", l.id)),
        Service::Apple if l.id.starts_with("https://") => Some(l.id.clone()),
        Service::Apple => Some(format!("https://music.apple.com/library/playlist/{}", l.id)),
        Service::Deezer => Some(format!("https://www.deezer.com/playlist/{}", l.id)),
        Service::Itunes => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is(s: &str, service: Service, id: &str) {
        match parse_link(s) {
            Some(Link::List(l)) => assert_eq!((l.service, l.id.as_str()), (service, id), "{s}"),
            x => panic!("{s}: {x:?}"),
        }
    }

    #[test]
    fn baglantilar() {
        is("https://open.spotify.com/intl-tr/playlist/37i9dQZF1DX?si=abc", Service::Spotify, "37i9dQZF1DX");
        is("spotify:playlist:37i9dQ", Service::Spotify, "37i9dQ");
        is(" https://music.youtube.com/playlist?list=PL1234567890&si=x ", Service::YouTube, "PL1234567890");
        is("https://music.apple.com/tr/playlist/ad/pl.u-abc?l=en", Service::Apple, "https://music.apple.com/tr/playlist/ad/pl.u-abc");
        is("https://www.deezer.com/tr/playlist/908622995", Service::Deezer, "908622995");
        assert_eq!(parse_link("https://www.deezer.com/us/profile/12"), Some(Link::Deezer("12".into())));
        for s in ["", "merhaba", "https://example.com/playlist/1", "https://open.spotify.com/track/abc", "https://music.apple.com/tr/album/x/1"] {
            assert_eq!(parse_link(s), None, "{s}");
        }
    }

    #[test]
    fn gomme_sayfasi() {
        let v = serde_json::json!({"props": {"pageProps": {"state": {"data": {"entity": {"name": "L", "trackList": [
            {"uri": "spotify:track:a", "title": "A", "subtitle": "X,\u{a0}Y", "duration": 200900},
            {"uri": "spotify:episode:b", "title": "B"}
        ]}}}}}});
        let l = parse_embed(&v).unwrap();
        assert_eq!((l.tracks.len(), l.tracks[0].artists.len(), l.tracks[0].secs), (1, 2, 200));
        assert!(l.note.is_none());
    }

    /// Ağ ister: girişsiz okunan kaynaklar hâlâ çözülüyor mu?
    #[test]
    #[ignore]
    fn canli_kaynaklar() {
        for u in ["https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M", "https://www.deezer.com/tr/playlist/908622995"] {
            let Ok(Link::List(l)) = open_link(u) else { panic!("{u}") };
            let r = read(&l, &mut |_| true).unwrap();
            println!("{u}: {} · {}", r.name, r.tracks.len());
            assert!(r.tracks.len() >= 10 && !r.name.is_empty());
            let sample = &r.tracks[..10];
            for s in [Service::YouTube, Service::Deezer, Service::Apple] {
                let hits = sample.iter().filter(|t| matches!(find(s, t, &[]), Ok(Some(_)))).count();
                println!("  {}: {hits}/10", s.name());
                assert!(hits >= 6);
            }
        }
    }
}
