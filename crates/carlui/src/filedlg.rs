//! Bu modül "Aç/Kaydet kutusunda dosyayı Carl Dosyalar'la seçmek" sorununu
//! çözüyor: herhangi bir uygulamanın dosya kutusu öne gelince onay düğmesinin
//! soluna küçük bir "Carl ile seç" düğmesi konur. Kutunun sürecine dokunulmaz;
//! düğme kutunun üstünde duran, odak almayan ayrı bir araç penceresidir ve
//! kutu öndeyken görünür. Tıklayınca `carlui-files --pick <kutu>` açılır;
//! seçilen yol kutunun dosya adı alanına yazılıp onaylanır.
//!
//! Doğrudan kipte düğmeye gerek kalmaz: kutu görünür görünmez gizlenir ve
//! seçici kendiliğinden açılır; seçici kapanınca kutuyu iptal eder ya da geri
//! gösterir (`filedlg::finish`).
//!
//! Kendi iş parçacığında, ekran başına DPI farkındalığıyla çalışır (kutunun
//! fiziksel koordinatlarıyla bire bir hizalanmak için).

use carlui_core::{filedlg, info, t, warn, win::class_name};
use std::{
    cell::{Cell, RefCell},
    sync::{
        atomic::{AtomicBool, AtomicIsize, Ordering},
        Once,
    },
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, Registry::*},
        UI::{
            Accessibility::*,
            HiDpi::*,
            Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT},
            WindowsAndMessaging::*,
        },
    },
};

static ON: AtomicBool = AtomicBool::new(false);
/// Kutu açılınca doğrudan seçiciyi aç.
static DIRECT: AtomicBool = AtomicBool::new(false);
static BTN: AtomicIsize = AtomicIsize::new(0);
static START: Once = Once::new();
const CLASS: PCWSTR = w!("CarlUI.PickButton");
const WM_APP_SYNC: u32 = WM_APP + 7;
const WM_MOUSELEAVE: u32 = 0x02A3;
/// Yeni görünen `#32770` pencerelerini yoklayan zamanlayıcı.
const T_PROBE: usize = 1;

thread_local! {
    /// Düğmenin bağlı olduğu kutu.
    static DLG: Cell<isize> = const { Cell::new(0) };
    /// Kutunun iş parçacığındaki konum değişikliği kancası.
    static LOC: Cell<isize> = const { Cell::new(0) };
    static HOT: Cell<bool> = const { Cell::new(false) };
    static DOWN: Cell<bool> = const { Cell::new(false) };
    /// Yeni görünen, henüz dosya kutusu olup olmadığı belli olmayan pencereler (pencere, kalan deneme).
    static PROBE: RefCell<Vec<(isize, u8)>> = const { RefCell::new(Vec::new()) };
    /// Seçicinin doğrudan açıldığı kutular (bir kutu için bir kez).
    static SEEN: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
}

/// Ayara göre açar/kapatır (ilk açılışta iş parçacığını başlatır).
pub fn sync(button: bool, direct: bool) {
    ON.store(button, Ordering::Relaxed);
    DIRECT.store(direct, Ordering::Relaxed);
    let on = button || direct;
    if on {
        START.call_once(|| {
            let _ = std::thread::Builder::new().name("filedlg".into()).spawn(run);
        });
    }
    let b = BTN.load(Ordering::Relaxed);
    if b != 0 {
        unsafe {
            let _ = PostMessageW(HWND(b as _), WM_APP_SYNC, WPARAM(0), LPARAM(0));
        }
    }
}

fn run() {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let Ok(inst) = GetModuleHandleW(None) else { return };
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: inst.into(),
            lpszClassName: CLASS,
            hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(),
            ..Default::default()
        });
        let Ok(hwnd) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, CLASS, w!("Carl ile seç"), WS_POPUP, 0, 0, 0, 0, None, None, inst, None) else {
            warn!("filedlg: düğme penceresi açılamadı");
            return;
        };
        BTN.store(hwnd.0 as isize, Ordering::Relaxed);
        let hook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        // Öne gelmeden açılan kutular için (ör. arka plandaki bir uygulamanın kutusu).
        let show = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(on_show), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        check(GetForegroundWindow());
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = UnhookWinEvent(hook);
        let _ = UnhookWinEvent(show);
    }
}

fn btn() -> HWND {
    HWND(BTN.load(Ordering::Relaxed) as _)
}

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, hwnd: HWND, _: i32, _: i32, _: u32, _: u32) {
    check(hwnd);
}

