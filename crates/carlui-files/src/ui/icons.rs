//! Satır simgeleri. Çoğu dosyanın simgesi yalnızca uzantısına bağlıdır:
//! uzantı başına bir kez, diske gitmeden (`SHGFI_USEFILEATTRIBUTES`) okunur.
//! Kendine özgü simgesi olan türler (exe, ico, lnk) yalnızca yerel diskteyse
//! dosyanın kendisinden okunur. Her karede en çok birkaç simge okunur;
//! bitmap'ler çizim hedefine bağlı olduğundan hedef değişince önbellek boşalır.

use crate::fsx::Entry;
use std::collections::HashMap;
use windows::{
    core::*,
    Win32::{
        Graphics::{Direct2D::*, Imaging::*},
        Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_FLAGS_AND_ATTRIBUTES},
        System::Com::*,
        UI::{Shell::*, WindowsAndMessaging::DestroyIcon},
    },
};

pub struct Icons {
    wic: IWICImagingFactory,
    cache: HashMap<String, Option<ID2D1Bitmap>>,
    drives: HashMap<char, u32>,
    budget: u32,
    pub missed: bool,
    rt: usize,
}

fn own_icon(ext: &str) -> bool {
    matches!(ext, "exe" | "ico" | "lnk" | "url" | "cur" | "scr" | "msc")
}

impl Icons {
    pub fn new() -> Result<Self> {
        Ok(Self { wic: unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? }, cache: HashMap::new(), drives: HashMap::new(), budget: 0, missed: false, rt: 0 })
    }

    pub fn frame(&mut self, rt: &ID2D1RenderTarget, n: u32) {
        let raw = rt.as_raw() as usize;
        if raw != self.rt {
            self.rt = raw;
            self.cache.clear();
        }
        self.budget = n;
        self.missed = false;
    }

    fn drive_type(&mut self, path: &str) -> u32 {
        let Some(letter) = path.chars().next().filter(|c| c.is_ascii_alphabetic() && path[1..].starts_with(":\\")) else { return 0 };
        let l = letter.to_ascii_uppercase();
        *self.drives.entry(l).or_insert_with(|| unsafe { windows::Win32::Storage::FileSystem::GetDriveTypeW(&HSTRING::from(format!("{l}:\\"))) })
    }

    /// Diskte olmayan (arşiv içi) öğeler için `real` false verilir.
    pub fn get(&mut self, rt: &ID2D1RenderTarget, e: &Entry, real: bool) -> Option<ID2D1Bitmap> {
        let full = e.path.to_string_lossy();
        let ext = e.ext();
        // Sürücü kökü ya da kendine özgü simgeli dosya: tam yolla.
        let root = e.drive != 0;
        let by_path = real && (root || (own_icon(&ext) && self.drive_type(&full) == 3));
        let key = if by_path {
            full.to_lowercase()
        } else if e.dir {
            "<dir>".into()
        } else {
            format!(".{ext}")
        };
        if let Some(b) = self.cache.get(&key) {
            return b.clone();
        }
        if self.budget == 0 {
            self.missed = true;
            return None;
        }
        self.budget -= 1;
        let bmp = unsafe {
            let mut sfi = SHFILEINFOW::default();
            let (name, attr, flags) = if by_path {
                (HSTRING::from(full.as_ref()), FILE_FLAGS_AND_ATTRIBUTES(0), SHGFI_ICON | SHGFI_LARGEICON)
            } else if e.dir {
                (HSTRING::from("klasor"), FILE_ATTRIBUTE_DIRECTORY, SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES)
            } else {
                (HSTRING::from(format!("dosya.{ext}")), FILE_ATTRIBUTE_NORMAL, SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES)
            };
            let ok = SHGetFileInfoW(&name, attr, Some(&mut sfi), std::mem::size_of::<SHFILEINFOW>() as u32, flags) != 0 && !sfi.hIcon.is_invalid();
            if ok {
                let b = carlui_ui::icons::hicon_bitmap(&self.wic, sfi.hIcon).ok().and_then(|c| rt.CreateBitmapFromWicBitmap(&c, None).ok());
                let _ = DestroyIcon(sfi.hIcon);
                b
            } else {
                None
            }
        };
        self.cache.insert(key, bmp.clone());
        bmp
    }
}
