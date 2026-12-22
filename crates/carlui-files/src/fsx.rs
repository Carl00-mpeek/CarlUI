//! Disk işleri: klasör okuma, sürücüler, bilinen klasörler ve
//! kopyala / taşı / sil motoru. Buradaki her şey arka plan iş parçacığında
//! çalışır; arayüz yalnızca `Progress` değerlerini okur.

use std::{
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex,
    },
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Storage::FileSystem::*,
        System::{Com::CoTaskMemFree, Time::*},
        UI::Shell::*,
    },
};

const ATTR_HIDDEN: u32 = 0x2;
const ATTR_SYSTEM: u32 = 0x4;
const ATTR_DIR: u32 = 0x10;
pub const ATTR_REPARSE: u32 = 0x400;

#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub name: String,
    /// Diskteki tam yol; arşivde arşiv içindeki yol (`a/b.txt`).
    pub path: PathBuf,
    pub dir: bool,
    pub size: u64,
    /// Değişme zamanı (FILETIME, UTC; 0 = bilinmiyor).
    pub mtime: u64,
    pub hidden: bool,
    /// Yalnızca sürücülerde: boş alan.
    pub free: u64,
    /// Yalnızca sürücülerde: türü (3 sabit, 2 çıkarılabilir, 4 ağ, 5 CD).
    pub drive: u32,
    /// Aramada: ad değil, dosyanın içeriği eşleşti.
    pub inside: bool,
    /// Geri Dönüşüm Kutusu'nda: öğenin silinmeden önceki yolu.
    pub orig: Option<PathBuf>,
}

impl Entry {
    pub fn ext(&self) -> String {
        if self.dir {
            return String::new();
        }
        Path::new(&self.name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
    }
}

pub fn list_dir(dir: &Path) -> std::result::Result<Vec<Entry>, String> {
    let rd = std::fs::read_dir(dir).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for e in rd.flatten() {
        // DirEntry::metadata Windows'ta dizin okumasından gelir: diske ayrıca gitmez.
        let Ok(m) = e.metadata() else { continue };
        let attr = m.file_attributes();
        let dir = attr & ATTR_DIR != 0;
        out.push(Entry {
            name: e.file_name().to_string_lossy().into_owned(),
            path: e.path(),
            dir,
            size: if dir { 0 } else { m.file_size() },
            mtime: m.last_write_time(),
            hidden: attr & (ATTR_HIDDEN | ATTR_SYSTEM) != 0,
            ..Default::default()
        });
    }
    Ok(out)
}

/// "Bu bilgisayar": sürücüler, adları ve doluluk. Ağ/CD sürücüsünde ad ve
/// boyut okuması yavaş olabilir; bu yüzden arka planda çağrılır.
pub fn drives() -> Vec<Entry> {
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root = format!("{letter}:\\");
        let h = HSTRING::from(root.as_str());
        let kind = unsafe { GetDriveTypeW(&h) };
        let mut label = [0u16; 128];
        let (mut total, mut free) = (0u64, 0u64);
        // CD sürücüsünde disk yoksa soru kutusu çıkmasın diye yalnızca hazır olanlar okunur.
        unsafe {
            let _ = GetVolumeInformationW(&h, Some(&mut label), None, None, None, None);
            let _ = GetDiskFreeSpaceExW(&h, None, Some(&mut total), Some(&mut free));
        }
        let label = String::from_utf16_lossy(&label[..label.iter().position(|&c| c == 0).unwrap_or(0)]);
        let label = if label.is_empty() {
            match kind {
                2 => t!("Çıkarılabilir disk", "Removable disk"),
                4 => t!("Ağ sürücüsü", "Network drive"),
                5 => t!("CD sürücüsü", "CD drive"),
                _ => t!("Yerel disk", "Local disk"),
            }
            .to_string()
        } else {
            label
        };
        out.push(Entry { name: format!("{label} ({letter}:)"), path: PathBuf::from(&root), dir: true, size: total, free, drive: kind, ..Default::default() });
    }
    out
}

fn known(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from).filter(|p| p.is_dir())
    }
}

