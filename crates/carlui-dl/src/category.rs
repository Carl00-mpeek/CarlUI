//! Tür klasörleri: İndirilenler\Programlar, Sıkıştırılmış, Müzik, Video,
//! Belgeler. Tanınmayan türler İndirilenler'in kendisine iner.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Programs,
    Compressed,
    Music,
    Video,
    Documents,
    Other,
}

const PROGRAMS: &[&str] = &["exe", "msi", "msix", "msixbundle", "appx", "appxbundle", "apk", "iso", "img", "bat", "cmd", "ps1", "reg"];
const COMPRESSED: &[&str] = &["zip", "rar", "7z", "gz", "tar", "xz", "bz2", "tgz", "zst", "cab", "lz", "lzma"];
const MUSIC: &[&str] = &["mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "wma", "mid", "midi"];
const VIDEO: &[&str] = &["mp4", "mkv", "avi", "mov", "wmv", "webm", "flv", "m4v", "mpg", "mpeg", "ts", "3gp"];
const DOCUMENTS: &[&str] = &["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp", "rtf", "txt", "csv", "epub", "md"];

impl Category {
    pub const ALL: [Category; 6] = [Category::Programs, Category::Compressed, Category::Video, Category::Music, Category::Documents, Category::Other];

    /// Dosya adının uzantısına göre.
    pub fn of(name: &str) -> Category {
        let ext = name.rsplit_once('.').map(|p| p.1.to_ascii_lowercase()).unwrap_or_default();
        let has = |list: &[&str]| list.contains(&ext.as_str());
        if has(PROGRAMS) {
            Category::Programs
        } else if has(COMPRESSED) {
            Category::Compressed
        } else if has(MUSIC) {
            Category::Music
        } else if has(VIDEO) {
            Category::Video
        } else if has(DOCUMENTS) {
            Category::Documents
        } else {
            Category::Other
        }
    }

    /// Ekranda ve klasör adında görünen ad.
    pub fn label(self) -> &'static str {
        match self {
            Category::Programs => t!("Programlar", "Programs"),
            Category::Compressed => t!("Sıkıştırılmış", "Compressed"),
            Category::Music => t!("Müzik", "Music"),
            Category::Video => t!("Video", "Video"),
            Category::Documents => t!("Belgeler", "Documents"),
            Category::Other => t!("Diğer", "Other"),
        }
    }

    /// Kayıt dosyasındaki sabit anahtar (dilden bağımsız).
    pub fn key(self) -> &'static str {
        match self {
            Category::Programs => "programs",
            Category::Compressed => "compressed",
            Category::Music => "music",
            Category::Video => "video",
            Category::Documents => "documents",
            Category::Other => "other",
        }
    }
}

/// Dosyanın ineceği klasör. `sort` kapalıysa ya da tür tanınmıyorsa `base`.
pub fn folder(base: &Path, name: &str, sort: bool) -> PathBuf {
    match Category::of(name) {
        Category::Other => base.to_path_buf(),
        _ if !sort => base.to_path_buf(),
        c => base.join(c.label()),
    }
}
