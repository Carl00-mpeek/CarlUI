//! iTunes (Windows): kitaplık XML'indeki listeleri okur; hedef olarak
//! iTunes'un "Çalma Listesini İçe Aktar" komutunun okuyacağı XML'i yazar.
//! iTunes içe aktarırken yalnızca kitaplıkta zaten olan şarkıları alır, bu
//! yüzden hedefte aday listesi kullanıcının kendi kitaplığıdır.

use crate::{
    model::{List, ListRef, Service, Track},
    net::{msg, Stop},
};
use std::path::{Path, PathBuf};

/// Apple özellik listesi (plist) değeri. Sözlük sırası korunur.
#[derive(Clone, Debug, PartialEq)]
pub enum Plist {
    Dict(Vec<(String, Plist)>),
    Array(Vec<Plist>),
    /// Etiket adı (string, integer, date…) ve çözülmüş metni.
    Leaf(String, String),
}

impl Plist {
    pub fn get(&self, key: &str) -> Option<&Plist> {
        match self {
            Plist::Dict(d) => d.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn text(&self, key: &str) -> String {
        match self.get(key) {
            Some(Plist::Leaf(_, s)) => s.clone(),
            _ => String::new(),
        }
    }

    fn items(&self, key: &str) -> &[Plist] {
        match self.get(key) {
            Some(Plist::Array(a)) => a,
            _ => &[],
        }
    }
}

struct Reader<'a> {
    s: &'a str,
    i: usize,
}

impl<'a> Reader<'a> {
    /// Sonraki etiket: (önündeki metin, etiketin içi).
    fn tag(&mut self) -> Option<(&'a str, &'a str)> {
        loop {
            let rest = &self.s[self.i..];
            let a = rest.find('<')?;
            if rest[a..].starts_with("<!--") {
                self.i += a + rest[a..].find("-->")? + 3;
                continue;
            }
            let b = a + rest[a..].find('>')?;
            self.i += b + 1;
            let t = &rest[a + 1..b];
            if t.starts_with(['?', '!']) {
                continue;
            }
            return Some((&rest[..a], t));
        }
    }

    fn leaf(&mut self) -> Option<String> {
        let (text, close) = self.tag()?;
        close.starts_with('/').then(|| unescape(text))
    }

    fn value(&mut self, tag: &str, depth: usize) -> Option<Plist> {
        if depth > 32 {
            return None;
        }
        if let Some(t) = tag.strip_suffix('/') {
            return Some(match t.trim() {
                "dict" => Plist::Dict(Vec::new()),
                "array" => Plist::Array(Vec::new()),
                t => Plist::Leaf(t.into(), String::new()),
            });
        }
        match tag.split_whitespace().next()? {
            "dict" => {
                let mut d = Vec::new();
                loop {
                    match self.tag()?.1 {
                        "/dict" => return Some(Plist::Dict(d)),
                        "key" => {
                            let k = self.leaf()?;
                            let t = self.tag()?.1;
                            d.push((k, self.value(t, depth + 1)?));
                        }
                        _ => return None,
                    }
                }
            }
            "array" => {
                let mut a = Vec::new();
                loop {
                    match self.tag()?.1 {
                        "/array" => return Some(Plist::Array(a)),
                        t => a.push(self.value(t, depth + 1)?),
                    }
                }
            }
            t => Some(Plist::Leaf(t.into(), self.leaf()?)),
        }
    }
}

pub fn parse(xml: &str) -> Option<Plist> {
    let mut r = Reader { s: xml, i: 0 };
    loop {
        let t = r.tag()?.1;
        if !t.starts_with("plist") {
            return r.value(t, 0);
        }
    }
}

fn unescape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        o.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';').filter(|e| *e <= 10) else {
            o.push('&');
            rest = &rest[1..];
            continue;
        };
        let e = &rest[1..end];
        let c = match e {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => e.strip_prefix("#x").map(|h| u32::from_str_radix(h, 16)).or_else(|| e.strip_prefix('#').map(str::parse)).and_then(Result::ok).and_then(char::from_u32),
        };
        match c {
            Some(c) => {
                o.push(c);
                rest = &rest[end + 1..];
            }
            // Tanınmayan: yalnız "&" geçilir, içindeki gerçek kod kaçmasın.
            None => {
                o.push('&');
                rest = &rest[1..];
            }
        }
    }
    o.push_str(rest);
    o
}

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn emit(v: &Plist, depth: usize, o: &mut String) {
    let pad = "\t".repeat(depth);
    match v {
        Plist::Dict(d) => {
            o.push_str(&format!("{pad}<dict>\n"));
            for (k, v) in d {
                o.push_str(&format!("{pad}\t<key>{}</key>\n", escape(k)));
                emit(v, depth + 1, o);
            }
            o.push_str(&format!("{pad}</dict>\n"));
        }
        Plist::Array(a) => {
            o.push_str(&format!("{pad}<array>\n"));
            a.iter().for_each(|v| emit(v, depth + 1, o));
            o.push_str(&format!("{pad}</array>\n"));
        }
        Plist::Leaf(t, s) if s.is_empty() && matches!(t.as_str(), "true" | "false") => o.push_str(&format!("{pad}<{t}/>\n")),
        Plist::Leaf(t, s) => o.push_str(&format!("{pad}<{t}>{}</{t}>\n", escape(s))),
    }
}

