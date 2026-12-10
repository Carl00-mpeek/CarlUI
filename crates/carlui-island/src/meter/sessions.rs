//! Bu modül "hangi ses oturumu medya, hangisi değil?" sorununu çözüyor:
//! varsayılan çıkış aygıtındaki ses oturumları (Ses Karıştırıcısı'ndaki
//! uygulamalar) medya uygulamasına ait olanlar ve diğerleri diye ayrılır;
//! her adımda iki grubun tepe değerleri okunur. Medya kimliği ses oturumuna
//! eşlenemezse (ör. tanınmayan bir oynatıcı) sesli sohbet uygulamaları dışındaki
//! her şey medya sayılır. Hoparlörü dinleyen oturumların (CarlUI'nin kendisi,
//! Discord) ölçeri tüm karışımı gösterir; bunlar `mix::other` ile ayıklanır.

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
    pid: u32,
    m: IAudioMeterInformation,
    vol: ISimpleAudioVolume,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Media,
    Other,
    /// CarlUI'nin geri döngü oturumu: ölçeri hoparlöre giden karışımın tepesidir.
    Own,
}

pub struct Sessions {
    meters: Vec<Meter>,
    /// Medya uygulamasının ses oturumu gerçekten bulundu mu?
    known: bool,
}

/// Bir adımdaki ölçüm.
pub struct Levels {
    pub media: f32,
    pub other: f32,
    /// Sesi çıkan (tepesi en yüksek) medya oturumunun ses kaydırıcısı (0..1).
    /// Aynı uygulamanın boşta duran başka oturumu %100'de olabilir.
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
            let Some(list) = all else { return Self { meters, known: false } };
            for i in 0..list.GetCount().unwrap_or(0) {
                let Ok(ctl) = list.GetSession(i) else { continue };
                if ctl.GetState().is_ok_and(|s| s == AudioSessionStateExpired) {
                    continue;
                }
                let (Ok(m), Ok(vol)) = (ctl.cast::<IAudioMeterInformation>(), ctl.cast::<ISimpleAudioVolume>()) else { continue };
                let pid = pid_of(&vol).unwrap_or(0);
                let is_media = if media.is_empty() { pid != 0 && !is_voice(&process_exe(pid)) } else { media.contains(&pid) };
                let kind = match pid {
                    p if p == std::process::id() => Kind::Own,
                    _ if is_media => Kind::Media,
                    _ => Kind::Other,
                };
                meters.push(Meter { pid, m, vol, kind });
            }
        }
        Self { meters, known: !media.is_empty() }
    }

    /// Medya uygulamasının ses oturumları: süreç ve o anki tepe. Uygulama
    /// tanınmadıysa boştur (o zaman "medya" yalnızca tahmindir).
    pub fn media(&self) -> Vec<(u32, f32)> {
        let all = self.meters.iter().filter(|s| self.known && s.kind == Kind::Media);
        all.map(|s| (s.pid, unsafe { s.m.GetPeakValue().unwrap_or(0.0) })).collect()
    }

    pub fn read(&self) -> Levels {
        let mut mix = 0.0f32;
        let mut rest = Vec::with_capacity(self.meters.len());
        let mut l = Levels { media: 0.0, other: 0.0, volume: 1.0 };
        for s in &self.meters {
            let p = unsafe { s.m.GetPeakValue().unwrap_or(0.0) };
            match s.kind {
                Kind::Media if p > l.media => {
                    l.media = p;
                    l.volume = unsafe { s.vol.GetMasterVolume().unwrap_or(1.0) };
                }
                Kind::Media => {}
                Kind::Other => rest.push(p),
                Kind::Own => mix = mix.max(p),
            }
        }
        l.other = super::mix::other(l.media, mix, &rest);
        l
    }
}
