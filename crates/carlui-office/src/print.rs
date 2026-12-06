//! Bu modül "belgeyi kâğıda ya da PDF'ye dökmek" sorununu çözüyor. Görünüm
//! sayfalarını sırayla çizer; her sayfa Direct2D komut listesine (vektör: yazı
//! yazı olarak kalır) kaydedilip Windows'un yazdırma yoluna verilir. PDF için
//! yazıcı penceresi açılmaz: çıktı "Microsoft Print to PDF"ten belleğe alınır,
//! dosya ancak tamamı gelince yazılır.

mod queue;

use crate::app::{Act, View};
use carlui_core::t;
use carlui_ui::paint::{Fonts, Painter, R};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use windows::{
    core::{Interface, HSTRING, PCWSTR},
    Foundation::Numerics::Matrix3x2,
    Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL, HMODULE, HWND},
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::*,
            Direct3D11::*,
            Dxgi::IDXGIDevice,
            Gdi::*,
            Imaging::*,
            Printing::{PrintTicket::*, *},
        },
        Storage::Xps::Printing::*,
        System::{Com::StructuredStorage::CreateStreamOnHGlobal, Com::*, Memory::*},
        UI::{Controls::Dialogs::*, Shell::SHCreateMemStream},
    },
};

const PDF_PRINTER: &str = "Microsoft Print to PDF";
const PDF_TRIES: usize = 4;
/// Kuyruktan çıkan işin kalan verisi için tanınan süre.
const GONE: Duration = Duration::from_secs(2);

/// 96 dpi'de A4 (slayt gibi özel boyut tutmayan yerler için de başvuru).
pub const A4: (f32, f32) = (793.7, 1122.5);

fn device() -> windows::core::Result<(ID2D1Device, ID2D1DeviceContext)> {
    unsafe {
        let mut dev = None;
        let mut last = Ok(());
        for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
            last = D3D11CreateDevice(None, driver, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, None);
            if last.is_ok() {
                break;
            }
        }
        last?;
        let d3d: ID3D11Device = dev.ok_or_else(windows::core::Error::from_win32)?;
        let dxgi: IDXGIDevice = d3d.cast()?;
        let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let d2d = factory.CreateDevice(&dxgi)?;
        let dc = d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        Ok((d2d, dc))
    }
}

fn stream(text: &str) -> windows::core::Result<IStream> {
    unsafe {
        let s = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
        s.Write(text.as_ptr() as _, text.len() as u32, None).ok()?;
        s.Seek(0, STREAM_SEEK_SET, None)?;
        Ok(s)
    }
}

/// Sayfanın boyutunu (mikron) söyleyen yazdırma bileti.
fn size_ticket(w: f32, h: f32) -> String {
    let um = |v: f32| (v / 96.0 * 25400.0).round() as i64;
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><psf:PrintTicket xmlns:psf=\"http://schemas.microsoft.com/windows/2003/08/printing/printschemaframework\" xmlns:psk=\"http://schemas.microsoft.com/windows/2003/08/printing/printschemakeywords\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" version=\"1\"><psf:Feature name=\"psk:PageMediaSize\"><psf:Option name=\"psk:CustomMediaSize\"><psf:ScoredProperty name=\"psk:MediaSizeWidth\"><psf:Value xsi:type=\"xsd:integer\">{}</psf:Value></psf:ScoredProperty><psf:ScoredProperty name=\"psk:MediaSizeHeight\"><psf:Value xsi:type=\"xsd:integer\">{}</psf:Value></psf:ScoredProperty></psf:Option></psf:Feature><psf:Feature name=\"psk:PageOrientation\"><psf:Option name=\"psk:Portrait\"/></psf:Feature></psf:PrintTicket>",
        um(w),
        um(h)
    )
}

/// Yazdırılacak kâğıt: belirtilmezse her sayfa kendi boyutunda çıkar.
#[derive(Clone, Copy, Debug)]
struct Paper {
    size: (f32, f32),
    /// Yazıcının basabildiği alan.
    inner: R,
}

/// Sayfayı kâğıda oturtan dönüşüm: yönü uymuyorsa çevirir, büyükse küçültür.
fn fit(page: (f32, f32), paper: &Paper) -> Matrix3x2 {
    let (pw, ph) = paper.size;
    let turn = (page.0 > page.1) != (pw > ph) && (page.0 - page.1).abs() > 1.0;
    let (w, h) = if turn { (page.1, page.0) } else { page };
    // Aynı boyuttaysa kenar boşluğu zaten sayfanın içinde: ölçeklemeden bas.
    let same = (w - pw).abs() < 4.0 && (h - ph).abs() < 4.0;
    let area = if same { R::new(0.0, 0.0, pw, ph) } else { paper.inner };
    let k = if same { 1.0 } else { (area.w / w).min(area.h / h) };
    let (x, y) = (area.x + (area.w - w * k) / 2.0, area.y + (area.h - h * k) / 2.0);
    if turn {
        // (px, py) → (x + (w − py)·k, y + px·k): saat yönünde çeyrek dönüş.
        Matrix3x2 { M11: 0.0, M12: k, M21: -k, M22: 0.0, M31: x + w * k, M32: y }
    } else {
        Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: x, M32: y }
    }
}