/// Hızlı erişim: (ad, simge, yol).
pub fn places() -> Vec<(String, char, PathBuf)> {
    let list: [(&str, &str, char, &GUID); 6] = [
        ("Masaüstü", "Desktop", '\u{E8FC}', &FOLDERID_Desktop),
        ("İndirilenler", "Downloads", '\u{E896}', &FOLDERID_Downloads),
        ("Belgeler", "Documents", '\u{E8A5}', &FOLDERID_Documents),
        ("Resimler", "Pictures", '\u{EB9F}', &FOLDERID_Pictures),
        ("Müzik", "Music", '\u{E8D6}', &FOLDERID_Music),
        ("Videolar", "Videos", '\u{E714}', &FOLDERID_Videos),
    ];
    list.iter().filter_map(|(tr, en, g, id)| known(id).map(|p| (t!(*tr, *en).to_string(), *g, p))).collect()
}

/// Yolun bulunduğu birimdeki boş alan ve toplam boyut.
pub fn space(path: &Path) -> Option<(u64, u64)> {
    let (mut free, mut total) = (0u64, 0u64);
    let mut p = path.to_path_buf();
    // Henüz oluşmamış hedef: var olan ilk üst klasöre bakılır.
    while !p.exists() {
        p = p.parent()?.to_path_buf();
    }
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(p.as_os_str()), Some(&mut free), Some(&mut total), None).ok()? };
    Some((free, total))
}

pub fn home() -> PathBuf {
    known(&FOLDERID_Profile).unwrap_or_else(|| PathBuf::from("C:\\"))
}

pub fn human(b: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    let s = if i == 0 { format!("{b} B") } else if v >= 100.0 { format!("{v:.0} {}", U[i]) } else { format!("{v:.1} {}", U[i]) };
    if carlui_core::lang::is_tr() {
        s.replace('.', ",")
    } else {
        s
    }
}

/// FILETIME (UTC) → yerel "gg.aa.yyyy ss:dd".
pub fn date(ft: u64) -> String {
    if ft == 0 {
        return String::new();
    }
    let f = FILETIME { dwLowDateTime: ft as u32, dwHighDateTime: (ft >> 32) as u32 };
    let (mut utc, mut loc) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        if FileTimeToSystemTime(&f, &mut utc).is_err() || SystemTimeToTzSpecificLocalTime(None, &utc, &mut loc).is_err() {
            return String::new();
        }
    }
    format!("{:02}.{:02}.{} {:02}:{:02}", loc.wDay, loc.wMonth, loc.wYear, loc.wHour, loc.wMinute)
}

/// Yerel saat (zip'teki gibi) → FILETIME (UTC).
pub fn filetime_local(y: u16, mo: u8, d: u8, h: u8, mi: u8, s: u8) -> u64 {
    let loc = SYSTEMTIME { wYear: y, wMonth: mo as u16, wDay: d as u16, wHour: h as u16, wMinute: mi as u16, wSecond: s as u16, ..Default::default() };
    let mut utc = SYSTEMTIME::default();
    let mut f = FILETIME::default();
    unsafe {
        if TzSpecificLocalTimeToSystemTime(None, &loc, &mut utc).is_err() || SystemTimeToFileTime(&utc, &mut f).is_err() {
            return 0;
        }
    }
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

/// FILETIME (UTC) → yerel takvim parçaları (zip'e yazmak için).
pub fn local_parts(ft: u64) -> Option<(u16, u8, u8, u8, u8, u8)> {
    let f = FILETIME { dwLowDateTime: ft as u32, dwHighDateTime: (ft >> 32) as u32 };
    let (mut utc, mut l) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        FileTimeToSystemTime(&f, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut l).ok()?;
    }
    Some((l.wYear, l.wMonth as u8, l.wDay as u8, l.wHour as u8, l.wMinute as u8, l.wSecond as u8))
}

/// Var olan bir yolun yanına "ad (2).uz" biçiminde boş bir ad bulur.
pub fn unique(p: &Path) -> PathBuf {
    if !p.exists() {
        return p.to_path_buf();
    }
    let parent = p.parent().unwrap_or(Path::new(""));
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // Klasörde uzantı yok sayılır ("v1.2" klasörü "v1 (2).2" olmasın).
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 && !p.is_dir() => (name[..i].to_string(), name[i..].to_string()),
        _ => (name.clone(), String::new()),
    };
    for n in 2.. {
        let c = parent.join(format!("{stem} ({n}){ext}"));
        if !c.exists() {
            return c;
        }
    }
    unreachable!()
}

/// Ad çakışınca ne yapılacak.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Clash {
    Overwrite,
    Skip,
    KeepBoth,
}

