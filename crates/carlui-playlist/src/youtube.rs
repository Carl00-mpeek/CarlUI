//! YouTube, hesapsız: herkese açık listeyi okuma ve şarkı arama YouTube
//! Music'in kendi web sayfasının kullandığı uçlardan yapılır (belgelenmemiş;
//! YouTube değiştirirse bozulabilir). Resmî Data API günde yalnızca 100 arama
//! verdiği için arama orada yapılmaz. Hesaba yazma `google.rs`'tedir.

use crate::{
    matching::tidy_video,
    model::{List, Track},
    net::{clock, list_at, msg, send, str_at, Stop},
};
use serde_json::{json, Value};

const BASE: &str = "https://music.youtube.com/youtubei/v1";
/// Arama süzgeci: yalnızca şarkılar.
const SONGS: &str = "EgWKAQIIAWoMEA4QChADEAQQCRAF";
const MAX_PAGES: usize = 60;
/// Hesapsız geçici listeye sığan video.
pub const QUICK: usize = 50;

fn post(path: &str, mut body: Value) -> Result<Value, Stop> {
    body["context"] = json!({"client": {"clientName": "WEB_REMIX", "clientVersion": "1.20261201.01.00", "hl": "en"}});
    let (status, v) = send("POST", &format!("{BASE}/{path}?prettyPrint=false"), "Content-Type: application/json", body.to_string().as_bytes())?;
    match status {
        200..=299 => Ok(v),
        404 | 400 => msg(t!("YouTube listesi bulunamadı. Liste gizliyse Google hesabını bağla.", "YouTube playlist not found. If it is private, connect your Google account.")),
        403 | 429 => Err(Stop::Blocked),
        s => msg(t!(format!("YouTube {s} döndü."), format!("YouTube returned {s}."))),
    }
}

/// Bir satırın sütunlarındaki yazı parçaları: (yazı, sayfa türü).
fn runs(row: &Value, col: usize) -> Vec<(String, String)> {
    list_at(row, &format!("/flexColumns/{col}/musicResponsiveListItemFlexColumnRenderer/text/runs"))
        .iter()
        .map(|r| (str_at(r, "/text"), str_at(r, "/navigationEndpoint/browseEndpoint/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType")))
        .collect()
}

fn parse_row(item: &Value) -> Option<Track> {
    let row = item.get("musicResponsiveListItemRenderer")?;
    let title = runs(row, 0).first()?.0.clone();
    let mut id = str_at(row, "/playlistItemData/videoId");
    if id.is_empty() {
        id = str_at(row, "/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text/runs/0/navigationEndpoint/watchEndpoint/videoId");
    }
    if id.is_empty() || title.is_empty() {
        return None; // silinmiş ya da gizli video
    }
    let mut t = Track { title, link: format!("https://music.youtube.com/watch?v={id}"), id, ..Default::default() };
    let info: Vec<_> = runs(row, 1).into_iter().chain(runs(row, 2)).collect();
    for (text, kind) in &info {
        match kind.as_str() {
            "MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL" => t.artists.push(text.clone()),
            "MUSIC_PAGE_TYPE_ALBUM" => t.album = text.clone(),
            _ => {}
        }
    }
    if t.artists.is_empty() {
        // Bağlantısız sanatçı: ilk parça.
        t.artists.extend(info.first().map(|(s, _)| s.trim().to_string()).filter(|s| !s.is_empty() && clock(s) == 0));
    }
    t.secs = clock(&str_at(row, "/fixedColumns/0/musicResponsiveListItemFixedColumnRenderer/text/runs/0/text"));
    if t.secs == 0 {
        t.secs = info.iter().rev().map(|(s, _)| clock(s)).find(|s| *s > 0).unwrap_or(0);
    }
    Some(tidy_video(t))
}

fn next_token(items: &[Value]) -> Option<String> {
    let s = str_at(items.last()?, "/continuationItemRenderer/continuationEndpoint/continuationCommand/token");
    (!s.is_empty()).then_some(s)
}

/// Herkese açık (ya da bağlantısı olanlara açık) liste.
pub fn read(id: &str, on: &mut dyn FnMut(usize) -> bool) -> Result<List, Stop> {
    let v = post("browse", json!({ "browseId": format!("VL{id}") }))?;
    let (name, first) = parse_page(&v);
    let mut tracks: Vec<Track> = first.iter().filter_map(parse_row).collect();
    if tracks.is_empty() && name.is_empty() {
        return msg(t!("YouTube listesi okunamadı. Liste gizliyse Google hesabını bağla.", "Couldn't read the YouTube playlist. If it is private, connect your Google account."));
    }
    let mut token = next_token(first);
    for _ in 0..MAX_PAGES {
        if !on(tracks.len()) {
            return Err(Stop::Cancelled);
        }
        let Some(t) = token else { break };
        let v = post("browse", json!({ "continuation": t }))?;
        let items = list_at(&v, "/onResponseReceivedActions/0/appendContinuationItemsAction/continuationItems");
        tracks.extend(items.iter().filter_map(parse_row));
        token = next_token(items);
    }
    Ok(List { name, tracks, note: None })
}

