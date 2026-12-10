//! Bu modül "hangi ses oturumu medya, hangisi değil?" sorununu çözüyor:
//! varsayılan çıkış aygıtındaki ses oturumları (Ses Karıştırıcısı'ndaki
//! uygulamalar) medya uygulamasına ait olanlar ve diğerleri diye ayrılır;
//! her adımda iki grubun tepe değerleri okunur. Medya kimliği ses oturumuna
//! eşlenemezse (ör. tanınmayan bir oynatıcı) sesli sohbet uygulamaları dışındaki
//! her şey medya sayılır.

use carlui_core::quick::process_exe;
use std::collections::HashSet;
use windows::{
    core::Interface,
    Win32::{
        Media::Audio::{Endpoints::IAudioMeterInformation, *},
        System::Com::{CoCreateInstance, CLSCTX_ALL},
    },
};

/// Sesli sohbet uygulamaları (exe adı, uzantısız, küçük harf).
const VOICE: &[&str] = &[
    "discord", "discordptb", "discordcanary", "vesktop", "legcord", "webcord", "teamspeak", "ts3client_win64", "ts3client_win32", "teams", "ms-teams",
    "zoom", "skype", "slack", "mumble", "whatsapp", "telegram", "signal", "guilded", "viber", "element",
];

pub fn is_voice(exe: &str) -> bool {
    VOICE.contains(&crate::audio::stem(exe).as_str())
}

struct Meter {
    m: IAudioMeterInformation,
    vol: ISimpleAudioVolume,
    media: bool,
}

pub struct Sessions {
    meters: Vec<Meter>,
}

/// Bir adımdaki ölçüm.
pub struct Levels {
    pub media: f32,
    pub other: f32,
    /// Medya oturumlarının en yüksek ses kaydırıcısı (0..1).
    pub volume: f32,
}

fn pid_of(v: &ISimpleAudioVolume) -> Option<u32> {
    unsafe { v.cast::<IAudioSessionControl2>().ok()?.GetProcessId().ok() }
}

impl Sessions {
    /// `app`: medya oturumunun kimliği (GSMTC). COM başlatılmış olmalı.
    pub fn scan(app: &str) -> Self {
        let media: HashSet<u32> = crate::audio::app_volumes(app).iter().filter_map(pid_of).filter(|&p| p != 0).collect();
        let mut meters = Vec::new();
        unsafe {
            let all = (|| {
                let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
                let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
                let mgr: IAudioSessionManager2 = dev.Activate(CLSCTX_ALL, None).ok()?;
                mgr.GetSessionEnumerator().ok()
            })();
            let Some(list) = all else { return Self { meters } };
            for i in 0..list.GetCount().unwrap_or(0) {
                let Ok(ctl) = list.GetSession(i) else { continue };
                if ctl.GetState().is_ok_and(|s| s == AudioSessionStateExpired) {
                    continue;
                }
                let (Ok(m), Ok(vol)) = (ctl.cast::<IAudioMeterInformation>(), ctl.cast::<ISimpleAudioVolume>()) else { continue };
                let pid = pid_of(&vol).unwrap_or(0);
                let is_media = if media.is_empty() { pid != 0 && !is_voice(&process_exe(pid)) } else { media.contains(&pid) };
                meters.push(Meter { m, vol, media: is_media });
            }
        }
        Self { meters }
    }

    pub fn read(&self) -> Levels {
        let mut l = Levels { media: 0.0, other: 0.0, volume: 0.0 };
        for s in &self.meters {
            let p = unsafe { s.m.GetPeakValue().unwrap_or(0.0) };
            if s.media {
                l.media = l.media.max(p);
                l.volume = l.volume.max(unsafe { s.vol.GetMasterVolume().unwrap_or(1.0) });
            } else {
                l.other += p;
            }
        }
        if l.volume == 0.0 {
            l.volume = 1.0;
        }
        l
    }
}
