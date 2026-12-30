//! CarlUI ana süreci (`carlui.exe`).
//!
//! Bu süreç arayüz çizmez. Görevleri: görev çubuğunu yönetmek, modülleri
//! başlatıp çöktüklerinde yeniden başlatmak, olay yolunu barındırmak ve tam
//! ekran durumunu tüm modüllere duyurmak.
//!
//! Komut satırı:
//!   carlui.exe                    normal başlangıç
//!   carlui.exe --restore-taskbar  çalışanı kapat ve görev çubuğunu geri getir
//!   carlui.exe --quit             çalışanı düzgünce kapat
//!   carlui.exe --repair           CarlUI çalışmıyorsa görev çubuğunu ve imleci geri getir
//!   carlui.exe --guard <pid>      (iç kullanım) koruyucu süreç

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod focus_log;
mod click;
mod corners;
mod filedlg;
mod fullscreen;
mod hotkey;
mod layouts;
mod playlist;
mod pointer;
mod shake;
mod presence;
mod supervisor;
mod taskbar;
mod wallpaper;
mod welcome;
mod zones;
mod recover;
mod wndproc;
use recover::*;
use wndproc::*;

use carlui_core::{
    bus::{BusServer, Event},
    config::{self, Config},
    info, log, t, warn,
};
use std::{
    cell::RefCell,
    sync::{Arc, Mutex},
    time::Duration,
};
use supervisor::Supervisor;
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::*},
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
};

const HOST_CLASS: PCWSTR = w!("CarlUI.Host");
const WM_APP_CONFIG: u32 = WM_APP + 1;
const TIMER_FULLSCREEN: usize = 1;
const TIMER_REAPPLY: usize = 2;
/// Öndeki pencere boyut değiştirdi (ör. video tam ekrana geçti): kısa gecikmeyle bak.
const TIMER_FS_SOON: usize = 3;
/// Windows imleç şemasını/boyutunu değiştirdi: bizimkini yeniden uygula.
const TIMER_CURSOR: usize = 4;
/// Pencere yerlerinin düzenli kaydı.
const TIMER_WINDOWS: usize = 5;
/// Ekran değişimi ya da uyanma yatıştı: pencereleri geri koy.
const TIMER_WINDOWS_BACK: usize = 6;
/// Çalma listesi eşitlemesinin zamanı geldi mi?
const TIMER_PLAYLIST: usize = 8;

struct Host {
    hwnd: HWND,
    cfg: Config,
    bus: BusServer,
    sup: Supervisor,
    fullscreen: fullscreen::State,
    taskbar_created: u32,
    explorer_hook: HWINEVENTHOOK,
    explorer_pid: u32,
    pending_cfg: Arc<Mutex<Option<Config>>>,
    /// Öndeki uygulamanın pencere konumu kancası ve süreci (tam ekranda sökülür).
    follow_hook: HWINEVENTHOOK,
    follow_pid: u32,
    /// Ekran dizilimine göre hatırlanan pencere yerleri.
    windows: layouts::Memory,
    /// Tam ekranın en son görüldüğü an. Oyun ekran kipini değiştirip bırakınca
    /// gelen ekran değişikliği "monitör değişti" sayılıp pencereler oynatılmasın.
    fullscreen_at: Option<std::time::Instant>,
}

fn explorer_pid() -> u32 {
    let mut pid = 0;
    if let Some(h) = carlui_core::win::explorer_tray() {
        unsafe {
            GetWindowThreadProcessId(h, Some(&mut pid));
        }
    }
    pid
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
}

/// Ana iş parçacığındaki durumu kullanır. `SystemParametersInfo` gibi çağrılar
/// pencereye eşzamanlı mesaj gönderip yeniden girişe yol açabildiği için
/// meşgulse sessizce atlar.
/// Çöken modül için ada bildirimi; tıklanınca rapor dosyası açılır.
fn crash_note(module: &str, path: &std::path::Path, gave_up: bool) -> Event {
    let title = if gave_up {
        format!("{} {module}", t!("Bir bölüm sık çöktüğü için durduruldu:", "A part kept crashing and was stopped:"))
    } else {
        format!("{} {module}", t!("Bir bölüm çöktü ve yeniden başlatıldı:", "A part crashed and was restarted:"))
    };
    let body = t!(
        "Rapor yalnızca bu bilgisayarda. Açmak için tıkla; hata bildirirken ekleyebilirsin.",
        "The report stays on this PC. Click to open it; you can attach it to a bug report."
    );
    Event::Custom {
        name: "island-note".into(),
        data: serde_json::json!({ "app": "CarlUI", "title": title, "body": body, "file": path.display().to_string() }),
    }
}