unsafe extern "system" fn on_show(_: HWINEVENTHOOK, _: u32, hwnd: HWND, id_object: i32, id_child: i32, _: u32, _: u32) {
    if !(ON.load(Ordering::Relaxed) || DIRECT.load(Ordering::Relaxed)) || id_object != OBJID_WINDOW.0 || id_child != 0 || hwnd.is_invalid() || class_name(hwnd) != "#32770" {
        return;
    }
    // Kutunun alt pencereleri görünme anında tamamlanmamış olabilir: birkaç kez yokla.
    PROBE.with_borrow_mut(|p| {
        if !p.iter().any(|(h, _)| *h == hwnd.0 as isize) {
            p.push((hwnd.0 as isize, 10));
        }
    });
    let _ = SetTimer(btn(), T_PROBE, 100, None);
}

/// Bekleyen pencereleri yoklar; dosya kutusu çıkanlarda seçiciyi açar.
fn probe() {
    let found: Vec<isize> = PROBE.with_borrow_mut(|p| {
        let mut out = Vec::new();
        p.retain_mut(|(h, left)| {
            let w = HWND(*h as _);
            if !unsafe { IsWindow(w).as_bool() } {
                return false;
            }
            if filedlg::is_file_dialog(w) {
                out.push(*h);
                return false;
            }
            *left -= 1;
            *left > 0
        });
        out
    });
    if PROBE.with_borrow(|p| p.is_empty()) {
        unsafe {
            let _ = KillTimer(btn(), T_PROBE);
        }
    }
    for h in found {
        direct(HWND(h as _));
    }
    // Gizlenip geri gösterilen kutu öne gelme olayı üretmeyebilir; düğmeyi burada da bağla.
    check(unsafe { GetForegroundWindow() });
}

/// Doğrudan kip: kutuyu gizleyip seçiciyi açar (her kutu için bir kez; kullanıcı
/// "Windows kutusu"na dönerse kutu bir daha gizlenmez).
fn direct(dlg: HWND) {
    if !DIRECT.load(Ordering::Relaxed) {
        return;
    }
    let first = SEEN.with_borrow_mut(|s| {
        s.retain(|h| unsafe { IsWindow(HWND(*h as _)).as_bool() });
        if s.contains(&(dlg.0 as isize)) {
            false
        } else {
            s.push(dlg.0 as isize);
            true
        }
    });
    if first {
        filedlg::hide(dlg);
        if DLG.get() == dlg.0 as isize {
            let _ = unsafe { ShowWindow(btn(), SW_HIDE) };
        }
        launch(dlg);
    }
}

unsafe extern "system" fn on_location(_: HWINEVENTHOOK, _: u32, hwnd: HWND, id_object: i32, id_child: i32, _: u32, _: u32) {
    if id_object == OBJID_WINDOW.0 && id_child == 0 && hwnd.0 as isize == DLG.get() {
        place();
    }
}

/// Öne gelen pencere bir dosya kutusuysa düğmeyi ona bağla, değilse gizle.
fn check(fg: HWND) {
    let is_dlg = !fg.is_invalid() && (ON.load(Ordering::Relaxed) || DIRECT.load(Ordering::Relaxed)) && filedlg::is_file_dialog(fg);
    if is_dlg {
        direct(fg);
    }
    let dlg = if is_dlg && ON.load(Ordering::Relaxed) && unsafe { IsWindowVisible(fg).as_bool() } { fg } else { HWND::default() };
    if dlg.0 as isize == DLG.get() {
        if !dlg.is_invalid() {
            place();
        }
        return;
    }
    unsafe {
        let old = LOC.replace(0);
        if old != 0 {
            let _ = UnhookWinEvent(HWINEVENTHOOK(old as _));
        }
        DLG.set(dlg.0 as isize);
        if dlg.is_invalid() {
            let _ = ShowWindow(btn(), SW_HIDE);
            return;
        }
        let mut pid = 0;
        let tid = GetWindowThreadProcessId(dlg, Some(&mut pid));
        let h = SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(on_location), pid, tid, WINEVENT_OUTOFCONTEXT);
        LOC.set(h.0 as isize);
    }
    place();
}

fn label() -> &'static str {
    t!("Carl ile seç", "Pick with Carl")
}

fn font(dpi: u32) -> HFONT {
    let h = -(9 * dpi as i32 / 72);
    unsafe { CreateFontW(h, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET.0 as u32, OUT_DEFAULT_PRECIS.0 as u32, CLIP_DEFAULT_PRECIS.0 as u32, CLEARTYPE_QUALITY.0 as u32, 0, w!("Segoe UI")) }
}

fn glyph_font(dpi: u32) -> HFONT {
    let h = -(10 * dpi as i32 / 72);
    unsafe { CreateFontW(h, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET.0 as u32, OUT_DEFAULT_PRECIS.0 as u32, CLIP_DEFAULT_PRECIS.0 as u32, CLEARTYPE_QUALITY.0 as u32, 0, w!("Segoe MDL2 Assets")) }
}

