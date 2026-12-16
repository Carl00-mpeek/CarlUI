//! Medya tuşları:
//! - **Soloist ve kulaklık/klavye medya tuşları:** Soloist penceresiz çalıştığı
//!   için Windows'ta medya oturumu yoktur; kulaklığın oynat/durdur, ileri/geri
//!   tuşları ona hiç gitmez. Soloist çalarken ada kendi penceresi adına bir
//!   sistem medya oturumu (SMTC) açar, Soloist'in durumunu oraya yazar ve
//!   gelen tuşları Soloist'e (Spotify Web API) iletir. Soloist çalmıyorken
//!   oturum kapalıdır; tuşlar başka uygulamalara gider.
//! - **Kısayollar:** Ctrl+Alt+→/← sonraki/önceki, ↓ oynat/duraklat, ↑ karıştır
//!   (Spotify'da kapalı → karıştır → mix). AltGr (Ctrl+Alt) ile yazılan
//!   harflerle çakışmasın diye yalnızca ok tuşları. Oyunda kalkar.

use super::*;
use windows::{
    Foundation::TypedEventHandler,
    Media::{MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls, SystemMediaTransportControlsButton, SystemMediaTransportControlsButtonPressedEventArgs},
};

/// SMTC düğmesine basıldı; wParam: `SystemMediaTransportControlsButton`.
pub(crate) const WM_APP_SMTC: u32 = WM_APP + 16;

const HOTKEY_NEXT: i32 = 11;
const HOTKEY_PREV: i32 = 12;
const HOTKEY_PLAY: i32 = 13;
const HOTKEY_SHUFFLE: i32 = 14;
const KEYS: [(i32, u32); 4] = [(HOTKEY_NEXT, 0x27), (HOTKEY_PREV, 0x25), (HOTKEY_PLAY, 0x28), (HOTKEY_SHUFFLE, 0x26)];

/// Adanın Soloist için açtığı sistem medya oturumu.
pub(crate) struct Smtc {
    smtc: SystemMediaTransportControls,
    /// Son yazılan (başlık, sanatçı, çalıyor mu); aynıysa yeniden yazılmaz.
    shown: Option<(String, String, bool)>,
}

impl Smtc {
    pub(crate) fn new(hwnd: HWND) -> Option<Self> {
        let interop = windows::core::factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>().ok()?;
        let smtc: SystemMediaTransportControls = unsafe { interop.GetForWindow(hwnd) }.map_err(|e| warn!("Soloist medya oturumu açılamadı: {e}")).ok()?;
        let target = hwnd.0 as isize;
        let _ = smtc.ButtonPressed(&TypedEventHandler::<SystemMediaTransportControls, SystemMediaTransportControlsButtonPressedEventArgs>::new(move |_, args| {
            if let Some(a) = args.as_ref() {
                let b = a.Button()?;
                unsafe {
                    let _ = PostMessageW(HWND(target as _), WM_APP_SMTC, WPARAM(b.0 as usize), LPARAM(0));
                }
            }
            Ok(())
        }));
        let _ = smtc.SetIsEnabled(false);
        Some(Self { smtc, shown: None })
    }

    /// Kartta Soloist varsa oturumu onun durumuna getirir, yoksa kapatır.
    pub(crate) fn sync(&mut self, m: Option<&Snap>) {
        let Some(m) = m.filter(|m| m.app == media::SOLOIST_APP) else {
            if self.shown.take().is_some() {
                let _ = self.smtc.SetPlaybackStatus(MediaPlaybackStatus::Closed);
                let _ = self.smtc.SetIsEnabled(false);
            }
            return;
        };
        let now = (m.title.clone(), m.artist.clone(), m.playing);
        if self.shown.as_ref() == Some(&now) {
            return;
        }
        let s = &self.smtc;
        let _ = s.SetIsEnabled(true);
        let _ = s.SetIsPlayEnabled(true);
        let _ = s.SetIsPauseEnabled(true);
        let _ = s.SetIsNextEnabled(m.can_next);
        let _ = s.SetIsPreviousEnabled(m.can_prev);
        let _ = s.SetPlaybackStatus(if m.playing { MediaPlaybackStatus::Playing } else { MediaPlaybackStatus::Paused });
        if self.shown.as_ref().is_none_or(|(t, a, _)| *t != m.title || *a != m.artist) {
            if let Ok(d) = s.DisplayUpdater() {
                let _ = d.SetType(MediaPlaybackType::Music);
                if let Ok(p) = d.MusicProperties() {
                    let _ = p.SetTitle(&HSTRING::from(m.title.as_str()));
                    let _ = p.SetArtist(&HSTRING::from(m.artist.as_str()));
                }
                let _ = d.Update();
            }
        }
        self.shown = Some(now);
    }
}

/// Bu sürecin kendi medya oturumu mu (izleyici onu ayrı bir uygulama sanmasın).
pub(crate) fn is_ours(app: &str) -> bool {
    app.to_ascii_lowercase().contains("carlui")
}

impl App {
    /// Ayar ya da oyun durumu değişince kısayolları yeniden kurar.
    pub(crate) fn set_media_keys(&mut self) {
        let hwnd = self.island.hwnd;
        for (id, _) in KEYS {
            carlui_core::hotkey::unregister(hwnd, id);
        }
        if !self.cfg.island.media_keys || self.game {
            return;
        }
        let mods = carlui_core::keys::Mods { ctrl: true, alt: true, ..Default::default() };
        for (id, vk) in KEYS {
            if let Err(e) = carlui_core::hotkey::register(hwnd, id, carlui_core::keys::Combo { mods, vk }) {
                warn!("medya kısayolu Ctrl+Alt+{vk:#x} kaydedilemedi (başka bir uygulama kullanıyor olabilir): {e}");
            }
        }
    }

    fn media_key(&mut self, id: i32) {
        if self.media.is_none() {
            return;
        }
        match id {
            HOTKEY_NEXT => self.skip(Hit::Next),
            HOTKEY_PREV => self.skip(Hit::Prev),
            HOTKEY_PLAY => self.play_pause(),
            HOTKEY_SHUFFLE => self.toggle_extra(true),
            _ => return,
        }
        // Panel kapalıysa ne olduğu kısa bir göstergeyle belli olsun.
        if !matches!(self.island.view, View::MediaFull) && self.cfg.notify.media_bar {
            self.show_osd(Osd::Track);
        }
    }

    fn smtc_button(&mut self, b: SystemMediaTransportControlsButton) {
        let playing = self.media.as_ref().is_some_and(|m| m.playing);
        match b {
            SystemMediaTransportControlsButton::Play if !playing => self.play_pause(),
            SystemMediaTransportControlsButton::Pause | SystemMediaTransportControlsButton::Stop if playing => self.play_pause(),
            SystemMediaTransportControlsButton::Next => self.skip(Hit::Next),
            SystemMediaTransportControlsButton::Previous => self.skip(Hit::Prev),
            _ => {}
        }
    }
}

pub(crate) fn window_message(msg: u32, wp: WPARAM) -> Option<LRESULT> {
    match msg {
        WM_HOTKEY if KEYS.iter().any(|(id, _)| *id == wp.0 as i32) => {
            with_app(|a| a.media_key(wp.0 as i32));
            Some(LRESULT(0))
        }
        WM_APP_SMTC => {
            with_app(|a| a.smtc_button(SystemMediaTransportControlsButton(wp.0 as i32)));
            Some(LRESULT(0))
        }
        _ => None,
    }
}
