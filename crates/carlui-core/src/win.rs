//! Birden çok modülün ihtiyaç duyduğu küçük Win32 yardımcıları.

use windows::{
    core::*,
    Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*},
};

/// Pencereyi öne getirip klavyeyi ona verir. Windows bunu her zaman izin
/// vermez; izin yoksa önce kendimize atanmamış bir tuş göndeririz (son girdi
/// bizden gelmiş sayılır), o da olmazsa öndeki pencerenin girdisine bağlanırız.
pub fn force_foreground(hwnd: HWND) {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let key = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } },
    };
    unsafe {
        // Özel (exclusive) tam ekran oyunda yalnızca Windows'un kendi izniyle
        // denenir: sahte tuş, girdi bağlama ve Alt hilesi oyunu küçültüp arkaya
        // atar (oyundan atılma). Kenarlıksız (borderless) oyun bir penceredir:
        // klavye CarlUI'ye geçebilir, yoksa açılan menüye/aramaya yazılamaz.
        // Orada yalnızca Alt hilesi atlanır (oyun Alt'ı görebilir).
        let others = GetForegroundWindow() != hwnd;
        // Windows "özel tam ekran" demeyi oyun arkada kaldıktan sonra da sürdürebilir.
        let exclusive = others && exclusive_fullscreen() && !surely_not_game(GetForegroundWindow());
        let game = others && (exclusive || window_like_game(GetForegroundWindow()));
        if SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd {
            let _ = SetFocus(hwnd);
            return;
        }
        if exclusive {
            crate::info!("öne getirme atlandı: özel tam ekran oyun önde ({})", class_name(hwnd));
            return;
        }
        SendInput(&[key(false), key(true)], std::mem::size_of::<INPUT>() as i32);
        if !(SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd) {
            let fg = GetForegroundWindow();
            let ft = GetWindowThreadProcessId(fg, None);
            let me = GetCurrentThreadId();
            if ft != 0 && ft != me && AttachThreadInput(me, ft, true).as_bool() {
                let _ = BringWindowToTop(hwnd);
                let _ = SetForegroundWindow(hwnd);
                let _ = AttachThreadInput(me, ft, false);
            }
        }
        if GetForegroundWindow() != hwnd && !game {
            // Son çare: Alt basılıyken Windows öne geçişe izin verir. Alt
            // bırakılmadan araya atanmamış tuş girer ki pencere menüye geçmesin.
            let alt = |up: bool| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_MENU, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } },
            };
            SendInput(&[alt(false)], std::mem::size_of::<INPUT>() as i32);
            let _ = SetForegroundWindow(hwnd);
            SendInput(&[key(false), key(true), alt(true)], std::mem::size_of::<INPUT>() as i32);
        }
        let _ = SetFocus(hwnd);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Monitor {
    pub handle: HMONITOR,
    /// Monitörün tamamı (fiziksel piksel).
    pub rect: RECT,
    /// Çalışma alanı (görev çubuğu hariç).
    pub work: RECT,
    pub primary: bool,
}

/// Pencerenin bulunduğu monitörün aygıt adı (`\\.\DISPLAY1`). Süreçler farklı
/// DPI farkındalığında olabildiği için monitörler dikdörtgenle değil adla karşılaştırılır.
pub fn monitor_name(hwnd: HWND) -> String {
    device_name(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) })
}

/// Monitörün aygıt adı (ör. `\\.\DISPLAY1`); `monitor_name` ile karşılaştırılabilir.
pub fn device_name(mon: HMONITOR) -> String {
    unsafe {
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(mon, &mut mi as *mut MONITORINFOEXW as *mut MONITORINFO).as_bool() {
            return String::new();
        }
        let n = mi.szDevice.iter().position(|&c| c == 0).unwrap_or(mi.szDevice.len());
        String::from_utf16_lossy(&mi.szDevice[..n])
    }
}

