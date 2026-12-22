//! Bu modül "arka planda çalışan uygulamaların tepsi ikonlarını nasıl alırız?"
//! sorusunu çözüyor.
//!
//! Uygulamalar ikonlarını `Shell_NotifyIcon` ile bildirir; Windows bunu
//! `Shell_TrayWnd` sınıfındaki ilk üst düzey pencereye `WM_COPYDATA` olarak
//! gönderir. Biz bu sınıfta gizli bir pencere açıp z-sırasında explorer'ınkinin
//! üstünde tutarız; böylece mesajlar önce bize gelir. Her mesajı okuduktan sonra
//! aynen explorer'ın gerçek tepsisine iletiriz: explorer'ın durumu hep tam kalır,
//! bu modül kapanır ya da çökerse hiçbir ikon kaybolmaz. Açılışta
//! "TaskbarCreated" yayınıyla uygulamalardan ikonlarını yeniden istemeleri
//! sağlanır; buna cevap vermeyenler explorer'ın listesinden tamamlanır (bkz.
//! `shell_list`).
//!
//! Tıklamalar, uygulamanın istediği bildirim sürümüne göre (v4 ya da eski)
//! uygulamanın kendi geri çağırma mesajıyla iletilir.

use crate::shell_list::ShellIcon;
use carlui_core::{info, win};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::{DataExchange::COPYDATASTRUCT, Threading::*},
        UI::WindowsAndMessaging::*,
    },
};

const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIM_SETVERSION: u32 = 4;
const NIF_MESSAGE: u32 = 0x01;
const NIF_ICON: u32 = 0x02;
const NIF_TIP: u32 = 0x04;
const NIF_STATE: u32 = 0x08;
const NIF_INFO: u32 = 0x10;
const NIF_GUID: u32 = 0x20;
const NIS_HIDDEN: u32 = 0x01;
const TRAY_SIGNATURE: u32 = 0x3475_3423;
const NIN_SELECT: u32 = WM_USER;

/// Shell'in WM_COPYDATA ile gönderdiği yapı; tutamaçlar her mimaride 32 bittir.
#[repr(C)]
#[derive(Clone, Copy)]
struct NotifyIconData32 {
    cb_size: u32,
    hwnd: u32,
    uid: u32,
    flags: u32,
    callback: u32,
    hicon: u32,
    tip: [u16; 128],
    state: u32,
    state_mask: u32,
    info: [u16; 256],
    version_or_timeout: u32,
    info_title: [u16; 64],
    info_flags: u32,
    guid: GUID,
    balloon_icon: u32,
}

/// Shell'in tepsi mesajı: imza, NIM_* komutu, ardından `NotifyIconData32`.
/// Eski uygulamalar yapının yalnızca başını gönderir; eksik kısım sıfır kalır.
/// Dönüş: (komut, yapı, toplam bayt sayısı). İmza tutmazsa ya da yapı ikon
/// kimliğine (hicon'a) kadar bile yoksa `None`.
fn parse_tray(bytes: &[u8]) -> Option<(u32, NotifyIconData32, usize)> {
    const HEAD: usize = 8;
    if bytes.len() < HEAD + 24 {
        return None;
    }
    let word = |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    if word(0) != TRAY_SIGNATURE {
        return None;
    }
    let body = &bytes[HEAD..];
    let n = body.len().min(std::mem::size_of::<NotifyIconData32>());
    // SAFETY: NotifyIconData32 repr(C) ve yalnızca tam sayı/dizi alanlarından
    // oluşuyor: tümü sıfır ve herhangi bir bayt dizilimi geçerli bir değer.
    let mut nid: NotifyIconData32 = unsafe { std::mem::zeroed() };
    // SAFETY: n <= body.len() ve n <= size_of::<NotifyIconData32>(); kaynak ve
    // hedef ayrı bellek. Hedef bayt bayt yazıldığı için hizalama gerekmez.
    unsafe { std::ptr::copy_nonoverlapping(body.as_ptr(), &mut nid as *mut _ as *mut u8, n) };
    Some((word(4), nid, bytes.len()))
}

