//! Dosya adları: adresten, `Content-Disposition`'dan; çakışmayan yol.

use std::path::{Path, PathBuf};

/// Yarım dosyanın uzantısı; yalnızca tamamlanınca asıl adını alır.
pub const PART: &str = ".carlui-part";

/// Yarım dosyanın yolu.
pub fn part_of(dest: &Path) -> PathBuf {
    PathBuf::from(format!("{}{PART}", dest.display()))
}

/// "%20" gibi kodları çözer.
pub fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Windows'ta geçersiz karakterleri ayıklar.
pub fn clean(name: &str) -> String {
    let s: String = name.chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c }).collect();
    let s = s.trim().trim_end_matches('.').to_string();
    if s.is_empty() { t!("indirilen", "download").into() } else { s }
}

/// Adresten dosya adı tahmini ("…/setup.exe?x=1" → "setup.exe").
pub fn from_url(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let after = path.split_once("://").map(|p| p.1).unwrap_or(path);
    let last = after.split('/').skip(1).filter(|s| !s.is_empty()).last().unwrap_or("");
    let name = decode(last);
    if name.is_empty() { clean(after.split('/').next().unwrap_or(t!("indirilen", "download"))) + ".html" } else { clean(&name) }
}

/// `Content-Disposition: attachment; filename="x.zip"` (filename* önce).
pub fn from_disposition(h: &str) -> Option<String> {
    // ASCII küçültme: bayt uzunluğu değişmez, bulunan konum özgün metinde de geçerli
    // ("İ" gibi harfler `to_lowercase` ile uzar, konum kayar ve kesme panikler).
    let lower = h.to_ascii_lowercase();
    if let Some(i) = lower.find("filename*=") {
        let v = h[i + 10..].split(';').next()?.trim().trim_matches('"');
        let v = v.split_once("''").map(|p| p.1).unwrap_or(v);
        return Some(clean(&decode(v)));
    }
    let i = lower.find("filename=")?;
    let v = h[i + 9..].split(';').next()?.trim().trim_matches('"');
    (!v.is_empty()).then(|| clean(v))
}

/// Var olan dosyanın (ya da yarım dosyanın) üstüne yazmamak için "ad (1).uz".
pub fn unique(dir: &Path, name: &str) -> PathBuf {
    let free = |p: &Path| !p.exists() && !part_of(p).exists();
    let p = dir.join(name);
    if free(&p) {
        return p;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (1..1000).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| free(p)).unwrap_or(p)
}