/// Tam ekran olayı bu pencerenin monitöründe mi? (Monitör bildirilmemişse evet.)
pub fn fullscreen_here(hwnd: HWND, monitor: &str) -> bool {
    monitor.is_empty() || monitor_name(hwnd) == monitor
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn cb(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: data, EnumDisplayMonitors'a verilen `&mut list`; geri çağrı
        // yalnızca o çağrı süresince ve aynı iş parçacığında çalışır.
        let list = &mut *(data.0 as *mut Vec<Monitor>);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(h, &mut info).as_bool() {
            list.push(Monitor {
                handle: h,
                rect: info.rcMonitor,
                work: info.rcWork,
                primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
        }
        TRUE
    }
    let mut list: Vec<Monitor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut list as *mut _ as isize));
    }
    list
}

pub fn primary_monitor() -> Option<Monitor> {
    let all = monitors();
    all.iter().find(|m| m.primary).copied().or_else(|| all.first().copied())
}

/// Belirli bir sınıf adına sahip tüm üst düzey pencereler.
pub fn top_windows_of_class(class: &str) -> Vec<HWND> {
    let class = HSTRING::from(class);
    let mut out = Vec::new();
    let mut after = HWND::default();
    unsafe {
        while let Ok(h) = FindWindowExW(HWND::default(), after, &class, PCWSTR::null()) {
            if h.is_invalid() {
                break;
            }
            out.push(h);
            after = h;
        }
    }
    out
}

pub fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Pencere explorer.exe sürecine mi ait?
pub fn is_explorer_window(hwnd: HWND) -> bool {
    window_exe(hwnd).ends_with("\\explorer.exe")
}

/// Kullanıcının İndirilenler klasörü (taşınmışsa yeni yeri).
pub fn downloads_dir() -> Option<std::path::PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KNOWN_FOLDER_FLAG};
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Downloads, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        s.map(std::path::PathBuf::from)
    }
}

/// Kullanıcının Videolar klasörü (taşınmışsa yeni yeri).
pub fn videos_dir() -> Option<std::path::PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Videos, SHGetKnownFolderPath, KNOWN_FOLDER_FLAG};
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Videos, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        s.map(std::path::PathBuf::from)
    }
}

/// Dock yığını için klasör: hazır ad ("desktop", "documents", "pictures",
/// "music", "videos", "downloads") ya da tam yol. Bulunamazsa None.
pub fn stack_dir(name: &str) -> Option<std::path::PathBuf> {
    use windows::Win32::UI::Shell::*;
    let id = match name {
        "desktop" => &FOLDERID_Desktop,
        "documents" => &FOLDERID_Documents,
        "pictures" => &FOLDERID_Pictures,
        "music" => &FOLDERID_Music,
        "videos" => &FOLDERID_Videos,
        "downloads" => &FOLDERID_Downloads,
        _ => {
            let p = std::path::PathBuf::from(crate::config::expand_env(name));
            return p.is_dir().then_some(p);
        }
    };
    unsafe {
        let p = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        s.map(std::path::PathBuf::from)
    }
}

/// Pencerenin sürecinin exe yolu, küçük harfle (erişilemezse boş).
pub fn window_exe(hwnd: HWND) -> String {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    process_exe(pid)
}

/// Sürecin exe yolu (küçük harf); açılamazsa boş.
pub fn process_exe(pid: u32) -> String {
    use windows::Win32::System::Threading::*;
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if ok { String::from_utf16_lossy(&buf[..len as usize]).to_lowercase() } else { String::new() }
    }
}

/// Carl Vault'un konuştuğu tarayıcılar (exe adı, küçük harf).
pub const BROWSERS: [&str; 9] = ["firefox.exe", "chrome.exe", "msedge.exe", "brave.exe", "opera.exe", "vivaldi.exe", "librewolf.exe", "waterfox.exe", "zen.exe"];

/// Exe adı (ör. `chrome.exe`) ya da tam yolu bilinen bir tarayıcının mı.
pub fn is_browser(exe: &str) -> bool {
    let name = exe.rsplit('\\').next().unwrap_or_default().to_ascii_lowercase();
    BROWSERS.contains(&name.as_str())
}