/// Shell_NotifyIconGetRect'in gönderdiği yapı.
#[repr(C)]
struct IconIdentifier32 {
    signature: u32,
    message: u32,
    cb_size: u32,
    hwnd: u32,
    uid: u32,
    guid: GUID,
}

/// Uygulamanın ikonunun bize ait kopyası. Uygulama kendi ikonunu
/// `Shell_NotifyIcon` döner dönmez silebilir (Windows da kopyasını alır);
/// panel ise ikonu ancak açılınca çizer.
#[derive(Debug)]
pub struct OwnIcon(HICON);

impl OwnIcon {
    fn copy(from: HICON) -> Option<std::rc::Rc<Self>> {
        unsafe { CopyIcon(from) }.ok().map(|h| std::rc::Rc::new(Self(h)))
    }
}

impl Drop for OwnIcon {
    fn drop(&mut self) {
        // SAFETY: tutamaç CopyIcon'dan geldi ve yalnızca burada silinir.
        unsafe {
            let _ = DestroyIcon(self.0);
        }
    }
}

#[derive(Clone, Debug)]
pub struct TrayIcon {
    pub hwnd: HWND,
    pub uid: u32,
    pub guid: Option<GUID>,
    pub callback: u32,
    /// `own` varsa onun tutamacı, kopyalanamadıysa uygulamanınki.
    pub hicon: HICON,
    own: Option<std::rc::Rc<OwnIcon>>,
    pub tip: String,
    pub version: u32,
    pub hidden: bool,
    pub pid: u32,
    /// Panelde görünen kısa ad (uygulamanın dosya açıklaması ya da ipucunun ilk satırı).
    pub name: String,
    /// İkon değişti; panel yeniden çizmeli.
    pub icon_dirty: bool,
}

/// Uygulamanın gösterdiği balon bildirimi (bildirim modülüne iletilir).
pub struct Balloon {
    pub title: String,
    pub text: String,
    pub app: String,
}

pub enum Change {
    None,
    /// İkon listesi ya da bir ikonun görüntüsü değişti.
    Icons,
    Balloon(Balloon),
}

pub struct Host {
    pub hwnd: HWND,
    pub icons: Vec<TrayIcon>,
    /// Shell_NotifyIconGetRect sorularına verilecek dikdörtgen (dock'taki tray düğmesi).
    pub anchor: RECT,
    /// Silinen ikonların (pencere, uid) → (mesaj, sürüm) bilgisi. Bazı uygulamalar
    /// sil+ekle sonrası ikonu NIF_MESSAGE'sız MODIFY ile geri getirir; o zaman
    /// tıklama iletilemezdi.
    gone: Vec<(HWND, u32, u32, u32)>,
    /// Yeni silinen ikonlar: explorer'ın listesi silmeden önce okunmuş olabilir.
    deleted: Vec<(HWND, u32, std::time::Instant)>,
}

/// Silinen ikon bu süre boyunca explorer'ın listesinden geri eklenmez (okuma ve iletme bundan kısa sürer).
const DELETED_FOR: std::time::Duration = std::time::Duration::from_secs(10);

/// Üst düzey pencereler ve yalnızca-mesaj pencereleri (tepsi ikonu sahipleri çoğu zaman bunlardır).
fn all_windows() -> Vec<HWND> {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        // SAFETY: l, aşağıdaki EnumWindows çağrısına verilen `&mut v`; EnumWindows
        // geri çağrıyı yalnızca kendi süresince ve aynı iş parçacığında çağırır.
        (*(l.0 as *mut Vec<HWND>)).push(h);
        TRUE
    }
    let mut v: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut v as *mut _ as isize));
        let mut after = HWND::default();
        while let Ok(h) = FindWindowExW(HWND_MESSAGE, after, PCWSTR::null(), PCWSTR::null()) {
            if h.is_invalid() {
                break;
            }
            v.push(h);
            after = h;
        }
    }
    v
}

fn wstr(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())])
}

