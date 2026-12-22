//! Explorer'ın kendi tepsisindeki ikon listesini okur.
//!
//! `host` ikonları uygulamaların mesajlarından öğrenir ve yalnızca bellekte
//! tutar: bu modül yeniden başlayınca (kurulum, tema değişimi) "TaskbarCreated"
//! isteğine cevap vermeyen uygulamaların (Riot Vanguard) ikonu bizde kaybolur,
//! Windows'un tepsisinde ise durur. Burada o liste okunur, eksikler tamamlanır.
//!
//! Windows 10'da ikonlar iki araç çubuğunun düğmeleridir (görev çubuğundaki ve
//! gizli simgeler penceresindeki); düğmenin verisi ikonun sahibini gösterir. Bu
//! yapı belgelenmemiştir: okunan her değer denetlenir. Windows 11'de bu çubuklar
//! yoktur, liste boş döner ve yalnızca mesajlar kullanılır.

use carlui_core::win;
use std::{
    ffi::c_void,
    mem::size_of,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::{Diagnostics::Debug::ReadProcessMemory, Memory::*, Threading::*},
        UI::{
            Controls::{TBBUTTON, TBSTATE_HIDDEN, TB_BUTTONCOUNT, TB_GETBUTTON},
            WindowsAndMessaging::*,
        },
    },
};

/// Explorer'ın listesindeki bir ikon. Tutamaçlar iş parçacığı arasında sayı olarak taşınır.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShellIcon {
    pub hwnd: isize,
    pub uid: u32,
    pub callback: u32,
    pub version: u32,
    pub hicon: isize,
    pub hidden: bool,
}

static FOUND: Mutex<Vec<ShellIcon>> = Mutex::new(Vec::new());
static BUSY: AtomicBool = AtomicBool::new(false);

/// Düğme verisinin okunan baytı.
const DATA: usize = 32;
/// Bozuk bir sayıya karşı sınır.
const MAX_BUTTONS: usize = 256;

/// Listeyi arka planda okur, bitince `notify` penceresine `msg` gönderir (`take`
/// ile alınır). Süren bir okuma varsa yenisi başlamaz.
pub fn scan(notify: HWND, msg: u32) {
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    let notify = notify.0 as isize;
    let started = std::thread::Builder::new().name("tepsi-okuma".into()).spawn(move || {
        let list = read();
        if let Ok(mut f) = FOUND.lock() {
            *f = list;
        }
        BUSY.store(false, Ordering::Release);
        unsafe {
            let _ = PostMessageW(HWND(notify as _), msg, WPARAM(0), LPARAM(0));
        }
    });
    if started.is_err() {
        BUSY.store(false, Ordering::Release);
    }
}

pub fn take() -> Vec<ShellIcon> {
    FOUND.lock().map(|mut f| std::mem::take(&mut *f)).unwrap_or_default()
}

fn child(parent: HWND, class: PCWSTR) -> Option<HWND> {
    unsafe { FindWindowExW(parent, None, class, PCWSTR::null()) }.ok().filter(|h| !h.is_invalid())
}

fn pid_of(h: HWND) -> u32 {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
    }
    pid
}

/// Düğme verisi: pencere (8 bayt), uid, geri çağırma mesajı, bayraklar, bildirim sürümü, ikon (8 bayt).
fn parse(b: &[u8; DATA], hidden: bool) -> Option<ShellIcon> {
    let d = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    // Pencere ve ikon tutamaçlarının yalnızca alt 32 biti anlamlıdır.
    let icon = ShellIcon { hwnd: d(0) as isize, uid: d(8), callback: d(12), version: d(20), hicon: d(24) as isize, hidden };
    // Beklenmeyen değer: yapı bu Windows'ta farklı, güvenme.
    (icon.hwnd != 0 && icon.version <= 4 && icon.callback <= 0xFFFF).then_some(icon)
}

/// Explorer sürecinde ayrılmış, tek düğmelik bellek.
struct Remote {
    process: HANDLE,
    mem: *mut c_void,
    /// Explorer cevap vermedi: belleğe sonradan yazabilir, geri verilmez.
    leak: bool,
}