/// Exe yolundan uygulama anahtarı (Carl Vault'un `app://<anahtar>` bağı):
/// dosya adı küçük harf, uzantısız; sondaki "webhelper"/"helper" atılır
/// (`steamwebhelper.exe` → `steam`). Yalnızca harf, rakam, `-`, `_`, `.`.
pub fn app_key_of(exe: &str) -> String {
    let name = exe.rsplit(['\\', '/']).next().unwrap_or_default().to_ascii_lowercase();
    let stem = name.strip_suffix(".exe").unwrap_or(&name);
    let stem = stem.strip_suffix("webhelper").or_else(|| stem.strip_suffix("helper")).filter(|s| !s.is_empty()).unwrap_or(stem);
    stem.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).collect()
}

/// Pencerenin uygulama anahtarı (`app_key_of`); erişilemezse boş.
pub fn app_key(hwnd: HWND) -> String {
    let exe = window_exe(hwnd);
    if exe.is_empty() { String::new() } else { app_key_of(&exe) }
}

/// Pencere Chromium/CEF/Electron içeriği mi (Steam, Discord, Epic…). Bunların
/// giriş kutuları erişilebilirlik ağacında görünmez; kasa "kör" yazar.
pub fn is_chromium_window(hwnd: HWND) -> bool {
    if class_name(hwnd).starts_with("Chrome_WidgetWin") {
        return true;
    }
    unsafe extern "system" fn each(child: HWND, found: LPARAM) -> BOOL {
        let c = class_name(child);
        if c == "Chrome_RenderWidgetHostHWND" || c == "CefBrowserWindow" || c.starts_with("Chrome_WidgetWin") {
            // SAFETY: found, EnumChildWindows'a verilen `&mut found`; çağrı süresince geçerli.
            *(found.0 as *mut bool) = true;
            return false.into();
        }
        true.into()
    }
    let mut found = false;
    unsafe {
        let _ = EnumChildWindows(hwnd, Some(each), LPARAM(&mut found as *mut bool as isize));
    }
    found
}