fn exe_description(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return None;
        }
        file_description(&String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// Exe'nin sürüm bilgisindeki açıklaması ("Discord" gibi); yoksa dosya adı.
pub fn file_description(exe: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::*;
    unsafe {
        let path = HSTRING::from(exe);
        let size = GetFileVersionInfoSizeW(&path, None);
        let stem = std::path::Path::new(&path.to_string_lossy()).file_stem().map(|s| s.to_string_lossy().to_string());
        if size == 0 {
            return stem;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, 0, size, data.as_mut_ptr() as _).ok()?;
        let mut ptr = std::ptr::null_mut();
        let mut n = 0u32;
        if !VerQueryValueW(data.as_ptr() as _, w!("\\VarFileInfo\\Translation"), &mut ptr, &mut n).as_bool() || n < 4 {
            return stem;
        }
        // SAFETY: VerQueryValueW `data` içini gösteren bir işaretçi ve n bayt
        // uzunluk verdi; n >= 4 denetlendi, yani iki u16 okunabilir. Sürüm bloğu
        // 4 bayt hizalı tutulur.
        let (lang, cp) = (*(ptr as *const u16), *(ptr as *const u16).add(1));
        let key = HSTRING::from(format!("\\StringFileInfo\\{lang:04x}{cp:04x}\\FileDescription"));
        if !VerQueryValueW(data.as_ptr() as _, &key, &mut ptr, &mut n).as_bool() || n == 0 {
            return stem;
        }
        // SAFETY: dize değerlerinde VerQueryValueW n'yi karakter (u16) sayısı olarak
        // verir ve işaretçi `data` içinde kalır; `data` bu satırdan sonra da yaşıyor.
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr as *const u16, n as usize));
        let s = s.trim_end_matches('\0').trim().to_string();
        if s.is_empty() { stem } else { Some(s) }
    }
}

fn short_name(desc: Option<String>, tip: &str) -> String {
    // Sürüm açıklamaları bazen uzun ("NVIDIA Container", "Steam Client Bootstrapper").
    let base = desc.unwrap_or_else(|| tip.lines().next().unwrap_or_default().to_string());
    let base = base.replace(" Client Bootstrapper", "").replace(" Bootstrapper", "");
    base.split(" - ").next().unwrap_or_default().trim().to_string()
}

impl Host {
    pub fn new(hwnd: HWND) -> Self {
        Self { hwnd, icons: Vec::new(), anchor: RECT::default(), gone: Vec::new(), deleted: Vec::new() }
    }