fn with_host<R>(f: impl FnOnce(&mut Host) -> R) -> Option<R> {
    HOST.with(|h| h.try_borrow_mut().ok().and_then(|mut h| h.as_mut().map(f)))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--guard") => guard(args.get(2).and_then(|p| p.parse().ok()).unwrap_or(0)),
        Some("--restore-taskbar") => {
            log::init("carlui");
            quit_running(Duration::from_secs(3));
            taskbar::restore();
        }
        Some("--quit") => {
            log::init("carlui");
            quit_running(Duration::from_secs(3));
        }
        Some("--repair") => repair(),
        _ => {
            if let Err(e) = run() {
                carlui_core::error!("başlatma hatası: {e}");
                if taskbar::hidden_by_us() {
                    taskbar::restore();
                }
            }
        }
    }
}

fn hiding(cfg: &Config) -> bool {
    cfg.general.hide_taskbar
}

fn hook_explorer(old: HWINEVENTHOOK) -> HWINEVENTHOOK {
    unsafe {
        if !old.is_invalid() {
            let _ = UnhookWinEvent(old);
        }
        let mut pid = 0u32;
        if let Some(&tray) = taskbar::windows().first() {
            GetWindowThreadProcessId(tray, Some(&mut pid));
        }
        if pid == 0 {
            return HWINEVENTHOOK::default();
        }
        // Yalnızca explorer'ın "pencere göründü" olaylarını dinle: çubuğu kendisi
        // tekrar gösterirse anında geri gizleriz.
        SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(on_explorer_show), pid, 0, WINEVENT_OUTOFCONTEXT)
    }
}

unsafe extern "system" fn on_explorer_show(_: HWINEVENTHOOK, _: u32, hwnd: HWND, id_object: i32, _: i32, _: u32, _: u32) {
    if id_object != OBJID_WINDOW.0 || !taskbar::is_taskbar(hwnd) {
        return;
    }
    if with_host(|h| hiding(&h.cfg)).unwrap_or(false) {
        taskbar::rehide();
    }
}

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    with_host(|h| {
        check_fullscreen(h);
        // Oyun kapanırken Windows bir an daha "tam ekran" diyebilir: 1,5 sn'lik
        // yoklamayı beklemeden bir kez daha bak ki dock gecikmesin.
        if h.fullscreen.active {
            SetTimer(h.hwnd, TIMER_FS_SOON, 300, None);
        }
        hotkey::sync_rename(h.hwnd, &h.cfg);
        if fullscreen::desktop_is_foreground() {
            h.bus.publish(&Event::ShowDesktop);
        }
    });
}

unsafe extern "system" fn on_location(_: HWINEVENTHOOK, _: u32, hwnd: HWND, id_object: i32, id_child: i32, _: u32, _: u32) {
    if id_object != OBJID_WINDOW.0 || id_child != 0 || hwnd != GetForegroundWindow() {
        return;
    }
    // Boyutlandırma olay yağmurunu tek kontrolde birleştir.
    if let Some(host) = with_host(|h| h.hwnd) {
        SetTimer(host, TIMER_FS_SOON, 120, None);
    }
}

/// Video/F11 tam ekranı ön plan değişmeden olur: öndeki uygulamanın pencere
/// konumunu dinle ki dock beklemeden gizlensin. Tam ekrandayken kanca sökülür
/// (oyunun imleç kıpırtıları süreci uyandırmasın); çıkışı yoklama yakalar.
fn follow_foreground(h: &mut Host) {
    let mut pid = 0;
    if !h.fullscreen.active {
        unsafe {
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
        }
        if pid == std::process::id() {
            pid = 0;
        }
    }
    if pid == h.follow_pid {
        return;
    }
    unsafe {
        if !h.follow_hook.is_invalid() {
            let _ = UnhookWinEvent(h.follow_hook);
        }
        h.follow_hook = if pid == 0 {
            HWINEVENTHOOK::default()
        } else {
            SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(on_location), pid, 0, WINEVENT_OUTOFCONTEXT)
        };
    }
    h.follow_pid = pid;
}