/// Uygulama anahtarının görünen adı (`steam` → `Steam`).
pub fn app_display(key: &str) -> String {
    let mut c = key.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// Bu makinedeki bir IPv4 TCP bağlantısının istemci tarafındaki süreç.
/// Sunucu (`server_port`) kabul ettiği bağlantının karşı ucunu (`peer`) verir;
/// Windows'un bağlantı tablosunda yerel ucu `peer`, uzak ucu sunucu olan satırın
/// sahibi döner. Bulunamazsa None.
pub fn tcp_client_pid(peer: std::net::SocketAddrV4, server_port: u16) -> Option<u32> {
    use windows::Win32::NetworkManagement::IpHelper::*;
    const AF_INET: u32 = 2;
    // Tablo bayt sırası: adres ağ sırasında, port alt 16 bitte ağ sırasında.
    let addr = u32::from_ne_bytes(peer.ip().octets());
    let port = |p: u16| p.to_be() as u32;
    unsafe {
        let mut size = 0u32;
        let _ = GetExtendedTcpTable(None, &mut size, false, AF_INET, TCP_TABLE_OWNER_PID_CONNECTIONS, 0);
        for _ in 0..4 {
            // u32 hizasında tampon (satırlar u32 alanlı).
            let mut buf = vec![0u32; (size as usize).div_ceil(4) + 16];
            size = (buf.len() * 4) as u32;
            let r = GetExtendedTcpTable(Some(buf.as_mut_ptr() as _), &mut size, false, AF_INET, TCP_TABLE_OWNER_PID_CONNECTIONS, 0);
            if r == ERROR_INSUFFICIENT_BUFFER.0 {
                continue;
            }
            if r != 0 {
                return None;
            }
            // SAFETY: çağrı başarılı, yani tampon başında geçerli bir tablo var;
            // tampon u32 hizalı (yapının hizası). dwNumEntries satırı Windows'un
            // yazdığı `size` bayta sığar, tampon da en az o kadar.
            let t = &*(buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID);
            let rows = std::slice::from_raw_parts(t.table.as_ptr(), t.dwNumEntries as usize);
            return rows
                .iter()
                .find(|r| r.dwLocalAddr == addr && (r.dwLocalPort & 0xFFFF) == port(peer.port()) && (r.dwRemotePort & 0xFFFF) == port(server_port))
                .map(|r| r.dwOwningPid);
        }
        None
    }
}

/// Tarayıcı / video oynatıcı / sistem uygulaması mı? Bunların tam ekranı (video,
/// sunum) oyun sayılmaz; kısayollar çalışmaya devam eder.
pub fn is_media_window(hwnd: HWND) -> bool {
    const EXES: [&str; 18] = [
        "firefox.exe", "chrome.exe", "msedge.exe", "brave.exe", "opera.exe", "vivaldi.exe", "zen.exe", "librewolf.exe",
        "vlc.exe", "mpv.exe", "mpc-hc64.exe", "mpc-be64.exe", "potplayermini64.exe", "wmplayer.exe", "microsoft.media.player.exe",
        "applicationframehost.exe", "powerpnt.exe", "explorer.exe",
    ];
    let exe = window_exe(hwnd);
    let name = exe.rsplit('\\').next().unwrap_or("");
    EXES.contains(&name) || matches!(class_name(hwnd).as_str(), "MozillaWindowClass" | "Chrome_WidgetWin_1")
}

/// Explorer'ın gerçek `Shell_TrayWnd` penceresi (tray modülününki değil).
pub fn explorer_tray() -> Option<HWND> {
    top_windows_of_class("Shell_TrayWnd").into_iter().find(|&h| is_explorer_window(h))
}

/// Adadaki aramayı aç/kapat isteği (dock'tan: Windows tuşu ya da Başlat/Ara düğmesi).
pub const WM_CARLUI_SEARCH: u32 = WM_APP + 40;
pub const ISLAND_CLASS: PCWSTR = w!("CarlUI.Island");

/// Adaya "aramayı aç/kapat" der. Ada çalışmıyorsa false.
pub fn toggle_search() -> bool {
    post_island(0)
}

/// Adaya "pano geçmişini aç/kapat" der (WM_CARLUI_SEARCH, wParam = 1).
pub fn toggle_clip() -> bool {
    post_island_with(1, 0)
}

/// Adaya "ekrandaki yazıyı seç" der (WM_CARLUI_SEARCH, wParam = 3).
pub fn text_select() -> bool {
    post_island_with(3, 0)
}

/// Aramayı açar (açıksa kapatmaz) ve ilk harfi kutuya yazar: Win menüsünde
/// yazmaya başlayınca harf kaybolmasın (wParam = 2, lParam = UTF-16 karakter).
pub fn search_with(c: u16) -> bool {
    post_island_with(2, c as isize)
}

fn post_island(what: usize) -> bool {
    post_island_with(what, 0)
}

fn post_island_with(what: usize, data: isize) -> bool {
    unsafe {
        match FindWindowW(ISLAND_CLASS, PCWSTR::null()) {
            Ok(h) if !h.is_invalid() => {
                // Bu süreç girdiyi aldığı için adanın öne gelmesine izin verebilir.
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                PostMessageW(h, WM_CARLUI_SEARCH, WPARAM(what), LPARAM(data)).is_ok()
            }
            _ => false,
        }
    }
}

/// Win menüsünü aç/kapat isteği (dock'tan: Windows tuşu ya da Başlat düğmesi).
pub const WM_CARLUI_START: u32 = WM_APP + 41;
pub const START_CLASS: PCWSTR = w!("CarlUI.Start");

/// Win menüsüne "aç/kapat" der. Menü çalışmıyorsa false.
pub fn toggle_start() -> bool {
    unsafe {
        match FindWindowW(START_CLASS, PCWSTR::null()) {
            Ok(h) if !h.is_invalid() => {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                PostMessageW(h, WM_CARLUI_START, WPARAM(0), LPARAM(0)).is_ok()
            }
            _ => false,
        }
    }
}

/// Dock'a "Win menüsü açık: görün ve yerinde kal" (wParam 1) / "kapandı" (0).
pub const WM_CARLUI_DOCK_HOLD: u32 = WM_APP + 42;

pub fn dock_hold(on: bool) {
    unsafe {
        if let Ok(h) = FindWindowW(w!("CarlUI.Dock"), PCWSTR::null()) {
            if !h.is_invalid() {
                let _ = PostMessageW(h, WM_CARLUI_DOCK_HOLD, WPARAM(on as usize), LPARAM(0));
            }
        }
    }
}

/// Kayıtlı pencere mesajı (ör. "TaskbarCreated").
pub fn registered_message(name: &str) -> u32 {
    unsafe { RegisterWindowMessageW(&HSTRING::from(name)) }
}

/// Şu an öndeki pencere tam ekran bir oyun/uygulama mı? (Özel tam ekran D3D ya da
/// monitörü çerçevesiz kaplayan pencere.)
pub fn game_in_front() -> bool {
    exclusive_fullscreen() || window_like_game(unsafe { GetForegroundWindow() })
}

/// Windows'a göre özel (exclusive) tam ekran D3D çalışıyor mu? Kenarlıksız
/// pencere modundaki oyunlar burada `false` döner.
pub fn exclusive_fullscreen() -> bool {
    use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|q| q == QUNS_RUNNING_D3D_FULL_SCREEN)
}