fn run(view: &mut dyn View, printer: &str, title: &str, out: Option<&IStream>, ticket: Option<&IStream>, paper: Option<Paper>, want: Option<(usize, usize)>) -> Result<usize, String> {
    view.reset_device();
    let r = carlui_ui::tone::night(false, || pages(view, printer, title, out, ticket, paper, want));
    view.reset_device();
    r
}

fn pages(view: &mut dyn View, printer: &str, title: &str, out: Option<&IStream>, ticket: Option<&IStream>, paper: Option<Paper>, want: Option<(usize, usize)>) -> Result<usize, String> {
    let e = |e: windows::core::Error| e.message();
    let (d2d, dc) = device().map_err(e)?;
    let rt: ID2D1RenderTarget = dc.cast().map_err(e)?;
    let sizes = view.print_pages(&rt)?;
    let (lo, hi) = want.unwrap_or((0, usize::MAX));
    let list: Vec<usize> = (0..sizes.len()).filter(|i| (lo..=hi).contains(i)).collect();
    if list.is_empty() {
        return Err(t!("Yazdırılacak bir şey yok.", "There is nothing to print.").into());
    }
    let fonts = Fonts::new().map_err(e)?;
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(e)?;
        let f: IPrintDocumentPackageTargetFactory = CoCreateInstance(&PrintDocumentPackageTargetFactory, None, CLSCTX_INPROC_SERVER).map_err(e)?;
        let target = f.CreateDocumentPackageTargetForPrintJob(&HSTRING::from(printer), &HSTRING::from(title), out, ticket).map_err(e)?;
        let props = D2D1_PRINT_CONTROL_PROPERTIES { fontSubset: D2D1_PRINT_FONT_SUBSET_MODE_DEFAULT, rasterDPI: 300.0, colorSpace: D2D1_COLOR_SPACE_SRGB };
        let ctl = d2d.CreatePrintControl(&wic, &target, Some(&props)).map_err(e)?;
        for &i in &list {
            let size = sizes[i];
            let cmds = dc.CreateCommandList().map_err(e)?;
            dc.SetTarget(&cmds);
            dc.BeginDraw();
            dc.SetTransform(&paper.as_ref().map_or_else(Matrix3x2::identity, |p| fit(size, p)));
            dc.PushAxisAlignedClip(&R::new(0.0, 0.0, size.0, size.1).d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
            let mut hits: Vec<(R, Act)> = Vec::new();
            let mut p = Painter { rt: &rt, fonts: &fonts, mouse: (-1.0, -1.0), hits: &mut hits, accent: 0x1E7B48 };
            view.print_page(&mut p, i);
            dc.PopAxisAlignedClip();
            dc.EndDraw(None, None).map_err(e)?;
            dc.SetTarget(None);
            cmds.Close().map_err(e)?;
            let sheet = paper.map_or(size, |p| p.size);
            let page_ticket = if paper.is_none() { Some(stream(&size_ticket(size.0, size.1)).map_err(e)?) } else { None };
            ctl.AddPage(&cmds, D2D_SIZE_F { width: sheet.0, height: sheet.1 }, page_ticket.as_ref(), None, None).map_err(e)?;
        }
        ctl.Close().map_err(e)?;
    }
    Ok(list.len())
}

fn read_all(s: &IStream) -> Vec<u8> {
    unsafe {
        let mut st = STATSTG::default();
        if s.Stat(&mut st, STATFLAG_NONAME).is_err() {
            return Vec::new();
        }
        let mut v = vec![0u8; st.cbSize as usize];
        let mut n = 0u32;
        // Yazan iş parçacığının konumunu bozmamak için kopya imleç.
        let Ok(c) = s.Clone() else { return Vec::new() };
        let _ = c.Seek(0, STREAM_SEEK_SET, None);
        let _ = c.Read(v.as_mut_ptr() as _, v.len() as u32, Some(&mut n));
        v.truncate(n as usize);
        v
    }
}

/// PDF'nin tamamı yazıldı mı: sonunda `%%EOF` var.
fn whole(b: &[u8]) -> bool {
    b.starts_with(b"%PDF") && b[b.len().saturating_sub(32)..].windows(5).any(|w| w == b"%%EOF")
}