fn check_fullscreen(h: &mut Host) {
    let s = fullscreen::query();
    if s.active {
        focus_log::note_fullscreen();
    }
    if s != h.fullscreen {
        let class = if s.active { carlui_core::win::class_name(unsafe { GetForegroundWindow() }) } else { String::new() };
        info!("tam ekran: {} (özel: {}, monitör: {}, pencere: {class})", s.active, s.exclusive, s.monitor);
        h.bus.publish(&Event::Fullscreen { active: s.active, exclusive: s.exclusive, monitor: s.monitor.clone() });
        if s.active || h.fullscreen.active {
            h.fullscreen_at = Some(std::time::Instant::now());
        }
        h.fullscreen = s;
        zones::sync(&h.cfg, h.fullscreen.active);
        corners::sync(&h.cfg, h.fullscreen.active);
        listen_mouse(h.hwnd, &h.cfg.cursor, h.fullscreen.active);
    }
    follow_foreground(h);
}

/// Ham fare girdisi sallama ya da tıklama canlandırması için dinlenir. Tam
/// ekranda (oyun) yalnızca tıklama için: sallama oyunun hızlı fare
/// hareketlerini sallama sanabilir; tıklama ise imleç gizliyse ya da oyunun
/// kendi imleciyse zaten hiçbir şey yapmaz.
fn listen_mouse(hwnd: HWND, c: &carlui_core::config::CursorConfig, fullscreen: bool) {
    let on = c.click || (c.shake && !fullscreen);
    if fullscreen {
        shake::stop();
    }
    if !on {
        click::stop();
    }
    shake::listen(hwnd, on);
}

fn shutdown(h: &mut Host) {
    info!("kapanıyor");
    h.bus.publish(&Event::Shutdown);
    h.sup.shutdown(Duration::from_millis(1500));
    // Durum dosyası olmasa da göster: başka bir örnek dosyayı silmiş olabilir.
    shake::stop();
    click::stop();
    corners::stop();
    taskbar::restore();
    pointer::restore();
    restore_min_animate();
}