#[derive(Default)]
pub struct Progress {
    pub total: AtomicU64,
    pub done: AtomicU64,
    pub files: AtomicU64,
    pub cancel: AtomicBool,
    pub current: Mutex<String>,
}

impl Progress {
    pub fn set_current(&self, s: &str) {
        *self.current.lock().unwrap_or_else(|e| e.into_inner()) = s.to_string();
    }
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    pub fn frac(&self) -> f32 {
        let t = self.total.load(Ordering::Relaxed);
        if t == 0 {
            0.0
        } else {
            (self.done.load(Ordering::Relaxed) as f64 / t as f64).min(1.0) as f32
        }
    }
}

#[derive(Default, Debug)]
pub struct Report {
    pub ok: usize,
    pub failed: Vec<String>,
    pub cancelled: bool,
    /// İşin sonunda seçilecek yeni öğeler (ör. oluşturulan arşiv).
    pub made: Vec<PathBuf>,
}

impl Report {
    pub fn fail(&mut self, what: &Path, e: impl std::fmt::Display) {
        self.failed.push(format!("{}: {e}", what.display()));
    }
}

/// Toplam bayt (ilerleme çubuğu için). Bağlantı noktalarına girilmez.
pub fn measure(paths: &[PathBuf], prog: &Progress) -> u64 {
    let mut total = 0u64;
    let mut stack: Vec<PathBuf> = paths.to_vec();
    while let Some(p) = stack.pop() {
        if prog.cancelled() {
            break;
        }
        let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
        if m.file_attributes() & ATTR_DIR != 0 {
            if m.file_attributes() & ATTR_REPARSE != 0 {
                continue;
            }
            if let Ok(rd) = std::fs::read_dir(&p) {
                stack.extend(rd.flatten().map(|e| e.path()));
            }
        } else {
            total += m.file_size();
        }
    }
    total
}

struct CopyCtx<'a> {
    prog: &'a Progress,
    base: u64,
}

unsafe extern "system" fn on_copy(_total: i64, done: i64, _ss: i64, _sd: i64, _n: u32, _r: LPPROGRESS_ROUTINE_CALLBACK_REASON, _a: HANDLE, _b: HANDLE, data: *const core::ffi::c_void) -> u32 {
    let c = &*(data as *const CopyCtx);
    c.prog.done.store(c.base + done as u64, Ordering::Relaxed);
    if c.prog.cancelled() {
        1 // PROGRESS_CANCEL
    } else {
        0 // PROGRESS_CONTINUE
    }
}

/// Tek dosya kopyası (CopyFileExW: öznitelikler ve tarih korunur, ilerleme verir).
pub fn copy_file(src: &Path, dst: &Path, prog: &Progress) -> std::result::Result<(), String> {
    let size = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
    prog.set_current(&src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let ctx = CopyCtx { prog, base: prog.done.load(Ordering::Relaxed) };
    // Salt okunur hedefin üzerine yazılabilsin.
    if let Ok(m) = std::fs::metadata(dst) {
        let mut p = m.permissions();
        if p.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            p.set_readonly(false);
            let _ = std::fs::set_permissions(dst, p);
        }
    }
    let r = unsafe { CopyFileExW(&HSTRING::from(src.as_os_str()), &HSTRING::from(dst.as_os_str()), Some(on_copy), Some(&ctx as *const _ as _), None, 0) };
    prog.done.store(ctx.base + size, Ordering::Relaxed);
    match r {
        Ok(()) => {
            prog.files.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }
        Err(_) if prog.cancelled() => {
            let _ = std::fs::remove_file(dst);
            Err(t!("iptal edildi", "cancelled").into())
        }
        Err(e) => Err(e.message()),
    }
}