#[link(name = "gdi32")]
extern "system" {
    /// Bir süreç ekranı özel olarak ele geçirmiş mi (gerçek tam ekran, d3dkmthk.h)?
    fn D3DKMTCheckExclusiveOwnership() -> u8;
}

/// Bu oyun ekranı ele geçirmiş mi (özel tam ekran)? Bu kipte oyunun üstünde
/// beliren her saydam olmayan pencere (ses göstergesi bile) Windows'un oyunu tam
/// ekrandan düşürmesine, oyunun da küçülüp arkaya geçmesine yol açar. İki iz: ekran
/// kartında özel sahiplik ya da pencerenin monitöründe çözünürlüğün / yenileme
/// hızının masaüstü ayarından farklı olması (oyun kipi değiştirmiş).
pub fn owns_display(hwnd: HWND) -> bool {
    unsafe {
        if D3DKMTCheckExclusiveOwnership() != 0 {
            return true;
        }
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(mon, &mut mi as *mut _ as *mut MONITORINFO).as_bool() {
            return false;
        }
        let dev = PCWSTR(mi.szDevice.as_ptr());
        let mode = |which| {
            let mut d = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
            EnumDisplaySettingsW(dev, which, &mut d).as_bool().then_some((d.dmPelsWidth, d.dmPelsHeight, d.dmDisplayFrequency))
        };
        matches!((mode(ENUM_CURRENT_SETTINGS), mode(ENUM_REGISTRY_SETTINGS)), (Some(now), Some(desk)) if now != desk)
    }
}

/// Bu pencere ekranı ele geçirmiş OLABİLİR mi? Windows özel tam ekranı her
/// zaman bildirmez (ölçüldü: DXGI oyununda "hayır" diyor); o oyunların ortak izi
/// monitörü kaplayan, üstte duran bir penceredir. Bazı kenarlıksız oyunlar da
/// üstte durur, yani `true` kesin bilgi değildir.
pub fn maybe_exclusive(hwnd: HWND) -> bool {
    let class = class_name(hwnd);
    if hwnd.is_invalid() || class.starts_with("CarlUI.") || matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow") {
        return false;
    }
    unsafe {
        let mut r = RECT::default();
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetWindowRect(hwnd, &mut r).is_err() || !GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
            return false;
        }
        let m = mi.rcMonitor;
        let covers = r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom;
        let topmost = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
        covers && (topmost || exclusive_fullscreen() || owns_display(hwnd))
    }
}

/// Pencere geçişi, Alt+Tab ekranı ya da Başlat/arama yüzeyi mi? Öne gelmeleri
/// ne oyuna girmek ne de oyundan çıkmak demektir.
pub fn passing_surface(hwnd: HWND) -> bool {
    matches!(
        class_name(hwnd).as_str(),
        "" | "Windows.UI.Core.CoreWindow" | "ForegroundStaging" | "MultitaskingViewFrame" | "XamlExplorerHostIslandWindow" | "TaskSwitcherWnd" | "Shell_SystemDim"
    )
}

/// Öndeki bu pencere kesin olarak oyun değil mi (masaüstü, sıradan bir pencere)?
/// Emin olunamayan yüzeylerde `false`.
pub fn surely_not_game(hwnd: HWND) -> bool {
    !hwnd.is_invalid() && !passing_surface(hwnd) && !window_like_game(hwnd)
}

