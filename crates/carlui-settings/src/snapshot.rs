//! Geliştirme aracı: `CARLUI_SNAPSHOT=<klasör>` ile açılınca pencere
//! göstermeden sayfaları ekran dışı bir bit eşlemeye çizer, `set-<sayfa>.bmp`
//! olarak kaydeder ve çıkar (akrilik pencerenin ekran görüntüsü uzak
//! bağlantıda / kilitli ekranda boş geliyor). `CARLUI_SNAPSHOT_PAGES=dock,island`
//! yalnızca o sayfaları çizer; `--jump` verildiyse önce gidilen yer çizilir.

use crate::{pages::Page, Act, App};
use std::path::Path;
use windows::{
    core::*,
    Win32::Foundation::E_FAIL,
    Win32::Graphics::{
        Direct2D::{Common::*, *},
        Dxgi::Common::*,
        Imaging::*,
    },
    Win32::System::Com::*,
};

const W: u32 = 1040;
/// Uzun sayfanın tamamını görmek için CARLUI_SNAPSHOT_HEIGHT ile büyütülür.
fn height() -> u32 {
    std::env::var("CARLUI_SNAPSHOT_HEIGHT").ok().and_then(|v| v.parse().ok()).unwrap_or(900).clamp(600, 4000)
}

pub fn run(app: &mut App, dir: &Path) -> Result<()> {
    let _ = std::fs::create_dir_all(dir);
    app.scale = 1.0;
    let wanted: Option<Vec<Page>> = std::env::var("CARLUI_SNAPSHOT_PAGES").ok().map(|v| v.split(',').filter_map(Page::from_arg).collect());
    if app.jump.is_some() {
        shot(app, &dir.join("set-jump.bmp"))?;
    }
    for pg in Page::ALL {
        if wanted.as_ref().is_some_and(|w| !w.contains(&pg)) {
            continue;
        }
        app.act(Act::Page(pg));
        if pg == Page::Display {
            crate::pages::display::wait(std::time::Duration::from_secs(20));
        }
        shot(app, &dir.join(format!("set-{}.bmp", pg.arg())))?;
    }
    Ok(())
}

fn shot(app: &mut App, path: &Path) -> Result<()> {
    #[allow(non_snake_case)]
    let H = height();
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bmp = wic.CreateBitmap(W, H, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
        let props = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        let rt = app.factory.CreateWicBitmapRenderTarget(&bmp, &props)?;
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        app.snap = Some((rt.cast()?, W, H));
        // İlk çizim dizini çıkarır (ve `--jump`u uygular); ikincisi gerçek kare.
        app.paint()?;
        app.paint()?;
        app.snap = None;
        let lock = bmp.Lock(&WICRect { X: 0, Y: 0, Width: W as i32, Height: H as i32 }, WICBitmapLockRead.0 as u32)?;
        let stride = lock.GetStride()? as usize;
        let mut size = 0u32;
        let mut ptr = std::ptr::null_mut();
        lock.GetDataPointer(&mut size, &mut ptr)?;
        let data = std::slice::from_raw_parts(ptr, size as usize);
        // 32 bit BMP: başlık + satırlar alttan üste; saydam zemin koyu morla doldurulur.
        let row = W as usize * 4;
        let img = row * H as usize;
        let mut out = Vec::with_capacity(54 + img);
        out.extend_from_slice(b"BM");
        out.extend_from_slice(&(54 + img as u32).to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&54u32.to_le_bytes());
        out.extend_from_slice(&40u32.to_le_bytes());
        out.extend_from_slice(&(W as i32).to_le_bytes());
        out.extend_from_slice(&(H as i32).to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&[0; 24]);
        let bg = [0x45u8, 0x22, 0x2B];
        for y in (0..H as usize).rev() {
            for px in data[y * stride..y * stride + row].chunks(4) {
                let a = px[3] as u32;
                for c in 0..3 {
                    out.push((px[c] as u32 + bg[c] as u32 * (255 - a) / 255).min(255) as u8);
                }
                out.push(255);
            }
        }
        std::fs::write(path, out).map_err(|e| Error::new(E_FAIL, e.to_string()))?;
    }
    Ok(())
}