/// Klasörü ya da dosyayı `dst`e kopyalar; klasör varsa içine birleştirir.
fn copy_rec(src: &Path, dst: &Path, clash: Clash, prog: &Progress, rep: &mut Report) {
    if prog.cancelled() {
        return;
    }
    let Ok(m) = std::fs::symlink_metadata(src) else {
        rep.fail(src, t!("bulunamadı", "not found"));
        return;
    };
    if m.file_attributes() & ATTR_DIR != 0 {
        // Klasör bağlantısının (junction/symlink) içine girilmez: döngü ya da
        // başka bir yere sızma olabilir.
        if m.file_attributes() & ATTR_REPARSE != 0 {
            rep.fail(src, t!("klasör bağlantısı atlandı", "folder link skipped"));
            return;
        }
        if inside(dst, src) {
            rep.fail(src, t!("klasör kendi içine kopyalanamaz", "a folder can't go inside itself"));
            return;
        }
        if let Err(e) = std::fs::create_dir_all(dst) {
            rep.fail(dst, e);
            return;
        }
        let Ok(rd) = std::fs::read_dir(src) else {
            rep.fail(src, t!("okunamadı", "can't read"));
            return;
        };
        for e in rd.flatten() {
            let mut to = dst.join(e.file_name());
            if to.exists() && !to.is_dir() {
                match clash {
                    Clash::Skip => continue,
                    Clash::KeepBoth => to = unique(&to),
                    Clash::Overwrite => {}
                }
            }
            copy_rec(&e.path(), &to, clash, prog, rep);
        }
    } else {
        match copy_file(src, dst, prog) {
            Ok(()) => rep.ok += 1,
            Err(e) => rep.fail(src, e),
        }
    }
}

/// `dst` `src`in içinde mi (klasör kendi içine kopyalanamaz).
pub fn inside(dst: &Path, src: &Path) -> bool {
    // "/" ile "\\" aynı ayraçtır; büyük/küçük harf fark etmez.
    let norm = |p: &Path| p.to_string_lossy().replace('/', "\\").to_lowercase();
    let (d, s) = (norm(dst), norm(src));
    let s = s.trim_end_matches('\\');
    d == s || d.starts_with(&format!("{s}\\"))
}

/// Kopyala ya da taşı. `to` hedef klasördür.
pub fn transfer(from: &[PathBuf], to: &Path, mv: bool, clash: Clash, prog: &Progress) -> Report {
    let mut rep = Report::default();
    prog.set_current(t!("Hesaplanıyor…", "Calculating…"));
    // Aynı sürücüde taşıma yalnızca ad değişikliğidir; boyut ölçmeye gerek yok.
    let same_vol = |p: &Path| p.components().next() == to.components().next();
    if !(mv && from.iter().all(|p| same_vol(p))) {
        prog.total.store(measure(from, prog), Ordering::Relaxed);
    }
    for src in from {
        if prog.cancelled() {
            break;
        }
        let Some(name) = src.file_name() else { continue };
        let mut dst = to.join(name);
        if src.is_dir() && inside(to, src) {
            rep.fail(src, t!("klasör kendi içine kopyalanamaz", "a folder can't go inside itself"));
            continue;
        }
        if src.parent() == Some(to) {
            if mv {
                continue;
            }
            // Aynı klasöre kopya: "ad (2)".
            dst = unique(&dst);
        } else if dst.exists() {
            match clash {
                Clash::Skip => continue,
                Clash::KeepBoth => dst = unique(&dst),
                Clash::Overwrite => {}
            }
        }
        if mv && !dst.exists() && std::fs::rename(src, &dst).is_ok() {
            rep.ok += 1;
            rep.made.push(dst);
            continue;
        }
        if mv && dst.is_file() && clash == Clash::Overwrite && same_vol(src) && src.is_file()
            && std::fs::remove_file(&dst).is_ok()
            && std::fs::rename(src, &dst).is_ok()
        {
            rep.ok += 1;
            rep.made.push(dst);
            continue;
        }
        let before = rep.failed.len();
        copy_rec(src, &dst, clash, prog, &mut rep);
        if rep.failed.len() == before && !prog.cancelled() {
            rep.made.push(dst);
            if mv {
                let r = if src.is_dir() { std::fs::remove_dir_all(src) } else { std::fs::remove_file(src) };
                if let Err(e) = r {
                    rep.fail(src, e);
                }
            }
        }
    }
    rep.cancelled = prog.cancelled();
    rep
}

/// Çift sıfırla biten UTF-16 yol listesi (SHFileOperation).
fn multi(paths: &[PathBuf]) -> Vec<u16> {
    let mut v = Vec::new();
    for p in paths {
        v.extend(p.as_os_str().to_string_lossy().encode_utf16());
        v.push(0);
    }
    v.push(0);
    v
}

