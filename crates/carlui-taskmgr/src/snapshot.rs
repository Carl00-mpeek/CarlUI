//! Geliştirme aracı: `CARLUI_SNAPSHOT=<klasör>` ile açılınca pencere
//! göstermeden her sekmeyi ekran dışı bir bit eşleme çizer, `.bmp` olarak
//! kaydeder ve çıkar. Ekran kilitliyken ya da uzaktan da arayüzü görmeye yarar
//! (ekran yakalama orada boş pencere verir).

use crate::{Act, App, Tab};
use std::path::Path;
use windows::{
    core::*,
    Win32::Graphics::{
        Direct2D::{Common::*, *},
        Dxgi::Common::*,
        Imaging::*,
    },
    Win32::System::Com::*,
};

const W: u32 = 1180;
const H: u32 = 760;

pub fn run(app: &mut App, dir: &Path) -> Result<()> {
    // Grafikler dolsun diye birkaç gerçek ölçüm.
    for _ in 0..8 {
        std::thread::sleep(std::time::Duration::from_millis(1000));
        app.sampler.tick();
        app.procs.tick();
    }
    let _ = std::fs::create_dir_all(dir);
    let mut shots: Vec<(&str, Act)> = vec![("cpu", Act::Tab(Tab::Cpu)), ("ram", Act::Tab(Tab::Ram)), ("net", Act::Tab(Tab::Net)), ("gpu", Act::Tab(Tab::Gpu)), ("processes", Act::Tab(Tab::Processes))];
    if !app.sampler.disks.is_empty() {
        shots.insert(2, ("disk", Act::Tab(Tab::Disk)));
    }
    for (name, act) in shots {
        app.act(act);
        save(app, &dir.join(format!("tm-{name}.bmp")))?;
    }
    Ok(())
}

fn save(app: &mut App, path: &Path) -> Result<()> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bmp = wic.CreateBitmap(W, H, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
        let props = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        let rt = app.factory.CreateWicBitmapRenderTarget(&bmp, &props)?;
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let mut hits = Vec::new();
        rt.BeginDraw();
        // Akrilik camın yerine koyu mor bir zemin.
        rt.Clear(Some(&D2D1_COLOR_F { r: 0.17, g: 0.13, b: 0.27, a: 1.0 }));
        app.scene(&rt, &mut hits, W as f32, H as f32);
        rt.EndDraw(None, None)?;
        let lock = bmp.Lock(&WICRect { X: 0, Y: 0, Width: W as i32, Height: H as i32 }, WICBitmapLockRead.0 as u32)?;
        let stride = lock.GetStride()? as usize;
        let mut size = 0u32;
        let mut ptr = std::ptr::null_mut();
        lock.GetDataPointer(&mut size, &mut ptr)?;
        let data = std::slice::from_raw_parts(ptr, size as usize);
        // 32 bit BMP: başlık + satırlar alttan üste.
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
        for y in (0..H as usize).rev() {
            out.extend_from_slice(&data[y * stride..y * stride + row]);
        }
        std::fs::write(path, out).map_err(|e| Error::new(E_FAIL, e.to_string()))?;
    }
    Ok(())
}

use windows::Win32::Foundation::E_FAIL;