fn text_width(dpi: u32) -> i32 {
    unsafe {
        let dc = GetDC(None);
        let f = font(dpi);
        let old = SelectObject(dc, f);
        let mut s = SIZE::default();
        let w: Vec<u16> = label().encode_utf16().collect();
        let _ = GetTextExtentPoint32W(dc, &w, &mut s);
        SelectObject(dc, old);
        let _ = DeleteObject(f);
        ReleaseDC(None, dc);
        s.cx
    }
}

/// Düğmeyi kutunun onay düğmesinin soluna, aynı yükseklikte yerleştirir.
fn place() {
    let dlg = HWND(DLG.get() as _);
    let b = btn();
    unsafe {
        let ok = filedlg::ok_button(dlg);
        let mut r = RECT::default();
        if IsIconic(dlg).as_bool() || ok.is_none() || GetWindowRect(ok.unwrap_or_default(), &mut r).is_err() {
            let _ = ShowWindow(b, SW_HIDE);
            return;
        }
        let dpi = GetDpiForWindow(dlg).max(96);
        let s = |v: i32| v * dpi as i32 / 96;
        let w = text_width(dpi) + s(42);
        let h = r.bottom - r.top;
        let x = r.left - s(10) - w;
        let _ = SetWindowPos(b, HWND_TOPMOST, x, r.top, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let _ = InvalidateRect(b, None, true);
    }
}

fn dark() -> bool {
    let mut v = 1u32;
    let mut size = 4u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as _), Some(&mut size)) };
    r.is_ok() && v == 0
}

fn paint(hwnd: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let dpi = GetDpiForWindow(hwnd).max(96);
        let s = |v: i32| v * dpi as i32 / 96;
        let (hot, down) = (HOT.get(), DOWN.get());
        let rgb = |c: u32| COLORREF(((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF));
        let (bg, border, fg, accent) = if dark() {
            (if down { 0x1A1A1A } else if hot { 0x454545 } else { 0x333333 }, if hot { 0x0078D7 } else { 0x9B9B9B }, 0xFFFFFF, 0x4CC2FF)
        } else {
            (if down { 0xCCE4F7 } else if hot { 0xE5F1FB } else { 0xE1E1E1 }, if hot { 0x0078D7 } else { 0xADADAD }, 0x000000, 0x0067C0)
        };
        let brush = CreateSolidBrush(rgb(bg));
        FillRect(dc, &rc, brush);
        let _ = DeleteObject(brush);
        let pen = CreateSolidBrush(rgb(border));
        FrameRect(dc, &rc, pen);
        let _ = DeleteObject(pen);
        SetBkMode(dc, TRANSPARENT);
        // Klasör simgesi + yazı.
        let g = glyph_font(dpi);
        let old = SelectObject(dc, g);
        SetTextColor(dc, rgb(accent));
        let mut gr = RECT { left: rc.left + s(9), top: rc.top, right: rc.left + s(29), bottom: rc.bottom };
        let mut gw: Vec<u16> = "\u{E8B7}".encode_utf16().collect();
        DrawTextW(dc, &mut gw, &mut gr, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        let f = font(dpi);
        SelectObject(dc, f);
        let _ = DeleteObject(g);
        SetTextColor(dc, rgb(fg));
        let mut tr = RECT { left: rc.left + s(31), top: rc.top, right: rc.right - s(4), bottom: rc.bottom };
        let mut tw: Vec<u16> = label().encode_utf16().collect();
        DrawTextW(dc, &mut tw, &mut tr, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(dc, old);
        let _ = DeleteObject(f);
        let _ = EndPaint(hwnd, &ps);
    }
}

fn launch(dlg: HWND) {
    let dlg = dlg.0 as isize;
    if dlg == 0 {
        return;
    }
    let exe = carlui_core::paths::sibling_exe("carlui-files.exe");
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    match std::process::Command::new(&exe).arg("--pick").arg(dlg.to_string()).spawn() {
        Ok(_) => info!("filedlg: Carl Dosyalar seçici açıldı"),
        Err(e) => warn!("filedlg: {} açılamadı: {e}", exe.display()),
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !HOT.replace(true) {
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            HOT.set(false);
            DOWN.set(false);
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            DOWN.set(true);
            SetCapture(hwnd);
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let was = DOWN.replace(false);
            let _ = ReleaseCapture();
            let _ = InvalidateRect(hwnd, None, false);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let (x, y) = ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
            if was && x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom {
                launch(HWND(DLG.get() as _));
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == T_PROBE => {
            probe();
            LRESULT(0)
        }
        WM_APP_SYNC => {
            check(GetForegroundWindow());
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