fn write_xml(v: &Plist) -> String {
    let mut o = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple Computer//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n");
    emit(v, 0, &mut o);
    o.push_str("</plist>\n");
    o
}

/// iTunes'un kendi yazdığı kitaplık dosyası (varsa).
pub fn default_file(music: &Path) -> Option<PathBuf> {
    ["iTunes\\iTunes Music Library.xml", "iTunes\\iTunes Library.xml"].iter().map(|f| music.join(f)).find(|p| p.is_file())
}

pub fn load(path: &Path) -> Result<Plist, Stop> {
    let b = std::fs::read(path).map_err(|e| Stop::Msg(format!("{}: {e}", path.display())))?;
    // iTunes'un "Çalma Listesini Dışa Aktar" XML'i UTF-8'dir.
    let s = String::from_utf8_lossy(&b);
    match parse(&s).filter(|p| p.get("Tracks").is_some()) {
        Some(p) => Ok(p),
        None => msg(t!("Bu dosya iTunes kitaplık XML'i değil.", "This file isn't an iTunes library XML.")),
    }
}

fn track(d: &Plist) -> Option<Track> {
    let title = d.text("Name");
    let id = d.text("Track ID");
    let artist = d.text("Artist");
    (!title.is_empty() && !id.is_empty()).then(|| Track {
        title,
        artists: if artist.is_empty() { Vec::new() } else { vec![artist] },
        album: d.text("Album"),
        secs: d.text("Total Time").parse::<u32>().unwrap_or(0) / 1000,
        id,
        ..Default::default()
    })
}

/// Listenin dosyadaki kimliği: kalıcı kimlik, yoksa adı.
fn list_id(p: &Plist) -> String {
    match p.text("Playlist Persistent ID") {
        s if s.is_empty() => p.text("Name"),
        s => s,
    }
}

/// Dosyadaki listeler. `ListRef::id` = "liste kimliği|dosya yolu".
pub fn lists(path: &Path) -> Result<Vec<ListRef>, Stop> {
    let lib = load(path)?;
    Ok(lib
        .items("Playlists")
        .iter()
        .filter(|p| p.get("Folder").is_none() && !p.items("Playlist Items").is_empty())
        .map(|p| ListRef { service: Service::Itunes, id: format!("{}|{}", list_id(p), path.display()), name: p.text("Name"), count: Some(p.items("Playlist Items").len() as u32), own: false })
        .collect())
}

pub fn read(id: &str) -> Result<List, Stop> {
    let Some((want, path)) = id.split_once('|') else { return msg("iTunes") };
    let lib = load(Path::new(path))?;
    let Some(p) = lib.items("Playlists").iter().find(|p| list_id(p) == want) else {
        return msg(t!("Liste iTunes kitaplığında artık yok.", "The playlist is no longer in the iTunes library."));
    };
    let tracks = lib.get("Tracks");
    Ok(List { name: p.text("Name"), tracks: p.items("Playlist Items").iter().filter_map(|i| track(tracks?.get(&i.text("Track ID"))?)).collect(), note: None })
}

