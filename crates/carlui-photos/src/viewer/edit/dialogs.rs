//! Dosya, renk ve model pencereleri; resim okuma (WIC).

use super::*;

pub(super) fn cursor_pos() -> (i32, i32) {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    (pt.x, pt.y)
}

pub(super) fn wic() -> Option<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok()
}

/// Resmi düz BGRA olarak açar (en uzun kenar en çok 8192).
pub(super) fn load_straight(path: &Path) -> std::result::Result<(u32, u32, Vec<u8>), String> {
    let f = wic().ok_or("WIC")?;
    let px = crate::decode::decode(&f, path, false)?;
    let mut data = px.data;
    ops::unpremultiply(&mut data);
    Ok((px.w, px.h, data))
}

pub(super) fn save_dialog(owner: HWND, def: &Path) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStrExt;
    let mut buf = vec![0u16; 4096];
    let init: Vec<u16> = def.as_os_str().encode_wide().take(4000).collect();
    buf[..init.len()].copy_from_slice(&init);
    let filter: Vec<u16> = "PNG\0*.png\0JPEG\0*.jpg;*.jpeg\0\0".encode_utf16().collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrDefExt: w!("png"),
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_EXPLORER | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if !unsafe { GetSaveFileNameW(&mut ofn) }.as_bool() {
        return None;
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
    let mut p = PathBuf::from(String::from_utf16_lossy(&buf[..n]));
    if ofn.nFilterIndex == 2 && save::Format::of(&p) != save::Format::Jpg {
        p.set_extension("jpg");
    }
    Some(p)
}

pub(super) fn open_image_dialog(owner: HWND) -> Option<PathBuf> {
    let mut buf = vec![0u16; 4096];
    let pats = EXTS.iter().map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";");
    let filter: Vec<u16> = format!("{}\0{pats}\0\0", t!("Resimler", "Images")).encode_utf16().collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_EXPLORER | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if !unsafe { GetOpenFileNameW(&mut ofn) }.as_bool() {
        return None;
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..n])))
}

/// Windows renk seçicisi; 0xRRGGBB.
pub(super) fn choose_color(owner: HWND, cur: u32) -> Option<u32> {
    let swap = |c: u32| (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16 & 0xFF);
    let mut custom = [COLORREF(0xFFFFFF); 16];
    for (i, s) in SWATCHES.iter().enumerate() {
        custom[i] = COLORREF(swap(*s));
    }
    let mut cc = CHOOSECOLORW {
        lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: owner,
        rgbResult: COLORREF(swap(cur)),
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN,
        ..Default::default()
    };
    unsafe { ChooseColorW(&mut cc) }.as_bool().then(|| swap(cc.rgbResult.0))
}

/// Model kurulu değilse ya da lisans onayı gerekiyorsa sorar.
pub(super) fn ask_model(owner: HWND, m: &carlui_ai::catalog::Model, need: u64) -> bool {
    let accepted = carlui_ai::store::accepted(m);
    if accepted && need == 0 {
        return true;
    }
    let info = |s: String| Row::Label(s, Icon::Glyph('\u{E946}', None));
    let size = if need > 0 { format!(" ({})", ai::mb(need)) } else { String::new() };
    let mut rows = Vec::new();
    if !accepted {
        rows.push(Row::Label(t!(format!("{}: yalnızca ticari olmayan kullanım", m.name), format!("{}: non-commercial use only", m.name)), Icon::Glyph('\u{E7BA}', Some(0xFFB454))));
        rows.push(info(t!(format!("Lisans: {}", m.license), format!("License: {}", m.license))));
        rows.push(info(t!("Kişisel kullanım serbest; para kazanılan işlerde kullanılamaz.", "Personal use is fine; it can't be used for paid work.").into()));
    } else {
        rows.push(info(t!(format!("Arka plan silmek için {} modeli gerekli", m.name), format!("Removing backgrounds needs the {} model", m.name))));
        rows.push(info(format!("{} · {}", m.license, m.about())));
    }
    rows.push(info(t!(format!("Resmi kaynağından iner: {}", m.source.trim_start_matches("https://")), format!("Downloaded from its official source: {}", m.source.trim_start_matches("https://")))));
    let go = if accepted { t!(format!("İndir{size}, bir kez"), format!("Download{size}, once")) } else { t!(format!("Lisansı kabul ediyorum, indir{size}"), format!("I accept the license, download{size}")) };
    rows.push(Row::Item { id: 1, text: go, icon: Icon::Glyph('\u{E896}', None) });
    rows.push(Row::Item { id: 2, text: t!("Vazgeç", "Cancel").into(), icon: Icon::Glyph('\u{E711}', None) });
    if glassmenu::run(owner, rows, None, cursor_pos()) != Some(1) {
        return false;
    }
    if !accepted {
        if let Err(e) = carlui_ai::store::accept(m) {
            carlui_core::warn!("photos: lisans onayı yazılamadı: {e}");
        }
    }
    true
}
