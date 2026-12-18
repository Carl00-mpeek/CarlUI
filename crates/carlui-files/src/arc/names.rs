//! Arşivdeki adların denetimi: güvensiz yol, riskli ve yanıltıcı uzantı.

pub(super) fn reserved(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$") {
        return true;
    }
    let b = stem.as_bytes();
    // COM1…COM9, LPT1…LPT9 ve üst simge rakamlı biçimleri (COM¹).
    (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.chars().count() == 4 && stem.chars().nth(3).is_some_and(|c| matches!(c, '1'..='9' | '¹' | '²' | '³')) && b.len() >= 4
}

/// Yazı yönünü değiştiren görünmez karakterler (uzantı gizleme hilesi).
pub(super) fn bidi(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{061C}')
}

pub(super) fn safe_part(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.chars().count() <= 255
        && !s.ends_with(' ')
        && !s.ends_with('.')
        && !s.chars().any(|c| c.is_control() || bidi(c) || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        && !reserved(s)
}

/// Arşiv içi yol ("/" ile ayrılmış) Windows'ta güvenle çıkarılabilir mi.
pub fn safe(rel: &str) -> bool {
    !rel.is_empty() && rel.len() <= 1024 && rel.split('/').all(safe_part)
}

pub(super) fn norm(name: &str) -> String {
    name.replace('\\', "/").trim_end_matches('/').to_string()
}

/// Çift tıklayınca çalışan (kod yürüten) dosya türleri.
pub fn risky(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "exe" | "com" | "bat" | "cmd" | "msi" | "msp" | "scr" | "pif" | "cpl" | "ps1" | "psm1" | "vbs" | "vbe" | "js" | "jse" | "wsf" | "wsh" | "hta" | "lnk" | "url" | "reg" | "jar" | "msc" | "scf" | "appx" | "msix" | "appref-ms" | "library-ms" | "settingcontent-ms" | "chm" | "iso" | "img" | "vhd" | "vhdx" | "xll" | "application"
    )
}

/// "fatura.pdf.exe" gibi gerçek türü gizleyen ad.
pub fn deceptive(name: &str) -> bool {
    if name.chars().any(bidi) {
        return true;
    }
    let parts: Vec<&str> = name.split('.').collect();
    parts.len() >= 3 && risky(name) && {
        let inner = parts[parts.len() - 2].to_ascii_lowercase();
        matches!(inner.as_str(), "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "jpg" | "jpeg" | "png" | "gif" | "mp3" | "mp4" | "avi" | "zip" | "rar" | "rtf" | "csv" | "html")
    }
}