/// Görünümü PDF baytlarına çevirir.
pub fn to_pdf(view: &mut dyn View, title: &str) -> Result<Vec<u8>, String> {
    if !has_printer(PDF_PRINTER) {
        return Err(t!("\"Microsoft Print to PDF\" yazıcısı kurulu değil. Windows özelliklerinden açabilirsiniz.", "The \"Microsoft Print to PDF\" printer isn't installed. You can turn it on in Windows Features.").into());
    }
    // Windows'un PDF süzgeci yeni kalkarken aynı anda gelen işleri düşürebiliyor
    // (DWRITE_E_ALREADYREGISTERED): işler sırayla gider, düşen yeniden gönderilir.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    for _ in 0..PDF_TRIES {
        if let Some(b) = try_pdf(view, title)? {
            return Ok(b);
        }
    }
    Err(t!("Windows PDF yazıcısı yanıt vermedi.", "The Windows PDF printer didn't respond.").into())
}

/// Tek deneme. Windows işi düşürdüyse None.
fn try_pdf(view: &mut dyn View, title: &str) -> Result<Option<Vec<u8>>, String> {
    // Yazıcı başka iş parçacığından yazarken biz okuruz: bu akış iş parçacığı güvenlidir.
    let out = unsafe { SHCreateMemStream(None) }.ok_or_else(|| windows::core::Error::from_win32().message())?;
    run(view, PDF_PRINTER, title, Some(&out), None, None, None)?;
    // Yazıcı işi arka planda biter; sonu gelene dek bekle.
    let (mut last, mut len) = (Instant::now(), 0);
    // İşin kuyrukta son görüldüğü an.
    let mut seen = Instant::now();
    loop {
        let b = read_all(&out);
        if whole(&b) {
            return Ok(Some(b));
        }
        if b.len() != len {
            (last, len) = (Instant::now(), b.len());
        }
        // Kuyruk okunamıyorsa iş sürüyor sayılır; o zaman yalnız üstteki süre geçerli.
        if !queue::empty(PDF_PRINTER) {
            seen = Instant::now();
        }
        if last.elapsed() > Duration::from_secs(60) {
            return Err(t!("Windows PDF yazıcısı yanıt vermedi.", "The Windows PDF printer didn't respond.").into());
        }
        if seen.elapsed() > GONE && last.elapsed() > GONE {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

pub fn has_printer(name: &str) -> bool {
    unsafe {
        let mut h = HANDLE::default();
        let ok = OpenPrinterW(&HSTRING::from(name), &mut h, None).is_ok();
        if ok {
            let _ = ClosePrinter(h);
        }
        ok
    }
}

/// Yazdır penceresini açar ve seçilen yazıcıya basar. Vazgeçildiyse None.
pub fn dialog(owner: HWND, view: &mut dyn View, title: &str) -> Result<Option<usize>, String> {
    // Sayfa sayısı pencerede sınır olarak gösterilir, yön ilk sayfaya göredir.
    let sizes = {
        let (_, dc) = device().map_err(|e| e.message())?;
        let rt: ID2D1RenderTarget = dc.cast().map_err(|e| e.message())?;
        view.reset_device();
        let s = view.print_pages(&rt);
        view.reset_device();
        s?
    };
    let Some(first) = sizes.first().copied() else { return Err(t!("Yazdırılacak bir şey yok.", "There is nothing to print.").into()) };
    unsafe {
        let mut d = PRINTDLGW { lStructSize: std::mem::size_of::<PRINTDLGW>() as u32, Flags: PD_RETURNDEFAULT, ..Default::default() };
        // Önce varsayılan yazıcının ayarı alınır, yönü belgeye göre çevrilir.
        let have = PrintDlgW(&mut d).as_bool();
        if have {
            set_orientation(d.hDevMode, first.0 > first.1);
        }
        d.hwndOwner = owner;
        d.Flags = PD_ALLPAGES | PD_NOSELECTION | PD_USEDEVMODECOPIESANDCOLLATE;
        d.nMinPage = 1;
        d.nMaxPage = sizes.len().min(u16::MAX as usize) as u16;
        d.nFromPage = 1;
        d.nToPage = d.nMaxPage;
        let ok = PrintDlgW(&mut d).as_bool();
        let r = if ok { chosen(&d, view, title) } else { Ok(None) };
        for h in [d.hDevMode, d.hDevNames] {
            if !h.is_invalid() {
                let _ = GlobalFree(h);
            }
        }
        r
    }
}

unsafe fn set_orientation(h: HGLOBAL, landscape: bool) {
    if h.is_invalid() {
        return;
    }
    let m = GlobalLock(h) as *mut DEVMODEW;
    if !m.is_null() {
        (*m).dmFields |= DM_ORIENTATION;
        (*m).Anonymous1.Anonymous1.dmOrientation = if landscape { 2 } else { 1 };
        let _ = GlobalUnlock(h);
    }
}

unsafe fn chosen(d: &PRINTDLGW, view: &mut dyn View, title: &str) -> Result<Option<usize>, String> {
    let e = |e: windows::core::Error| e.message();
    let names = GlobalLock(d.hDevNames) as *const u16;
    if names.is_null() {
        return Err(t!("Yazıcı seçilemedi.", "Couldn't select the printer.").into());
    }
    let name = PCWSTR(names.add((*(names as *const DEVNAMES)).wDeviceOffset as usize)).to_string().unwrap_or_default();
    let _ = GlobalUnlock(d.hDevNames);
    let mode = GlobalLock(d.hDevMode) as *const DEVMODEW;
    let r = (|| {
        let paper = paper_of(&name, mode)?;
        let ticket = if mode.is_null() { None } else { mode_ticket(&name, mode).map_err(e)? };
        let want = d.Flags.contains(PD_PAGENUMS).then(|| (d.nFromPage.max(1) as usize - 1, d.nToPage.max(1) as usize - 1));
        run(view, &name, title, None, ticket.as_ref(), Some(paper), want).map(Some)
    })();
    if !mode.is_null() {
        let _ = GlobalUnlock(d.hDevMode);
    }
    r
}

/// Seçilen ayarla kâğıdın ve basılabilir alanın boyutu.
unsafe fn paper_of(name: &str, mode: *const DEVMODEW) -> Result<Paper, String> {
    let dc = CreateICW(None, &HSTRING::from(name), None, (!mode.is_null()).then_some(mode));
    if dc.is_invalid() {
        return Err(t!("Yazıcıya ulaşılamadı.", "Couldn't reach the printer.").into());
    }
    let (dx, dy) = (GetDeviceCaps(dc, LOGPIXELSX).max(1) as f32 / 96.0, GetDeviceCaps(dc, LOGPIXELSY).max(1) as f32 / 96.0);
    let cx = |i| GetDeviceCaps(dc, i) as f32 / dx;
    let cy = |i| GetDeviceCaps(dc, i) as f32 / dy;
    let paper = Paper { size: (cx(PHYSICALWIDTH), cy(PHYSICALHEIGHT)), inner: R::new(cx(PHYSICALOFFSETX), cy(PHYSICALOFFSETY), cx(HORZRES), cy(VERTRES)) };
    let _ = DeleteDC(dc);
    if paper.size.0 < 10.0 || paper.size.1 < 10.0 || paper.inner.w < 10.0 || paper.inner.h < 10.0 {
        return Ok(Paper { size: A4, inner: R::new(24.0, 24.0, A4.0 - 48.0, A4.1 - 48.0) });
    }
    Ok(paper)
}

unsafe fn mode_ticket(name: &str, mode: *const DEVMODEW) -> windows::core::Result<Option<IStream>> {
    let prov = PTOpenProvider(&HSTRING::from(name), 1)?;
    let s = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
    let size = (*mode).dmSize as u32 + (*mode).dmDriverExtra as u32;
    let r = PTConvertDevModeToPrintTicket(prov, size, mode as _, kPTJobScope, &s);
    let _ = PTCloseProvider(prov);
    r?;
    s.Seek(0, STREAM_SEEK_SET, None)?;
    Ok(Some(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{doc, pdf};

    /// Windows'un PDF yazıcısı CI'da olmayabilir: yoksa sınama atlanır.
    #[test]
    fn documents_become_pdfs_with_their_own_page_size() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        if !has_printer(PDF_PRINTER) {
            return;
        }
        let mut d = doc::Document::blank();
        (d.page.w, d.page.h) = (720.0, 405.0);
        let b = to_pdf(&mut doc::view::DocView::new(d), "sınama").unwrap();
        let s = pdf::sizes(&b).unwrap();
        assert_eq!(s.len(), 1);
        assert!((s[0].0 - 960.0).abs() < 2.0 && (s[0].1 - 540.0).abs() < 2.0, "{s:?}");
    }

    #[test]
    fn landscape_pages_turn_to_fit_portrait_paper() {
        let paper = Paper { size: A4, inner: R::new(20.0, 20.0, A4.0 - 40.0, A4.1 - 40.0) };
        let m = fit((A4.1, A4.0), &paper);
        let at = |x: f32, y: f32| (x * m.M11 + y * m.M21 + m.M31, x * m.M12 + y * m.M22 + m.M32);
        assert_eq!(at(0.0, 0.0), (A4.0, 0.0));
        assert!(at(A4.1, A4.0).0.abs() < 0.01 && (at(A4.1, A4.0).1 - A4.1).abs() < 0.01);
        let m = fit((A4.0 * 2.0, A4.1 * 2.0), &paper);
        assert!(m.M11 < 0.5 && m.M11 > 0.45 && m.M12 == 0.0);
    }
}
