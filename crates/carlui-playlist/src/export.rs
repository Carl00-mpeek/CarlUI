//! Yazılamayan servisler için çıktı: bulunan şarkıların bağlantılarını
//! taşıyan HTML sayfası ve iTunes'un içe aktaracağı XML.

use crate::{
    itunes::escape,
    model::{Service, Track},
    net::Stop,
    services::music_dir,
};
use std::path::PathBuf;

/// Windows dosya adında geçemeyen harfler atılır.
fn file_name(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { ' ' } else { c }).take(80).collect();
    match s.trim().trim_end_matches('.').trim() {
        "" => t!("Liste", "Playlist").into(),
        s => s.to_string(),
    }
}

/// `Müzik\Playlist Aktarıcı\ad.uzantı`; varsa numaralanır.
pub fn save(name: &str, ext: &str, body: &str) -> Result<PathBuf, Stop> {
    let dir = music_dir().join(t!("Playlist Aktarıcı", "Playlist Converter"));
    let err = |e: std::io::Error| Stop::Msg(format!("{}: {e}", dir.display()));
    std::fs::create_dir_all(&dir).map_err(err)?;
    let base = file_name(name);
    let path = (1..1000)
        .map(|i| if i == 1 { dir.join(format!("{base}.{ext}")) } else { dir.join(format!("{base} ({i}).{ext}")) })
        .find(|p| !p.exists())
        .unwrap_or_else(|| dir.join(format!("{base}.{ext}")));
    std::fs::write(&path, body).map_err(err)?;
    Ok(path)
}

pub fn html(name: &str, service: Service, rows: &[Track], missing: &[String]) -> String {
    let title = format!("{} · {}", escape(name), service.name());
    let mut o = format!(
        "<!doctype html><meta charset=utf-8><title>{title}</title><style>body{{font:15px Segoe UI,sans-serif;background:#16131c;color:#eee;max-width:760px;margin:40px auto;padding:0 16px}}a{{color:inherit;text-decoration:none;display:block;padding:9px 12px;border-radius:6px}}a:hover{{background:#ffffff14}}a:visited{{opacity:.45}}small{{opacity:.6}}</style><h2>{title}</h2>"
    );
    for t in rows.iter().filter(|t| t.link.starts_with("https://")) {
        o.push_str(&format!("<a href=\"{}\" target=_blank rel=noreferrer>{}<br><small>{}</small></a>", escape(&t.link), escape(&t.title), escape(&t.artist())));
    }
    if !missing.is_empty() {
        o.push_str(&format!("<h3>{}</h3>", t!("Bulunamayanlar", "Not found")));
        missing.iter().for_each(|m| o.push_str(&format!("<p>{}</p>", escape(m))));
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adlar_ve_kacis() {
        assert_eq!(file_name(" a/b:c. "), "a b c");
        assert!(!file_name("???").is_empty());
        let t = Track { title: "<b>".into(), link: "https://x/?a=1&b=\"".into(), ..Default::default() };
        let bad = Track { title: "kötü".into(), link: "javascript:alert(1)".into(), ..Default::default() };
        let h = html("L", Service::Deezer, &[t, bad], &["<i>".into()]);
        assert!(h.contains("&lt;b&gt;") && h.contains("&amp;b=&quot;") && !h.contains("javascript") && h.contains("&lt;i&gt;"));
    }
}