/// Dock, görünürken Windows'un küçülme animasyonunu oturumluk kapatır ve
/// kapanırken geri açar. Dock zorla kapatıldıysa bu yapılamamış olabilir:
/// kullanıcının kayıt defterindeki tercihi yeniden uygulanır.
fn restore_min_animate() {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let mut buf = [0u16; 8];
    let mut len = (buf.len() * 2) as u32;
    unsafe {
        let ok = RegGetValueW(HKEY_CURRENT_USER, windows::core::w!("Control Panel\\Desktop\\WindowMetrics"), windows::core::w!("MinAnimate"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut len));
        let on = ok.is_err() || buf[0] != u16::from(b'0');
        let mut ai = ANIMATIONINFO { cbSize: std::mem::size_of::<ANIMATIONINFO>() as u32, iMinAnimate: on as i32 };
        let _ = SystemParametersInfoW(SPI_SETANIMATION, ai.cbSize, Some(&mut ai as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
}

fn run() -> Result<()> {
    log::init("carlui");
    unsafe {
        let _mutex = CreateMutexW(None, true, HOST_MUTEX)?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            info!("zaten çalışıyor, çıkılıyor");
            return Ok(());
        }

        if taskbar::hidden_by_us() {
            warn!("önceki oturum düzgün kapanmamış; önce sistem eski haline getiriliyor");
            taskbar::restore();
        }
        // Çökmüş bir önceki oturumun bıraktığı pencere köşeleri ve boşluk.
        corners::restore_leftovers();

        let cfg = config::load();
        let auto = cfg.general.start_with_windows;
        std::thread::Builder::new()
            .name("autostart".into())
            .spawn(move || {
                autostart::apply(auto);
                sweep_old();
            })
            .ok();
        let instance = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: HOST_CLASS,
            ..Default::default()
        });
        // Yayın mesajlarını ("TaskbarCreated", WM_SETTINGCHANGE) alabilmek için
        // gizli ama üst düzey bir pencere (message-only pencereler yayın almaz).
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            HOST_CLASS,
            w!("CarlUI"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            instance,
            None,
        )?;
        let host_raw = hwnd.0 as isize;
        // Görev Yöneticisi modülleri "CarlUI Bileşenleri" altında gruplasın.
        presence::create(hwnd);

        // `carlui.exe --quit` ve kaldırıcı bu olayı tetikleyerek düzgün kapanış ister.
        let quit_ev = CreateEventW(None, false, false, QUIT_EVENT)?.0 as isize;
        std::thread::Builder::new()
            .name("quit-wait".into())
            .spawn(move || {
                if WaitForSingleObject(HANDLE(quit_ev as _), INFINITE) == WAIT_OBJECT_0 {
                    info!("kapatma isteği alındı");
                    let _ = PostMessageW(HWND(host_raw as _), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            })
            .ok();

        let bus = BusServer::start(move |ev| match ev {
            Event::Hello { module } => info!("modül bağlandı: {module}"),
            Event::Custom { name, .. } if name == "quit" => {
                let _ = PostMessageW(HWND(host_raw as _), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            _ => {}
        });

        let crash_bus = bus.clone();
        let sup = Supervisor::new(Arc::new(move |module, path, gave_up| {
            crash_bus.publish(&crash_note(module, &path, gave_up));
        }));
        sup.run_guard();
        if hiding(&cfg) {
            taskbar::hide();
        }
        if cfg.cursor.enabled {
            pointer::sync(&cfg.cursor);
        }
        // Ekranda görünenler önce açılır. Windows yeni açıldıysa diğerleri bekler ki
        // açılış sırasında işlemciyi dock ve Windows'la paylaşmasınlar.
        let booting = windows::Win32::System::SystemInformation::GetTickCount64() < 3 * 60 * 1000;
        let later = |secs: u64| Duration::from_secs(if booting { secs } else { 0 });
        sup.run_module("dock", "carlui-dock.exe");
        sup.run_module("tray", "carlui-tray.exe");
        sup.run_module("island", "carlui-island.exe");
        sup.run_module_after(later(2), "start", "carlui-start.exe", &[]);
        sup.run_module_after(later(20), "expand", "carlui-expand.exe", &[]);
        sup.run_module_after(later(30), "assist", "carlui-convert.exe", &["--assist-warm"]);
        std::thread::spawn(remove_old_replay);

        // Vurgu "duvar kâğıdından" ise rengi arka planda hesaplayıp ayara yazar.
        wallpaper::start(&cfg.theme);
        let pending_cfg: Arc<Mutex<Option<Config>>> = Arc::default();
        let pending = pending_cfg.clone();
        config::watch(move |c| {
            if let Ok(mut p) = pending.lock() {
                *p = Some(c);
            }
            let _ = PostMessageW(HWND(host_raw as _), WM_APP_CONFIG, WPARAM(0), LPARAM(0));
        });

        let fg_hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(on_foreground),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        // Oyundan atılmaları teşhis için: odak oyundan kime geçti?
        let focus_hook = focus_log::install();
        // Ön plan değişmeden tam ekrana geçen oyunlar için seyrek bir yedek kontrol.
        SetTimer(hwnd, TIMER_FULLSCREEN, 1500, None);
        SetTimer(hwnd, TIMER_WINDOWS, 5000, None);
        SetTimer(hwnd, TIMER_PLAYLIST, playlist::CHECK_MS, None);
        // Yeni kurulumda karşılama (tam ekran yokken, birkaç saniye sonra).
        welcome::arm(hwnd, &cfg);

        HOST.with(|h| {
            *h.borrow_mut() = Some(Host {
                hwnd,
                cfg,
                bus,
                sup,
                fullscreen: fullscreen::State::default(),
                taskbar_created: carlui_core::win::registered_message("TaskbarCreated"),
                explorer_hook: hook_explorer(HWINEVENTHOOK::default()),
                explorer_pid: explorer_pid(),
                pending_cfg,
                follow_hook: HWINEVENTHOOK::default(),
                follow_pid: 0,
                windows: layouts::Memory::default(),
                fullscreen_at: None,
            })
        });
        with_host(follow_foreground);
        with_host(|h| hotkey::register(h.hwnd, &h.cfg));
        with_host(|h| listen_mouse(h.hwnd, &h.cfg.cursor, false));
        with_host(|h| zones::sync(&h.cfg, h.fullscreen.active));
        with_host(|h| corners::sync(&h.cfg, h.fullscreen.active));
        with_host(|h| filedlg::sync(h.cfg.tools.dialog_button, h.cfg.tools.dialog_direct));
        info!("hazır");

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = UnhookWinEvent(fg_hook);
        let _ = UnhookWinEvent(focus_hook);
        if let Some(h) = HOST.with(|h| h.borrow_mut().take()) {
            let _ = UnhookWinEvent(h.explorer_hook);
            let _ = h.hwnd;
        }
    }
    Ok(())
}