/// Bu pencere tam ekran bir oyun/uygulama penceresine benziyor mu? Monitörünü
/// çerçevesiz (başlıksız) kaplıyor; kabuk, CarlUI ya da tarayıcı/oynatıcı değil.
/// Windows'un özel tam ekran durumuna bakmaz (o pencereye değil ekrana aittir).
pub fn window_like_game(hwnd: HWND) -> bool {
    unsafe {
        let class = class_name(hwnd);
        if hwnd.is_invalid() || matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "CarlUI.Island" | "CarlUI.Host") {
            return false;
        }
        // Tarayıcıda / oynatıcıda tam ekran video oyun değildir.
        if is_media_window(hwnd) {
            return false;
        }
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd, &mut r);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi);
        let covers = |m: RECT| r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom;
        // Oyun motoru penceresi (Minecraft'ın GLFW'si, Unity, Unreal, SDL …) büyütülmüş
        // ya da ekranı kaplıyorsa başlık çubuğu olsa da oyundur: "kenarlıksız pencere"
        // modu bazı oyunlarda başlık stilini korur.
        // Ayarlardaki oyun listesindeki programlar da aynı kuralla oyundur.
        let fills = IsZoomed(hwnd).as_bool() || covers(mi.rcWork);
        if fills && (is_engine_class(&class) || crate::game_apps::is_listed(&window_exe(hwnd))) {
            return true;
        }
        if GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0 {
            return false;
        }
        covers(mi.rcMonitor)
    }
}

/// Oyun motorlarının pencere sınıfları (yalnızca oyunlar kullanır).
pub fn is_engine_class(class: &str) -> bool {
    matches!(class, "GLFW30" | "LWJGL" | "SDL_app" | "UnityWndClass" | "UnrealWindow" | "Valve001" | "CryENGINE" | "LaunchUnrealUWindowsClient")
}

/// Kilitli bir pano belleğindeki (`GlobalLock`) UTF-16 metnin uzunluğu: ilk
/// NUL'a kadar, ama bellek bloğunun (`GlobalSize`) ve `cap`'in dışına çıkmadan.
/// Sonunda NUL olmayan (bozuk) pano verisi böylece bloğun dışını okutmaz.
///
/// # Safety
/// `p`, `g` bloğunun `GlobalLock` ile alınmış ve hâlâ kilitli başlangıcı olmalı.
pub unsafe fn global_wide_len(g: windows::Win32::Foundation::HGLOBAL, p: *const u16, cap: usize) -> usize {
    let max = (windows::Win32::System::Memory::GlobalSize(g) / 2).min(cap);
    let mut n = 0;
    while n < max && *p.add(n) != 0 {
        n += 1;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browsers() {
        assert!(is_browser("chrome.exe"));
        assert!(is_browser(r"c:\program files\mozilla firefox\firefox.exe"));
        assert!(is_browser("MSEDGE.EXE"));
        assert!(!is_browser("powershell.exe"));
        assert!(!is_browser(r"c:\temp\chrome.exe.evil"));
    }

    #[test]
    fn app_keys() {
        assert_eq!(app_key_of(r"c:\program files (x86)\steam\bin\cef\cef.win7x64\steamwebhelper.exe"), "steam");
        assert_eq!(app_key_of(r"c:\users\x\appdata\local\discord\app-1.0.9\Discord.exe"), "discord");
        assert_eq!(app_key_of("helper.exe"), "helper");
        assert_eq!(app_key_of("Epic Games Launcher.exe"), "epicgameslauncher");
        assert_eq!(app_display("steam"), "Steam");
        assert_eq!(app_display(""), "");
    }

    #[test]
    fn tcp_peer_is_found() {
        // Kendi kendimize bağlanırız: karşı ucun sahibi bu süreç olmalı.
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let _c = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let (s, _) = l.accept().unwrap();
        let std::net::SocketAddr::V4(peer) = s.peer_addr().unwrap() else { panic!("ipv4") };
        assert_eq!(tcp_client_pid(peer, port), Some(std::process::id()));
        // Yanlış sunucu portu: eşleşme yok.
        assert_eq!(tcp_client_pid(peer, port.wrapping_add(1)), None);
    }
}