/// Geri Dönüşüm Kutusu'na gönderir (`permanent`: kalıcı siler).
pub fn delete(paths: &[PathBuf], permanent: bool) -> Report {
    let mut rep = Report::default();
    let from = multi(paths);
    let mut flags = FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI;
    if !permanent {
        flags |= FOF_ALLOWUNDO | FOF_WANTNUKEWARNING;
    }
    let mut op = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: PCWSTR(from.as_ptr()), fFlags: flags.0 as u16, ..Default::default() };
    let r = unsafe { SHFileOperationW(&mut op) };
    if r != 0 {
        // Toplu silme başarısız: tek tek dene ki hangisi olmadı belli olsun.
        for p in paths.iter().filter(|p| p.exists()) {
            rep.fail(p, format!("{} (0x{r:X})", t!("silinemedi", "couldn't delete")));
        }
    }
    rep.ok = paths.iter().filter(|p| !p.exists()).count();
    rep
}

/// `new`i `old`un yerine tek adımda koyar; eskisinin izinleri, öznitelikleri ve
/// Web işareti korunur. ReplaceFile'ı desteklemeyen sürücüde ad değiştirilir.
pub fn replace(new: &Path, old: &Path) -> std::result::Result<(), String> {
    let (n, o) = (HSTRING::from(new.as_os_str()), HSTRING::from(old.as_os_str()));
    if unsafe { ReplaceFileW(&o, &n, PCWSTR::null(), REPLACEFILE_IGNORE_MERGE_ERRORS, None, None) }.is_ok() {
        return Ok(());
    }
    std::fs::rename(new, old).map_err(|e| e.to_string())
}

/// Programı başlatır ve sürecini döndürür (`None`: başlamadı ya da dosyayı
/// zaten açık olan bir uygulama aldı).
fn start(file: &HSTRING, args: &HSTRING) -> (bool, Option<HANDLE>) {
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: 1,
        ..Default::default()
    };
    let ok = unsafe { ShellExecuteExW(&mut info) }.is_ok();
    (ok, (ok && !info.hProcess.is_invalid()).then_some(info.hProcess))
}

/// `open` gibi; açan uygulamanın sürecini de verir.
pub fn launch(path: &Path) -> Option<HANDLE> {
    match start(&HSTRING::from(path.as_os_str()), &HSTRING::new()) {
        (true, p) => p,
        _ => {
            open(path);
            None
        }
    }
}

/// Dosyayı Not Defteri'nde açar.
pub fn notepad(path: &Path) -> Option<HANDLE> {
    let sys = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    let exe = HSTRING::from(sys.join("System32").join("notepad.exe").as_os_str());
    match start(&exe, &HSTRING::from(format!("\"{}\"", path.display()))) {
        (true, p) => p,
        // Windows'tan kaldırılmışsa varsayılan uygulama.
        _ => launch(path),
    }
}

