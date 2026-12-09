//! Bu modül "fotoğrafların arasındaki videolar da aynı pencerede oynasın"
//! sorununu çözüyor. Windows'un kendi Media Foundation oynatıcısı (Media
//! Engine) kullanılır: Fotoğraflar ve Filmler'in açabildiği her biçim (MP4,
//! MOV, MKV, WebM, AVI, WMV…) donanım çözmesiyle ve sesiyle oynar.
//!
//! Motor "kare sunucusu" kipinde çalışır: kendi penceresi yoktur, her yeni
//! kareyi bizim D3D11 dokumuza bırakır. Kare CPU'ya kopyalanıp Direct2D
//! bitmap'ine yazılır; böylece video da resimler gibi yakınlaştırılır,
//! kaydırılır ve döndürülür.

use std::sync::{
    atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering},
    Arc, Once,
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::*,
            Direct3D11::*,
            Dxgi::Common::*,
        },
        Media::MediaFoundation::*,
        System::Com::*,
        UI::WindowsAndMessaging::PostMessageW,
    },
};

#[derive(Default)]
struct Flags {
    error: AtomicBool,
    code: AtomicU32,
    ended: AtomicBool,
}

#[implement(IMFMediaEngineNotify)]
struct Notify {
    flags: Arc<Flags>,
    hwnd: Arc<AtomicIsize>,
}

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, event: u32, _p1: usize, p2: u32) -> Result<()> {
        match event as i32 {
            x if x == MF_MEDIA_ENGINE_EVENT_ERROR.0 => {
                carlui_core::warn!("photos: video hatası {:#x}", p2);
                self.flags.code.store(p2, Ordering::Relaxed);
                self.flags.error.store(true, Ordering::Relaxed);
            }
            x if x == MF_MEDIA_ENGINE_EVENT_ENDED.0 => self.flags.ended.store(true, Ordering::Relaxed),
            _ => {}
        }
        let h = self.hwnd.load(Ordering::Relaxed);
        if h != 0 {
            unsafe {
                let _ = PostMessageW(HWND(h as _), carlui_ui::view::WM_APP_TICK, WPARAM(0), LPARAM(0));
            }
        }
        Ok(())
    }
}

/// Bir videonun oynatıcısı. Düşürülünce motor kapatılır (dosya kilidi kalkar).
pub struct Video {
    engine: IMFMediaEngine,
    flags: Arc<Flags>,
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    /// (çizim dokusu, CPU kopya dokusu, genişlik, yükseklik)
    tex: Option<(ID3D11Texture2D, ID3D11Texture2D, u32, u32)>,
    last_pts: i64,
    buf: Vec<u8>,
}

fn startup() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
            carlui_core::warn!("photos: MFStartup {e}");
        }
    });
}

fn device() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let flags = D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_9_3];
    for kind in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        let (mut dev, mut ctx) = (None, None);
        let r = unsafe { D3D11CreateDevice(None, kind, HMODULE::default(), flags, Some(&levels), D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx)) };
        if r.is_ok() {
            if let (Some(d), Some(c)) = (dev, ctx) {
                return Ok((d, c));
            }
        }
    }
    Err(Error::from(E_FAIL))
}