    /// Uygulamaların bulduğu ilk Shell_TrayWnd biz miyiz (tanı için).
    pub fn first_is_us(&self) -> bool {
        unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).unwrap_or_default() == self.hwnd }
    }

    /// Uygulamalardan ikonlarını yeniden göndermelerini iste.
    pub fn request_icons(&self) {
        unsafe {
            // Uygulamalar cevabı ilk bulunan Shell_TrayWnd'ye gönderir; o an biz olmalıyız.
            self.keep_on_top();
            let first = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).unwrap_or_default();
            if first != self.hwnd {
                carlui_core::warn!("ikon isteği: ilk Shell_TrayWnd biz değiliz ({:?})", first.0);
            }
            // HWND_BROADCAST bazı uygulamalara (IDM, ISLC) ulaşmıyor; her pencereye tek tek gönder.
            let msg = win::registered_message("TaskbarCreated");
            let me = GetCurrentProcessId();
            let mut n = 0;
            for h in all_windows() {
                // İkonu zaten bizde olan pencereye gönderme: Electron (Discord) ve
                // Steam buna ikonu silip sonra geri ekleyerek cevap veriyor; geri
                // ekleme çoğu zaman hiç gelmiyor ve ikon explorer'dan da kayboluyor.
                if self.icons.iter().any(|i| i.hwnd == h) {
                    continue;
                }
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid != me && PostMessageW(h, msg, WPARAM(0), LPARAM(0)).is_ok() {
                    n += 1;
                }
            }
            info!("ikon isteği {n} pencereye gönderildi");
        }
    }

    /// Penceremizi explorer'ın tepsisinin üstünde tut: Windows mesajı ilk bulduğu pencereye gönderir.
    pub fn keep_on_top(&self) {
        unsafe {
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    fn find(&self, n: &NotifyIconData32, guid_ok: bool) -> Option<usize> {
        if guid_ok {
            if let Some(i) = self.icons.iter().position(|i| i.guid == Some(n.guid)) {
                return Some(i);
            }
        }
        self.icons.iter().position(|i| i.hwnd.0 as usize as u32 == n.hwnd && i.uid == n.uid)
    }

    /// Ölmüş pencerelere ait ikonları temizle (çöken uygulamalar ikon bırakır).
    pub fn prune(&mut self) -> bool {
        let before = self.icons.len();
        self.icons.retain(|i| {
            let alive = unsafe { IsWindow(i.hwnd).as_bool() };
            if !alive {
                info!("ölü ikon temizlendi: {} (pid {})", i.name, i.pid);
            }
            alive
        });
        before != self.icons.len()
    }

    /// Explorer'ın listesinde olup bizde olmayan ikonları ekler. Var olanın yalnızca
    /// eksik kalmış tıklama bilgisi tamamlanır; gerisi uygulamanın mesajlarından gelir.
    pub fn merge(&mut self, list: &[ShellIcon]) -> bool {
        self.deleted.retain(|d| d.2.elapsed() < DELETED_FOR);
        let mut added = false;
        for s in list {
            let hwnd = HWND(s.hwnd as _);
            if let Some(i) = self.icons.iter_mut().find(|i| i.hwnd == hwnd && i.uid == s.uid) {
                if i.callback == 0 {
                    i.callback = s.callback;
                }
                if i.version == 0 {
                    i.version = s.version;
                }
                continue;
            }
            if self.deleted.iter().any(|d| d.0 == hwnd && d.1 == s.uid) || !unsafe { IsWindow(hwnd).as_bool() } {
                continue;
            }
            let mut pid = 0;
            unsafe {
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
            }
            let theirs = HICON(s.hicon as _);
            let own = OwnIcon::copy(theirs);
            let name = short_name(exe_description(pid), "");
            info!("explorer'ın listesinden eklendi: {name} (pid {pid}, uid {}, sürüm {}, gizli {})", s.uid, s.version, s.hidden);
            self.icons.push(TrayIcon {
                hwnd,
                uid: s.uid,
                guid: None,
                callback: s.callback,
                hicon: own.as_ref().map_or(theirs, |o| o.0),
                own,
                tip: String::new(),
                version: s.version,
                hidden: s.hidden,
                pid,
                name,
                icon_dirty: true,
            });
            added = true;
        }
        added
    }

    /// WM_COPYDATA: ikon mesajını işler. Explorer'a iletmeyi çağıran yapar (bkz.
    /// `forward_copydata`): iletme yüzlerce ms sürebilir ve bu sırada gelen başka
    /// uygulamaların mesajları iç içe işlenir; o an uygulama kilitli olursa ikonları
    /// kaybolurdu. Dönüş: (kendi sonucumuz, değişiklik, explorer'a da iletilsin mi).
    pub fn copydata(&mut self, lp: LPARAM) -> (Option<LRESULT>, Change, bool) {
        // SAFETY: yalnızca WM_COPYDATA işlenirken çağrılır; Windows lp'nin
        // gösterdiği COPYDATASTRUCT'u ve lpData'daki cbData baytı mesaj
        // dönene kadar bu sürecin belleğine kopyalanmış ve geçerli tutar.
        let cds = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
        let bytes = if cds.lpData.is_null() { &[][..] } else { unsafe { std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize) } };
        self.handle(cds.dwData, bytes)
    }

    /// Ham ikon mesajını işler. Baytlar herhangi bir süreçten gelebilir: yalnızca
    /// gelen kadarı okunur, hizalama varsayılmaz (bkz. `parse_tray`).
    fn handle(&mut self, kind: usize, bytes: &[u8]) -> (Option<LRESULT>, Change, bool) {
        match kind {
            1 => match parse_tray(bytes) {
                Some((msg, nid, size)) => {
                    let (ok, c) = self.notify(msg, &nid, size);
                    (Some(LRESULT(ok as isize)), c, true)
                }
                None => (None, Change::None, true),
            },
            3 if bytes.len() >= std::mem::size_of::<IconIdentifier32>() => {
                // Shell_NotifyIconGetRect: uygulama ikonunun yerini soruyor (açılır pencereyi
                // konumlandırmak için). Dock'taki tray düğmesini gösteriyoruz.
                // SAFETY: uzunluk kolun koşulunda denetlendi; read_unaligned hizalama
                // istemez ve yapı yalnızca tam sayı alanlarından oluşuyor.
                let id = unsafe { std::ptr::read_unaligned(bytes.as_ptr() as *const IconIdentifier32) };
                let r = self.anchor;
                let v = if id.message == 1 { (r.left & 0xFFFF) | (r.top << 16) } else { (r.right & 0xFFFF) | (r.bottom << 16) };
                (Some(LRESULT(v as isize)), Change::None, false)
            }
            _ => (None, Change::None, true),
        }
    }

    /// Meşgulken gelen ikon mesajı: kopyasını saklar, sonra `copydata` ile işlenir.
    pub fn copy_of(lp: LPARAM) -> (usize, Vec<u8>) {
        // SAFETY: `copydata` ile aynı (WM_COPYDATA süresince geçerli); baytlar
        // mesaj dönmeden kopyalanıyor.
        let cds = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
        let bytes = if cds.lpData.is_null() { Vec::new() } else { unsafe { std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize) }.to_vec() };
        (cds.dwData, bytes)
    }

    /// `copy_of` ile saklanan mesajı işler.
    pub fn copydata_saved(&mut self, data: &(usize, Vec<u8>)) -> Change {
        self.handle(data.0, &data.1).1
    }

    /// İkon mesajını explorer'ın tepsisine iletir (uygulama kilidi dışında çağrılır).
    pub fn forward_copydata(hwnd: HWND, wp: WPARAM, lp: LPARAM) -> LRESULT {
        // SAFETY: WM_COPYDATA işlenirken çağrılır; yapı mesaj dönene kadar geçerli.
        let cds = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
        let t = std::time::Instant::now();
        let r = Host::new(hwnd).forward(WM_COPYDATA, wp, lp);
        let ms = t.elapsed().as_millis();
        if ms > 150 {
            carlui_core::warn!("explorer'a iletme yavaş: {ms} ms (dwData {})", cds.dwData);
        }
        r
    }

    /// Mesajı explorer'ın gerçek tepsisine iletir.
    pub fn forward(&self, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        let Some(real) = win::explorer_tray().filter(|&h| h != self.hwnd) else { return LRESULT(0) };
        let mut res = 0usize;
        unsafe {
            let _ = SendMessageTimeoutW(real, msg, wp, lp, SMTO_ABORTIFHUNG, 2000, Some(&mut res));
        }
        LRESULT(res as isize)
    }

    fn notify(&mut self, msg: u32, n: &NotifyIconData32, size: usize) -> (bool, Change) {
        let hwnd = HWND(n.hwnd as usize as _);
        // Eski uygulamalar daha kısa yapı gönderir; alanları boyuta göre oku.
        let has = |offset: usize| size >= 8 + offset;
        let guid_ok = n.flags & NIF_GUID != 0 && has(std::mem::offset_of!(NotifyIconData32, guid) + 16);
        info!("tepsi mesajı {msg}: pencere {:#x}, uid {}, bayrak {:#x}, bulundu {}", n.hwnd, n.uid, n.flags, self.find(n, guid_ok).is_some());
        match msg {
            NIM_ADD | NIM_MODIFY => {
                // Bilinmeyen bir ikon için gelen MODIFY de eklenir: bazı uygulamalar
                // "TaskbarCreated" sonrasında doğrudan MODIFY gönderir.
                let idx = match self.find(n, guid_ok) {
                    Some(i) => i,
                    None => {
                        let mut pid = 0;
                        unsafe {
                            GetWindowThreadProcessId(hwnd, Some(&mut pid));
                        }
                        let (callback, version) = self
                            .gone
                            .iter()
                            .find(|g| g.0 == hwnd && g.1 == n.uid)
                            .map(|g| (g.2, g.3))
                            .unwrap_or((0, 0));
                        info!("yeni ikon: pid {pid}, uid {}, mesaj {msg}, eski bilgi {callback}", n.uid);
                        self.icons.push(TrayIcon {
                            hwnd,
                            uid: n.uid,
                            guid: guid_ok.then_some(n.guid),
                            callback,
                            hicon: HICON::default(),
                            own: None,
                            tip: String::new(),
                            version,
                            hidden: false,
                            pid,
                            name: String::new(),
                            icon_dirty: true,
                        });
                        self.icons.len() - 1
                    }
                };
                let icon = &mut self.icons[idx];
                // Explorer'ın listesinden gelen ikonun GUID'i ilk mesajda öğrenilir.
                if guid_ok && icon.guid.is_none() {
                    icon.guid = Some(n.guid);
                }
                if n.flags & NIF_MESSAGE != 0 {
                    icon.callback = n.callback;
                }
                if n.flags & NIF_ICON != 0 {
                    let theirs = HICON(n.hicon as usize as _);
                    icon.own = OwnIcon::copy(theirs);
                    icon.hicon = icon.own.as_ref().map_or(theirs, |o| o.0);
                    icon.icon_dirty = true;
                }
                if n.flags & NIF_TIP != 0 && has(std::mem::offset_of!(NotifyIconData32, tip) + 2) {
                    icon.tip = wstr(&n.tip);
                }
                if n.flags & NIF_STATE != 0 && has(std::mem::offset_of!(NotifyIconData32, state_mask) + 4)
                    && n.state_mask & NIS_HIDDEN != 0 {
                        icon.hidden = n.state & NIS_HIDDEN != 0;
                        info!("ikon gizli={}: pid {}", icon.hidden, icon.pid);
                    }
                if icon.name.is_empty() || n.flags & NIF_TIP != 0 {
                    icon.name = short_name(exe_description(icon.pid), &icon.tip);
                }
                let balloon = (n.flags & NIF_INFO != 0 && has(std::mem::offset_of!(NotifyIconData32, info_title) + 2))
                    .then(|| Balloon { title: wstr(&n.info_title), text: wstr(&n.info), app: icon.name.clone() })
                    .filter(|b| !b.text.is_empty());
                (true, balloon.map(Change::Balloon).unwrap_or(Change::Icons))
            }
            NIM_DELETE => match self.find(n, guid_ok) {
                Some(i) => {
                    let old = self.icons.remove(i);
                    self.deleted.retain(|d| d.2.elapsed() < DELETED_FOR);
                    self.deleted.push((old.hwnd, old.uid, std::time::Instant::now()));
                    info!("ikon silindi: {} (pid {})", old.name, old.pid);
                    if old.callback != 0 {
                        self.gone.retain(|g| !(g.0 == old.hwnd && g.1 == old.uid));
                        if self.gone.len() >= 32 {
                            self.gone.remove(0);
                        }
                        self.gone.push((old.hwnd, old.uid, old.callback, old.version));
                    }
                    (true, Change::Icons)
                }
                None => (false, Change::None),
            },
            NIM_SETVERSION => {
                let found = self.find(n, guid_ok);
                info!("ikon sürümü {} (bulundu {})", n.version_or_timeout, found.is_some());
                if let Some(i) = found {
                    self.icons[i].version = n.version_or_timeout;
                }
                (true, Change::None)
            }
            _ => (true, Change::None),
        }
    }

    /// Bir ikona tıklamayı uygulamanın istediği biçimde iletir.
    pub fn click(&self, i: usize, right: bool, at: (i32, i32)) {
        let Some(icon) = self.icons.get(i) else { return };
        if icon.callback == 0 {
            return;
        }
        unsafe {
            // Uygulama menüsünü/penceresini öne getirebilsin (son girdiyi biz aldık).
            // Süreci bilinmeyen ikonda herkese izin ver (0 geçersiz bir kimlik).
            let _ = AllowSetForegroundWindow(if icon.pid != 0 { icon.pid } else { ASFW_ANY });
            // Qt (ör. Prismatik) hep NOTIFYICON_VERSION_4 ister ve menüyü yalnızca
            // WM_CONTEXTMENU ile açar; sürüm bildirimini kaçırdıysak penceresinden tanı.
            let class = carlui_core::win::class_name(icon.hwnd);
            let v4 = icon.version >= 4 || (class.starts_with("Qt") && class.contains("TrayIconMessageWindow"));
            info!("tıklama: {} sınıf {class}, v4 {v4}", icon.name);
            let send = |m: u32| {
                let (wp, lp) = if v4 {
                    let pos = ((at.0 as u32 & 0xFFFF) | ((at.1 as u32 & 0xFFFF) << 16)) as usize;
                    (WPARAM(pos), LPARAM(((m & 0xFFFF) | ((icon.uid & 0xFFFF) << 16)) as isize))
                } else {
                    (WPARAM(icon.uid as usize), LPARAM(m as isize))
                };
                let _ = PostMessageW(icon.hwnd, icon.callback, wp, lp);
            };
            if right {
                send(WM_RBUTTONDOWN);
                send(WM_RBUTTONUP);
                if v4 {
                    send(WM_CONTEXTMENU);
                }
            } else {
                send(WM_LBUTTONDOWN);
                send(WM_LBUTTONUP);
                if v4 {
                    send(NIN_SELECT);
                }
            }
        }
    }

    pub fn log_summary(&self) {
        let names: Vec<&str> = self.icons.iter().filter(|i| !i.hidden).map(|i| i.name.as_str()).collect();
        info!("tepsi ikonları ({}): {}", names.len(), names.join(", "));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NID: usize = std::mem::size_of::<NotifyIconData32>();

    /// Shell'in göndereceği ham mesaj: imza + komut + yapının ilk `len` baytı.
    fn msg(cmd: u32, nid: &NotifyIconData32, len: usize) -> Vec<u8> {
        let mut v = TRAY_SIGNATURE.to_le_bytes().to_vec();
        v.extend_from_slice(&cmd.to_le_bytes());
        let raw = unsafe { std::slice::from_raw_parts(nid as *const _ as *const u8, NID) };
        v.extend_from_slice(&raw[..len.min(NID)]);
        v
    }

    fn nid(uid: u32, flags: u32) -> NotifyIconData32 {
        let mut n: NotifyIconData32 = unsafe { std::mem::zeroed() };
        n.cb_size = NID as u32;
        n.hwnd = 0x1234;
        n.uid = uid;
        n.flags = flags;
        n
    }

    fn host() -> Host {
        Host::new(HWND::default())
    }

    #[test]
    fn rejects_short_and_unsigned() {
        assert!(parse_tray(&[]).is_none());
        assert!(parse_tray(&[0u8; 31]).is_none());
        let mut v = msg(NIM_ADD, &nid(1, 0), NID);
        v[0] ^= 1;
        assert!(parse_tray(&v).is_none());
        let mut h = host();
        assert!(h.handle(1, &v).0.is_none());
        assert!(h.icons.is_empty());
    }

    #[test]
    fn add_tip_hide_delete() {
        let mut h = host();
        let mut n = nid(7, NIF_MESSAGE | NIF_TIP);
        n.callback = 0x8001;
        for (i, c) in "Merhaba".encode_utf16().enumerate() {
            n.tip[i] = c;
        }
        h.handle(1, &msg(NIM_ADD, &n, NID));
        assert_eq!(h.icons.len(), 1);
        assert_eq!(h.icons[0].tip, "Merhaba");
        assert_eq!(h.icons[0].callback, 0x8001);
        assert_eq!(h.icons[0].name, "Merhaba");

        let mut m = nid(7, NIF_STATE);
        m.state = NIS_HIDDEN;
        m.state_mask = NIS_HIDDEN;
        h.handle(1, &msg(NIM_MODIFY, &m, NID));
        assert_eq!(h.icons.len(), 1);
        assert!(h.icons[0].hidden);

        let (ok, _, fwd) = h.handle(1, &msg(NIM_DELETE, &nid(7, 0), NID));
        assert_eq!(ok, Some(LRESULT(1)));
        assert!(fwd);
        assert!(h.icons.is_empty());
    }

    /// Sil + mesajsız MODIFY ile geri gelen ikon eski mesaj kodunu korur.
    #[test]
    fn readded_icon_keeps_callback() {
        let mut h = host();
        let mut n = nid(3, NIF_MESSAGE);
        n.callback = 0x6002;
        h.handle(1, &msg(NIM_ADD, &n, NID));
        h.handle(1, &msg(NIM_DELETE, &nid(3, 0), NID));
        assert!(h.icons.is_empty());
        h.handle(1, &msg(NIM_MODIFY, &nid(3, NIF_ICON), NID));
        assert_eq!(h.icons.len(), 1);
        assert_eq!(h.icons[0].callback, 0x6002);
    }

    /// Explorer'ın listesi: eksik ikon eklenir, var olan çoğalmaz, yeni silinen geri gelmez.
    #[test]
    fn merges_missing_shell_icons() {
        let hwnd = unsafe { GetDesktopWindow() };
        let s = |uid| ShellIcon { hwnd: hwnd.0 as isize, uid, callback: 0x8001, version: 3, hicon: 0, hidden: false };
        let mut h = host();
        assert!(h.merge(&[s(1), s(2)]));
        assert!(!h.merge(&[s(1), s(2)]));
        assert_eq!(h.icons.len(), 2);
        assert_eq!((h.icons[0].callback, h.icons[0].version), (0x8001, 3));

        // Uygulamanın kendi mesajı aynı ikonu günceller.
        let mut n = nid(1, NIF_MESSAGE);
        n.hwnd = hwnd.0 as usize as u32;
        n.callback = 0x9000;
        h.handle(1, &msg(NIM_ADD, &n, NID));
        assert_eq!(h.icons.len(), 2);
        h.merge(&[s(1)]);
        assert_eq!(h.icons[0].callback, 0x9000);

        h.handle(1, &msg(NIM_DELETE, &n, NID));
        assert!(!h.merge(&[s(1)]));
        assert_eq!(h.icons.len(), 1);

        // Ölü pencere eklenmez.
        assert!(!h.merge(&[ShellIcon { hwnd: 0x7FFF_FFF1, ..s(5) }]));
    }

    #[test]
    fn short_struct_ignores_missing_fields() {
        // Yalnızca ilk 24 bayt (hicon'a kadar): ipucu, durum ve GUID okunmamalı.
        let mut h = host();
        let n = nid(3, NIF_TIP | NIF_STATE | NIF_GUID | NIF_INFO);
        h.handle(1, &msg(NIM_ADD, &n, 24));
        assert_eq!(h.icons.len(), 1);
        assert_eq!(h.icons[0].guid, None);
        assert_eq!(h.icons[0].tip, "");
        assert!(!h.icons[0].hidden);
    }

    #[test]
    fn balloon_and_version() {
        let mut h = host();
        let mut n = nid(9, NIF_INFO);
        for (i, c) in "Bitti".encode_utf16().enumerate() {
            n.info[i] = c;
        }
        assert!(matches!(h.handle(1, &msg(NIM_ADD, &n, NID)).1, Change::Balloon(b) if b.text == "Bitti"));
        let mut v = nid(9, 0);
        v.version_or_timeout = 4;
        h.handle(1, &msg(NIM_SETVERSION, &v, NID));
        assert_eq!(h.icons[0].version, 4);
    }

    #[test]
    fn get_rect_answers_anchor_and_is_not_forwarded() {
        let mut h = host();
        h.anchor = RECT { left: 10, top: 20, right: 30, bottom: 40 };
        let mut b = TRAY_SIGNATURE.to_le_bytes().to_vec();
        b.extend_from_slice(&1u32.to_le_bytes());
        b.resize(std::mem::size_of::<IconIdentifier32>(), 0);
        let (r, _, fwd) = h.handle(3, &b);
        assert_eq!(r, Some(LRESULT((10 | (20 << 16)) as isize)));
        assert!(!fwd);
        // Kısa sorgu: yanıt yok, explorer'a gider.
        assert!(h.handle(3, &b[..8]).0.is_none());
    }

    /// Rastgele baytlar (her uzunlukta, imzalı ya da değil) asla çökertmemeli.
    #[test]
    fn random_bytes_never_panic() {
        let mut s = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        let mut h = host();
        for _ in 0..2000 {
            let len = (next() % (NID as u64 + 64)) as usize;
            let mut v: Vec<u8> = (0..len).map(|_| next() as u8).collect();
            if len >= 8 && next() % 2 == 0 {
                v[..4].copy_from_slice(&TRAY_SIGNATURE.to_le_bytes());
                v[4..8].copy_from_slice(&((next() % 6) as u32).to_le_bytes());
            }
            let kind = (next() % 4) as usize;
            let _ = h.handle(kind, &v);
        }
    }
}
