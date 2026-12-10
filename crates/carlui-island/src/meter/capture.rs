//! Bu modül "çalan sesi nasıl dinleriz?" sorununu çözüyor: tek bir uygulamanın
//! ya da varsayılan çıkış aygıtının sesi WASAPI geri döngüsüyle (loopback)
//! yakalanır, paketler mono kayan noktaya çevrilip verilir. Ses çalmıyorsa Windows paket göndermez.

use windows::{
    core::*,
    Win32::{
        Media::Audio::*,
        System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL},
    },
};

enum Sample {
    F32,
    I16,
    I32,
}

pub struct Capture {
    client: IAudioClient,
    cap: IAudioCaptureClient,
    ch: usize,
    kind: Sample,
    pub rate: u32,
}

/// Varsayılan çıkış aygıtının kimliği.
pub fn default_id() -> Option<String> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let p = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?.GetId().ok()?;
        let id = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        Some(id)
    }
}

impl Capture {
    /// Yalnızca `pid` sürecinin (ve alt süreçlerinin) sesi.
    pub fn app(pid: u32) -> Result<Self> {
        const RATE: u32 = 48_000;
        const CH: u16 = 2;
        let frame = CH * 4;
        // Sanal aygıtın kendi biçimi yoktur; istenen biçimi biz söyleriz (3 = kayan nokta).
        let wf = WAVEFORMATEX { wFormatTag: 3, nChannels: CH, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * frame as u32, nBlockAlign: frame, wBitsPerSample: 32, cbSize: 0 };
        let client = super::app_client::open(pid)?;
        unsafe {
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, 2_000_000, 0, &wf, None)?;
        }
        Self::begin(client, CH as usize, Sample::F32, RATE)
    }

    fn begin(client: IAudioClient, ch: usize, kind: Sample, rate: u32) -> Result<Self> {
        unsafe {
            let cap: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            Ok(Self { client, cap, ch, kind, rate })
        }
    }

    /// Hoparlöre giden karışık ses.
    pub fn mix() -> Result<Self> {
        unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
            let wf = client.GetMixFormat()?;
            let f = &*wf;
            let (ch, rate, bits) = (f.nChannels as usize, f.nSamplesPerSec, f.wBitsPerSample);
            // WAVEFORMATEXTENSIBLE: alt biçimin ilk alanı 1 = PCM, 3 = kayan nokta.
            let tag = if f.wFormatTag == 0xFFFE { (*(wf as *const WAVEFORMATEXTENSIBLE)).SubFormat.data1 as u16 } else { f.wFormatTag };
            let kind = match (tag, bits) {
                (3, 32) => Some(Sample::F32),
                (1, 16) => Some(Sample::I16),
                (1, 32) => Some(Sample::I32),
                _ => None,
            };
            let r = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, wf, None);
            CoTaskMemFree(Some(wf as _));
            r?;
            let Some(kind) = kind.filter(|_| ch > 0) else {
                return Err(Error::new(windows::Win32::Foundation::E_FAIL, "desteklenmeyen ses biçimi"));
            };
            Self::begin(client, ch, kind, rate)
        }
    }

    /// Bekleyen tüm paketleri okur, her kare için kanalların ortalamasını `f`'e verir.
    pub fn read(&mut self, mut f: impl FnMut(f32)) -> Result<()> {
        unsafe {
            while self.cap.GetNextPacketSize()? > 0 {
                let mut data = std::ptr::null_mut();
                let (mut frames, mut flags) = (0u32, 0u32);
                self.cap.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
                let k = 1.0 / self.ch as f32;
                for i in 0..frames as usize {
                    let mut sum = 0.0;
                    if !silent {
                        for c in 0..self.ch {
                            let j = i * self.ch + c;
                            sum += match self.kind {
                                Sample::F32 => *(data as *const f32).add(j),
                                Sample::I16 => *(data as *const i16).add(j) as f32 / 32768.0,
                                Sample::I32 => *(data as *const i32).add(j) as f32 / 2147483648.0,
                            };
                        }
                    }
                    f(sum * k);
                }
                self.cap.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}