impl Video {
    pub fn open(path: &std::path::Path, hwnd: Arc<AtomicIsize>, volume: f64, muted: bool) -> Result<Self> {
        startup();
        unsafe {
            let (dev, ctx) = device()?;
            // Media Foundation aygıtı başka iş parçacıklarından da kullanır.
            if let Ok(mt) = dev.cast::<ID3D11Multithread>() {
                let _ = mt.SetMultithreadProtected(true);
            }
            let mut token = 0u32;
            let mut mgr: Option<IMFDXGIDeviceManager> = None;
            MFCreateDXGIDeviceManager(&mut token, &mut mgr)?;
            let mgr = mgr.ok_or_else(|| Error::from(E_FAIL))?;
            mgr.ResetDevice(&dev, token)?;

            let flags: Arc<Flags> = Arc::default();
            let notify: IMFMediaEngineNotify = Notify { flags: flags.clone(), hwnd }.into();
            let mut attr: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attr, 3)?;
            let attr = attr.ok_or_else(|| Error::from(E_FAIL))?;
            attr.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
            attr.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &mgr)?;
            attr.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
            let fac: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
            let engine = fac.CreateInstance(0, &attr)?;
            let _ = engine.SetVolume(volume);
            let _ = engine.SetMuted(muted);
            engine.SetAutoPlay(true)?;
            engine.SetSource(&BSTR::from(path.as_os_str().to_string_lossy().as_ref()))?;
            Ok(Self { engine, flags, dev, ctx, tex: None, last_pts: -1, buf: Vec::new() })
        }
    }

    /// Videonun asıl boyutu (henüz bilinmiyorsa None).
    pub fn size(&self) -> Option<(u32, u32)> {
        let (mut w, mut h) = (0, 0);
        unsafe { self.engine.GetNativeVideoSize(Some(&mut w), Some(&mut h)) }.ok()?;
        (w > 0 && h > 0).then_some((w, h))
    }

    pub fn failed(&self) -> bool {
        self.flags.error.load(Ordering::Relaxed)
    }

    /// Hata, bilgisayarda ses çıkışı olmamasından mı (hoparlör ya da ses kartı yok)?
    pub fn no_audio(&self) -> bool {
        let c = self.flags.code.load(Ordering::Relaxed) as i32;
        [MF_E_CANNOT_CREATE_SINK, MF_E_NO_AUDIO_PLAYBACK_DEVICE, MF_E_AUDIO_PLAYBACK_DEVICE_INVALIDATED].iter().any(|e| e.0 == c)
    }

    pub fn playing(&self) -> bool {
        unsafe { !self.engine.IsPaused().as_bool() && !self.engine.IsEnded().as_bool() }
    }

    pub fn ended(&self) -> bool {
        unsafe { self.engine.IsEnded().as_bool() }
    }

    pub fn toggle(&self) {
        unsafe {
            let _ = if self.playing() { self.engine.Pause() } else { self.engine.Play() };
        }
    }

    pub fn time(&self) -> f64 {
        unsafe { self.engine.GetCurrentTime() }
    }

    pub fn duration(&self) -> f64 {
        let d = unsafe { self.engine.GetDuration() };
        if d.is_finite() && d > 0.0 {
            d
        } else {
            0.0
        }
    }

    pub fn seek(&self, t: f64) {
        let d = self.duration();
        let t = if d > 0.0 { t.clamp(0.0, d) } else { t.max(0.0) };
        unsafe {
            // Sürüklerken en yakın anahtar kareye (hızlı), bırakınca tam yere.
            let _ = self.engine.SetCurrentTime(t);
        }
        self.flags.ended.store(false, Ordering::Relaxed);
    }

    pub fn set_volume(&self, v: f64) {
        unsafe {
            let _ = self.engine.SetVolume(v.clamp(0.0, 1.0));
        }
    }

    pub fn set_muted(&self, m: bool) {
        unsafe {
            let _ = self.engine.SetMuted(m);
        }
    }

    /// Yeni kare varsa `bmp`'ye yazar (gerekirse bitmap'i yeniden kurar).
    /// Kare değiştiyse true.
    pub fn frame(&mut self, rt: &ID2D1RenderTarget, bmp: &mut Option<ID2D1Bitmap>) -> bool {
        let Some((w, h)) = self.size() else { return false };
        let Ok(pts) = (unsafe { self.engine.OnVideoStreamTick() }) else { return false };
        if pts == self.last_pts && bmp.is_some() {
            return false;
        }
        unsafe {
            if !self.tex.as_ref().is_some_and(|t| t.2 == w && t.3 == h) {
                let mut desc = D3D11_TEXTURE2D_DESC {
                    Width: w,
                    Height: h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                };
                let mut target = None;
                if self.dev.CreateTexture2D(&desc, None, Some(&mut target)).is_err() {
                    return false;
                }
                desc.Usage = D3D11_USAGE_STAGING;
                desc.BindFlags = 0;
                desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                let mut staging = None;
                if self.dev.CreateTexture2D(&desc, None, Some(&mut staging)).is_err() {
                    return false;
                }
                let (Some(t), Some(s)) = (target, staging) else { return false };
                self.tex = Some((t, s, w, h));
                *bmp = None;
            }
            let Some((target, staging, _, _)) = &self.tex else { return false };
            let dst = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
            let border = MFARGB { rgbBlue: 0, rgbGreen: 0, rgbRed: 0, rgbAlpha: 255 };
            if self.engine.TransferVideoFrame(target, None, &dst, Some(&border)).is_err() {
                return false;
            }
            self.last_pts = pts;
            self.ctx.CopyResource(staging, target);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            if self.ctx.Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut m)).is_err() {
                return false;
            }
            let row = w as usize * 4;
            self.buf.resize(row * h as usize, 0);
            let src = m.pData as *const u8;
            for y in 0..h as usize {
                std::ptr::copy_nonoverlapping(src.add(y * m.RowPitch as usize), self.buf.as_mut_ptr().add(y * row), row);
            }
            self.ctx.Unmap(staging, 0);
            if bmp.is_none() {
                let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, dpiX: 96.0, dpiY: 96.0 };
                *bmp = rt.CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &props).ok();
            }
            if let Some(b) = bmp {
                let _ = b.CopyFromMemory(None, self.buf.as_ptr() as _, row as u32);
            }
        }
        true
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        unsafe {
            let _ = self.engine.Shutdown();
        }
    }
}

/// "1:05" ya da "1:02:03".
pub fn clock(t: f64) -> String {
    let s = t.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn clock_formats() {
        assert_eq!(super::clock(-3.0), "0:00");
        assert_eq!(super::clock(65.9), "1:05");
        assert_eq!(super::clock(3723.0), "1:02:03");
        assert_eq!(super::clock(f64::NAN), "0:00");
    }
}