fn parse_page(v: &Value) -> (String, &[Value]) {
    let head = "/contents/twoColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents/0";
    let mut name = str_at(v, &format!("{head}/musicResponsiveHeaderRenderer/title/runs/0/text"));
    if name.is_empty() {
        // Kullanıcının kendi listesi düzenlenebilir başlıkla gelir.
        name = str_at(v, &format!("{head}/musicEditablePlaylistDetailHeaderRenderer/header/musicResponsiveHeaderRenderer/title/runs/0/text"));
    }
    (name, list_at(v, "/contents/twoColumnBrowseResultsRenderer/secondaryContents/sectionListRenderer/contents/0/musicPlaylistShelfRenderer/contents"))
}

pub fn search(query: &str) -> Result<Vec<Track>, Stop> {
    Ok(parse_search(&post("search", json!({ "query": query, "params": SONGS }))?))
}

fn parse_search(v: &Value) -> Vec<Track> {
    list_at(v, "/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .iter()
        .flat_map(|s| list_at(s, "/musicShelfRenderer/contents"))
        .filter_map(parse_row)
        .collect()
}

/// Hesapsız hedef: YouTube'un geçici liste adresleri, 50'şer video.
pub fn quick_links(ids: &[String]) -> Vec<String> {
    ids.chunks(QUICK).map(|c| format!("https://www.youtube.com/watch_videos?video_ids={}", c.join(","))).collect()
}

/// Bağlantıdaki liste kimliği.
pub fn list_id(link: &str) -> Option<String> {
    let q = link.split_once('?')?.1.split('#').next()?;
    let id = q.split('&').find_map(|kv| kv.strip_prefix("list="))?;
    // RD… karışımları kişiye özel ve sonsuzdur; LL/WL gizlidir.
    (id.len() >= 10 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')).then(|| id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, title: &str, second: Value, fixed: Option<&str>) -> Value {
        let mut r = json!({"musicResponsiveListItemRenderer": {
            "playlistItemData": {"videoId": id},
            "flexColumns": [
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": title}]}}},
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": second}}},
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {}}}
            ]}});
        if let Some(f) = fixed {
            r["musicResponsiveListItemRenderer"]["fixedColumns"] = json!([{"musicResponsiveListItemFixedColumnRenderer": {"text": {"runs": [{"text": f}]}}}]);
        }
        r
    }

    fn link(text: &str, kind: &str) -> Value {
        json!({"text": text, "navigationEndpoint": {"browseEndpoint": {"browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": kind}}}}})
    }

    #[test]
    fn liste_satiri() {
        let t = parse_row(&row("v1", "Song", json!([link("A", "MUSIC_PAGE_TYPE_ARTIST"), {"text": " & "}, link("B", "MUSIC_PAGE_TYPE_ARTIST")]), Some("3:55"))).unwrap();
        assert_eq!((t.artists.join("|").as_str(), t.secs, t.id.as_str()), ("A|B", 235, "v1"));
        assert!(parse_row(&row("", "Gizli", json!([]), None)).is_none());
    }

    #[test]
    fn arama_satiri() {
        let r = row("v2", "Song", json!([link("A", "MUSIC_PAGE_TYPE_ARTIST"), {"text": " • "}, link("Alb", "MUSIC_PAGE_TYPE_ALBUM"), {"text": " • "}, {"text": "5:21"}]), None);
        let v = json!({"contents": {"tabbedSearchResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [{}, {"musicShelfRenderer": {"contents": [r]}}]}}}}]}}});
        let t = &parse_search(&v)[0];
        assert_eq!((t.album.as_str(), t.secs, t.artist().as_str()), ("Alb", 321, "A"));
    }

    #[test]
    fn baglantilar() {
        assert_eq!(list_id("https://www.youtube.com/watch?v=abc&list=PL1234567890&index=2").as_deref(), Some("PL1234567890"));
        assert_eq!(list_id("https://youtu.be/abc"), None);
        let ids: Vec<String> = (0..120).map(|i| i.to_string()).collect();
        assert_eq!(quick_links(&ids).len(), 3);
    }

    /// Ağ ister: `cargo test -p carlui-playlist -- --ignored`.
    #[test]
    #[ignore]
    fn canli_arama() {
        let r = search("tarkan dudu").unwrap();
        assert!(r.iter().any(|t| t.title.contains("Dudu") && t.secs > 0), "{r:?}");
    }
}