/// Dosyayı varsayılan uygulamasıyla açar. Windows'ta türün uygulaması yoksa
/// ya da kayıtlı uygulama kaldırılmışsa (ör. silinmiş Fotoğraflar): resimler
/// CarlUI Fotoğraflar'da, ötekiler "Birlikte aç" penceresiyle açılır.
pub fn open(path: &Path) {
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let file = HSTRING::from(path.as_os_str());
    unsafe {
        // Varsayılan fiil (açık değilse ilk fiil) kullanılır.
        if ShellExecuteW(HWND::default(), PCWSTR::null(), &file, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL).0 as isize > 32 {
            return;
        }
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let photos = carlui_core::paths::sibling_exe("carlui-photos.exe");
        if crate::ui::is_image(&ext) && photos.exists() {
            let arg = HSTRING::from(format!("\"{}\"", path.display()));
            if ShellExecuteW(HWND::default(), w!("open"), &HSTRING::from(photos.as_os_str()), &arg, PCWSTR::null(), SW_SHOWNORMAL).0 as isize > 32 {
                return;
            }
        }
    }
    // Hiçbir uygulama bağlı değil (ör. Fotoğraflar kaldırılmış): Windows'un
    // "Birlikte aç" penceresi. Pencere kapanana dek beklediği için ayrı iş parçacığında.
    let file = path.as_os_str().to_owned();
    std::thread::spawn(move || {
        use windows::Win32::UI::Shell::{SHOpenWithDialog, OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OAIF_REGISTER_EXT, OPENASINFO};
        let file = HSTRING::from(file);
        let info = OPENASINFO { pcszFile: PCWSTR(file.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_REGISTER_EXT | OAIF_EXEC };
        unsafe {
            let _ = SHOpenWithDialog(HWND::default(), &info);
        }
    });
}

pub fn reveal(path: &Path) {
    let arg = HSTRING::from(format!("/select,\"{}\"", path.display()));
    unsafe {
        ShellExecuteW(HWND::default(), w!("open"), w!("explorer.exe"), &arg, PCWSTR::null(), windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL);
    }
}

pub fn properties(path: &Path) {
    let file = HSTRING::from(path.as_os_str());
    let mut info = SHELLEXECUTEINFOW { cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_INVOKEIDLIST, lpVerb: w!("properties"), lpFile: PCWSTR(file.as_ptr()), nShow: 1, ..Default::default() };
    unsafe {
        let _ = ShellExecuteExW(&mut info);
    }
}

/// Dosya adında kullanılamayan karakter var mı.
pub fn bad_name(s: &str) -> bool {
    let t = s.trim();
    t.is_empty() || t == "." || t == ".." || t.chars().any(|c| matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control())
}

/// Klasörü her zaman Windows Gezgini'nde açar (Carl varsayılan olsa bile).
pub fn explore(path: &Path) {
    // "explore" fiili: klasörler Carl Dosyalar'a yönlendirilmiş olsa da
    // Gezgin açılır (varsayılan fiil kullanılsaydı kendimize dönerdik).
    let arg = HSTRING::from(path.as_os_str());
    unsafe {
        ShellExecuteW(HWND::default(), w!("explore"), &arg, PCWSTR::null(), PCWSTR::null(), windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL);
    }
}

/// İki yol aynı klasörü mü gösteriyor (büyük/küçük harf, sondaki ayraç önemsiz).
pub fn same(a: &Path, b: &Path) -> bool {
    let n = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).replace('/', "\\").to_lowercase();
    n(a) == n(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_names() {
        let dir = std::env::temp_dir().join(format!("carlui-files-u-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let f = dir.join("rapor.txt");
        std::fs::write(&f, b"x").unwrap();
        assert_eq!(unique(&f), dir.join("rapor (2).txt"));
        std::fs::write(dir.join("rapor (2).txt"), b"x").unwrap();
        assert_eq!(unique(&f), dir.join("rapor (3).txt"));
        let d = dir.join("v1.2");
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(unique(&d), dir.join("v1.2 (2)"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn inside_checks() {
        assert!(inside(Path::new("C:\\a\\b"), Path::new("C:\\a")));
        assert!(inside(Path::new("C:\\A"), Path::new("c:\\a")));
        assert!(!inside(Path::new("C:\\ab"), Path::new("C:\\a")));
        assert!(inside(Path::new("C:\\a/b\\c"), Path::new("C:\\a\\b")));
    }

    #[test]
    fn copy_and_move_tree() {
        let base = std::env::temp_dir().join(format!("carlui-files-t-{}", std::process::id()));
        let (a, b) = (base.join("a"), base.join("b"));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(a.join("klasör/alt")).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("klasör/alt/çğü.txt"), b"merhaba").unwrap();
        std::fs::write(a.join("tek.txt"), b"1").unwrap();
        let p = Progress::default();
        let r = transfer(&[a.join("klasör"), a.join("tek.txt")], &b, false, Clash::Skip, &p);
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        assert_eq!(std::fs::read(b.join("klasör/alt/çğü.txt")).unwrap(), b"merhaba");
        assert_eq!(p.total.load(Ordering::Relaxed), 8);
        // Çakışma: ikisini de tut.
        let r = transfer(&[a.join("tek.txt")], &b, false, Clash::KeepBoth, &Progress::default());
        assert!(r.failed.is_empty());
        assert!(b.join("tek (2).txt").exists());
        // Taşı: kaynak gider.
        let r = transfer(&[a.join("klasör")], &base, true, Clash::Skip, &Progress::default());
        assert!(r.failed.is_empty());
        assert!(!a.join("klasör").exists() && base.join("klasör/alt/çğü.txt").exists());
        // Kendi içine taşıma reddedilir.
        let r = transfer(&[base.join("klasör")], &base.join("klasör/alt"), true, Clash::Skip, &Progress::default());
        assert_eq!(r.failed.len(), 1);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn names() {
        assert!(bad_name("a/b") && bad_name("  ") && bad_name("x?"));
        assert!(!bad_name("Yeni klasör"));
    }
}
