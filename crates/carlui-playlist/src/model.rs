//! Servislerden bağımsız şarkı ve liste.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Service {
    Spotify,
    YouTube,
    Apple,
    Deezer,
    Itunes,
}

impl Service {
    pub const ALL: [Service; 5] = [Service::Spotify, Service::YouTube, Service::Apple, Service::Deezer, Service::Itunes];

    pub fn name(self) -> &'static str {
        match self {
            Service::Spotify => "Spotify",
            Service::YouTube => "YouTube",
            Service::Apple => "Apple Music",
            Service::Deezer => "Deezer",
            Service::Itunes => "iTunes",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub title: String,
    pub artists: Vec<String>,
    #[serde(default)]
    pub album: String,
    /// Saniye; bilinmiyorsa 0.
    #[serde(default)]
    pub secs: u32,
    #[serde(default)]
    pub isrc: String,
    /// Servisteki kimlik: Spotify URI, YouTube video kimliği, Apple/Deezer/iTunes numarası.
    pub id: String,
    /// Tarayıcıda açılacak adres (varsa).
    #[serde(default)]
    pub link: String,
}

impl Track {
    pub fn artist(&self) -> String {
        self.artists.join(", ")
    }

    /// "Sanatçı – Şarkı".
    pub fn label(&self) -> String {
        if self.artists.is_empty() {
            self.title.clone()
        } else {
            format!("{} – {}", self.artist(), self.title)
        }
    }

    /// Eşitlemede şarkıyı tanıyan anahtar.
    pub fn key(&self) -> String {
        if self.id.is_empty() {
            self.label().to_lowercase()
        } else {
            self.id.clone()
        }
    }
}

/// Bir servisteki listenin adresi.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ListRef {
    pub service: Service,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub count: Option<u32>,
    /// Kullanıcının bağlı hesabındaki kendi listesi: yazılabilir.
    #[serde(default)]
    pub own: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct List {
    pub name: String,
    pub tracks: Vec<Track>,
    /// Kaynak hepsini vermediyse nedeni.
    pub note: Option<String>,
}