impl Remote {
    fn open(pid: u32) -> Option<Self> {
        unsafe {
            let process = OpenProcess(PROCESS_VM_OPERATION | PROCESS_VM_READ, false, pid).ok()?;
            let mem = VirtualAllocEx(process, None, size_of::<TBBUTTON>(), MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
            if mem.is_null() {
                let _ = CloseHandle(process);
                return None;
            }
            Some(Self { process, mem, leak: false })
        }
    }

    fn read<const N: usize>(&self, at: *const c_void) -> Option<[u8; N]> {
        let mut b = [0u8; N];
        let mut n = 0usize;
        unsafe { ReadProcessMemory(self.process, at, b.as_mut_ptr() as _, N, Some(&mut n)) }.ok()?;
        (n == N).then_some(b)
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        unsafe {
            if !self.leak {
                let _ = VirtualFreeEx(self.process, self.mem, 0, MEM_RELEASE);
            }
            let _ = CloseHandle(self.process);
        }
    }
}

/// Zaman aşımında `None`: explorer meşgulken beklenmez.
fn ask(bar: HWND, msg: u32, wp: usize, lp: isize) -> Option<usize> {
    let mut res = 0usize;
    let ok = unsafe { SendMessageTimeoutW(bar, msg, WPARAM(wp), LPARAM(lp), SMTO_ABORTIFHUNG, 1000, Some(&mut res)) };
    (ok.0 != 0).then_some(res)
}

fn read() -> Vec<ShellIcon> {
    let mut out = Vec::new();
    let Some(tray) = win::explorer_tray() else { return out };
    let pid = pid_of(tray);
    let bar = w!("ToolbarWindow32");
    let main = child(tray, w!("TrayNotifyWnd")).and_then(|n| child(n, w!("SysPager"))).and_then(|p| child(p, bar));
    let overflow = child(HWND::default(), w!("NotifyIconOverflowWindow")).filter(|&h| pid_of(h) == pid).and_then(|o| child(o, bar));
    let bars: Vec<HWND> = [main, overflow].into_iter().flatten().collect();
    if bars.is_empty() {
        return out;
    }
    let Some(mut remote) = Remote::open(pid) else { return out };
    for bar in bars {
        let Some(count) = ask(bar, TB_BUTTONCOUNT, 0, 0) else { return out };
        for i in 0..count.min(MAX_BUTTONS) {
            match ask(bar, TB_GETBUTTON, i, remote.mem as isize) {
                None => {
                    remote.leak = true;
                    return out;
                }
                // Liste okunurken kısaldı.
                Some(0) => break,
                Some(_) => {}
            }
            let Some(raw) = remote.read::<{ size_of::<TBBUTTON>() }>(remote.mem) else { continue };
            // SAFETY: raw tam TBBUTTON boyutunda; yapı yalnızca tam sayılardan oluşuyor.
            let button: TBBUTTON = unsafe { std::ptr::read_unaligned(raw.as_ptr() as *const TBBUTTON) };
            let hidden = button.fsState as u32 & TBSTATE_HIDDEN != 0;
            if let Some(icon) = remote.read::<DATA>(button.dwData as *const c_void).and_then(|d| parse(&d, hidden)) {
                // Explorer'ın kendi ikonları (ses, ağ, pil) mesajla zaten geliyor.
                if pid_of(HWND(icon.hwnd as _)) != pid {
                    out.push(icon);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows 10 19045'te NVIDIA ikonundan okunan gerçek veri.
    const NVIDIA: [u8; DATA] = [
        0x7E, 0, 3, 0, 0, 0, 0, 0, 0x1B, 4, 0, 0, 0, 0x0B, 0, 0, 0, 0, 0x40, 0, 3, 0, 0, 0, 0x7D, 1, 1, 0, 0, 0, 0, 0,
    ];

    #[test]
    fn parses_real_button_data() {
        let i = parse(&NVIDIA, false).unwrap();
        assert_eq!(i, ShellIcon { hwnd: 0x3007E, uid: 1051, callback: 2816, version: 3, hicon: 0x1017D, hidden: false });
    }

    #[test]
    fn rejects_unknown_layout() {
        assert!(parse(&[0; DATA], false).is_none());
        assert!(parse(&[0xFF; DATA], false).is_none());
        let mut b = NVIDIA;
        b[20] = 9;
        assert!(parse(&b, false).is_none());
    }

    /// Gerçek explorer listesi; masaüstü ister: `cargo test -p carlui-tray -- --ignored --nocapture live`.
    #[test]
    #[ignore]
    fn live_list() {
        let list = read();
        for i in &list {
            println!("{i:x?} sınıf {}", win::class_name(HWND(i.hwnd as _)));
        }
        assert!(list.iter().all(|i| unsafe { IsWindow(HWND(i.hwnd as _)).as_bool() }));
        assert!(!list.is_empty());
    }
}