/// Kitaplıktaki bütün şarkılar (hedef adayları).
pub fn library(lib: &Plist) -> Vec<Track> {
    match lib.get("Tracks") {
        Some(Plist::Dict(d)) => d.iter().filter_map(|(_, t)| track(t)).collect(),
        _ => Vec::new(),
    }
}

/// İçe aktarılacak liste XML'i: seçilen şarkıların kitaplıktaki girdileri aynen kopyalanır.
pub fn playlist_xml(lib: &Plist, name: &str, ids: &[String]) -> String {
    let leaf = |t: &str, s: &str| Plist::Leaf(t.into(), s.into());
    let mut tracks: Vec<(String, Plist)> = Vec::new();
    for id in ids {
        if tracks.iter().any(|(k, _)| k == id) {
            continue;
        }
        if let Some(t) = lib.get("Tracks").and_then(|t| t.get(id)) {
            tracks.push((id.clone(), t.clone()));
        }
    }
    let mut root: Vec<(String, Plist)> = ["Major Version", "Minor Version", "Application Version", "Date", "Features", "Show Content Ratings", "Music Folder", "Library Persistent ID"]
        .iter()
        .filter_map(|k| lib.get(k).map(|v| (k.to_string(), v.clone())))
        .collect();
    root.push(("Tracks".into(), Plist::Dict(tracks)));
    let items = ids.iter().map(|i| Plist::Dict(vec![("Track ID".into(), leaf("integer", i))])).collect();
    root.push((
        "Playlists".into(),
        Plist::Array(vec![Plist::Dict(vec![
            ("Name".into(), leaf("string", name)),
            ("Playlist ID".into(), leaf("integer", "1")),
            ("All Items".into(), leaf("true", "")),
            ("Playlist Items".into(), Plist::Array(items)),
        ])]),
    ));
    write_xml(&Plist::Dict(root))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIB: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple Computer//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Major Version</key><integer>1</integer>
<key>Tracks</key><dict>
 <key>10</key><dict><key>Track ID</key><integer>10</integer><key>Name</key><string>Rock &#38; Roll</string><key>Artist</key><string>Led Zeppelin</string><key>Total Time</key><integer>220500</integer><key>Location</key><string>file://localhost/C:/a%20b.mp3</string></dict>
 <key>12</key><dict><key>Track ID</key><integer>12</integer><key>Name</key><string>B</string></dict>
</dict>
<key>Playlists</key><array>
 <dict><key>Name</key><string>Boş</string></dict>
 <dict><key>Name</key><string>Yol</string><key>Playlist Persistent ID</key><string>AB</string><key>All Items</key><true/><key>Playlist Items</key><array><dict><key>Track ID</key><integer>10</integer></dict><dict><key>Track ID</key><integer>99</integer></dict></array></dict>
</array></dict></plist>"#;

    #[test]
    fn kitaplik_okunur() {
        let dir = std::env::temp_dir().join(format!("carlui-itunes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("lib.xml");
        std::fs::write(&f, LIB).unwrap();
        let l = lists(&f).unwrap();
        assert_eq!((l.len(), l[0].name.as_str(), l[0].count), (1, "Yol", Some(2)));
        let r = read(&l[0].id).unwrap();
        assert_eq!((r.tracks.len(), r.tracks[0].title.as_str(), r.tracks[0].secs), (1, "Rock & Roll", 220));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn yazilan_liste_geri_okunur() {
        let lib = parse(LIB).unwrap();
        assert_eq!(library(&lib).len(), 2);
        let xml = playlist_xml(&lib, "A < B", &["12".into(), "10".into(), "12".into()]);
        let back = parse(&xml).unwrap();
        assert_eq!(library(&back).len(), 2);
        let p = &back.items("Playlists")[0];
        assert_eq!((p.text("Name").as_str(), p.items("Playlist Items").len()), ("A < B", 3));
        assert_eq!(back.get("Tracks").unwrap().get("10").unwrap().text("Location"), "file://localhost/C:/a%20b.mp3");
        assert!(xml.contains("<true/>"));
    }

    #[test]
    fn bozuk_dosya_cokmez() {
        for s in ["", "<", "<plist>", "<plist><dict><key>a</key>", "<dict><string>a</string></dict>", "&#x;"] {
            let _ = parse(s);
        }
        assert_eq!(unescape("a &x b &amp;&#x41;"), "a &x b &A");
    }
}
