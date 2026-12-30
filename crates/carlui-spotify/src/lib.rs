//! Spotify Web API: hesabı bağlama (PKCE, istemci sırrı yok), şarkı arama,
//! çalma listeleri ve Spotify penceresini öne getirmeden çalma. Çalma
//! Spotify Premium ister. Ağ işleri WinHTTP üstünden (`carlui_dl::http`);
//! hepsi engelleyicidir, arka plan iş parçacığından çağrılmalı.
//!
//! Yenileme anahtarı DPAPI ile şifrelenip `spotify.json`'da durur; erişim
//! anahtarı yalnızca bellekte tutulur ve süresi dolunca kendiliğinden yenilenir.

#[macro_use]
extern crate carlui_core;

mod api;
mod auth;
pub mod device;
pub mod library;
pub mod soloist;
mod store;

/// Başka servislerin OAuth bağlantısı ve şifreli kaydı için ortak parçalar.
pub mod oauth {
    pub use crate::auth::{enc, pkce, wait_code, Pkce};
    pub use crate::store::{b64, b64_decode, seal, unseal, STD, URL};
}

pub use api::{control, likeable, liked, loading, now_playing, pause, player_json, play_list, play_track, playlists, playlists_cached, playlists_error, prefetch, prefetch_volume, resume, set_liked, set_volume, volume_cached, Control, NowPlaying, Playlist, Repeat, Track};
pub use auth::{connect, valid_client_id, REDIRECT};
pub use device::Target;

/// Spotify işinin neden olmadığı.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// Hesap bağlanmamış.
    NotConnected,
    /// Çalacak cihaz yok (Spotify masaüstü uygulaması açık değil).
    NoDevice,
    /// Arama ya da çalma listesi sonuç vermedi.
    NotFound,
    /// Hesap Premium değil.
    Premium,
    /// Bağlantının süresi doldu ya da izin geri alındı.
    Auth(String),
    Net(String),
    /// Sunucu beklenmedik bir kod döndü.
    Api(u32, String),
    /// Soloist açılamadı.
    Soloist(String),
    /// Soloist sürümünün süresi doldu (90 gün).
    SoloistExpired,
    /// Soloist açık ama Spotify hesabına henüz bağlanmamış.
    NotPaired,
    /// Duraklatılacak, çalan bir şey yok.
    NothingPlaying,
    /// Bağlantı bu işin iznini içermiyor (eski bağlantı): yeniden bağlanmalı.
    Scope,
}

impl Error {
    pub fn text(&self) -> String {
        match self {
            Error::NotConnected => t!("Spotify hesabı bağlı değil.", "No Spotify account is connected.").into(),
            Error::NoDevice => t!("Spotify açık değil. Önce Spotify uygulamasını aç.", "Spotify isn't open. Open the Spotify app first.").into(),
            Error::NotFound => t!("Spotify'da bulunamadı.", "Not found on Spotify.").into(),
            Error::Premium => t!("Arka planda çalma Spotify Premium ister.", "Background playback needs Spotify Premium.").into(),
            Error::Auth(m) | Error::Net(m) | Error::Soloist(m) => m.clone(),
            Error::SoloistExpired => t!("Soloist'in süresi doldu. Ayarlar → Arama ve pano'dan güncelle.", "Soloist has expired. Update it in Settings → Search and clipboard.").into(),
            Error::NotPaired if !soloist::lan_allowed() => t!(
                "Telefon \"CarlUI\"yi göremiyor: güvenlik duvarı engelliyor. Ayarlar › Arama ve pano › Spotify › Kurulum › Yerel ağ izni'nde \"İzin ver\"e bas.",
                "Your phone can't see \"CarlUI\": the firewall blocks it. Press \"Allow\" under Settings › Search and clipboard › Spotify › Setup › Network access."
            )
            .into(),
            Error::Scope => t!(
                "Bu iş için Spotify izni yok. Ayarlar → Arama ve pano'dan Spotify'ı yeniden bağla.",
                "Spotify hasn't granted permission for this. Reconnect Spotify in Settings → Search and clipboard."
            )
            .into(),
            Error::NothingPlaying => t!("Spotify'da çalan bir şey yok.", "Nothing is playing on Spotify.").into(),
            Error::NotPaired => t!(
                "Spotify'da \"CarlUI\" cihazı görünmüyor. İlk kullanımda telefondaki Spotify'da cihazlardan \"CarlUI\"yi bir kez seç (aynı ağda).",
                "\"CarlUI\" isn't visible in Spotify yet. The first time, pick \"CarlUI\" from the devices list in Spotify on your phone (same network)."
            )
            .into(),
            Error::Api(code, m) if m.is_empty() => t!(format!("Spotify {code} döndü."), format!("Spotify returned {code}.")),
            Error::Api(code, m) => t!(format!("Spotify {code} döndü: {m}"), format!("Spotify returned {code}: {m}")),
        }
    }
}

/// Hesap bağlı mı (yenileme anahtarı kayıtlı)?
pub fn connected() -> bool {
    !store::load().refresh.is_empty()
}

/// Kayıtlı istemci kimliği (bağlantı kesilse de kalır).
pub fn client_id() -> String {
    store::load().client_id
}

/// Bağlantıyı keser: yenileme anahtarı silinir, istemci kimliği kalır.
pub fn disconnect() {
    let mut s = store::load();
    s.refresh.clear();
    store::save(&s);
    auth::forget();
    api::forget();
    info!("Spotify bağlantısı kesildi");
}
