//! Bu modül CarlUI'nin kendi görev yöneticisi (`carlui-taskmgr.exe`). Sorun:
//! Windows Görev Yöneticisi imzasız programları öne çıkarmıyor, başlangıçta
//! çalışan şeylerin yalnızca bir kısmını gösteriyor, CPU sıcaklığını ve
//! çekirdeklere dağılımı göstermiyor ve CarlUI'nin cam görünümüne uymuyor.
//! Çözüm: tek pencere, solda sekmeler (İşlemler, Başlangıç, Performans, CPU
//! yönlendirme). Performans, Windows'taki gibi CPU, bellek, diskler, ağ ve
//! GPU'yu küçük canlı grafiklerle tek ekranda gösterir; seçilenin ayrıntısı sağda.
//! Veriler `carlui-sys`'ten gelir (yönetici gerekmez), arka plan Windows 11
//! akrilik camıdır. Dock'tan "Görev yöneticisi" ile `--pid N` verilirse o süreç
//! seçili açılır.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
extern crate carlui_core;

mod admin;
mod draw;
mod groups;
mod net;
mod pages;
mod power;
mod procs;
mod sample;
mod sign;
mod snapshot;
mod startup;
mod util;
mod actions;
mod wndproc;
use wndproc::*;

use carlui_core::{info, log};
use carlui_ui::glassmenu::{self, Icon, Row};
use draw::{Align, Fonts, Painter, R, TEXT};
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Instant,
};
use windows::{
    core::*,
    Foundation::Numerics::Matrix3x2,
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            Dwm::*,
            Dxgi::Common::*,
            Gdi::*,
        },
        System::{Com::*, LibraryLoader::GetModuleHandleW},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

const TIMER_TICK: usize = 1;
const TIMER_ANIM: usize = 2;
/// Fare vurgusunun ertelenmiş çizimi (hızlı harekette saniyede en çok ~30 kare).
const TIMER_HOVER: usize = 3;
const HOVER_FRAME_MS: u128 = 33;
const WM_APP_SIGNED: u32 = WM_APP + 1;
const SIDEBAR: f32 = 212.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Tab {
    Processes,
    Startup,
    Cpu,
    Routing,
    Gpu,
    Ram,
    Disk,
    Net,
}

/// Kenar çubuğu sırası; `--tab N` bu sıradaki sekmeyle açar.
const TABS: [Tab; 8] = [Tab::Processes, Tab::Startup, Tab::Cpu, Tab::Routing, Tab::Gpu, Tab::Ram, Tab::Disk, Tab::Net];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SortCol {
    Name,
    Pid,
    Cpu,
    Gpu,
    Mem,
    Io,
    Net,
    Sign,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Tab(Tab),
    Sort(SortCol),
    Proc(u32),
    /// Birden çok süreçli uygulama satırı (anahtar: exe yolu).
    Group(String),
    /// Grubun solundaki ok: aç/kapa.
    Expand(String),
    Kill,
    Suspend,
    Resume,
    Reveal,
    UnsignedFirst,
    HideWindows,
    ClearFilter,
    StartRow(usize),
    /// Başlangıç satırının solundaki anahtar.
    StartSwitch(usize),
    StartHideWindows,
    StartToggle,
    StartReveal,
    StartRefresh,
    CpuDetail(bool),
    /// Performans listesinde bir disk.
    PerfDisk(usize),
    Mode(power::Mode),
    Route(power::Route),
    Eco,
    /// Kenar çubuğunun altındaki "Yönetici olarak çalıştır".
    RunAsAdmin,
    /// Tablonun boş/gövde alanı (tekerlek kaydırma hedefi).
    Scroll,
}

pub struct App {
    hwnd: HWND,
    rt: Option<ID2D1HwndRenderTarget>,
    factory: ID2D1Factory,
    fonts: Fonts,
    scale: f32,
    mouse: (f32, f32),
    /// Ertelenen vurgu bölgesi (piksel) ve son çizim anı.
    hover_pending: Option<RECT>,
    last_paint: std::time::Instant,
    hits: Vec<(R, Act)>,
    pub accent: u32,
    pub tab: Tab,
    pub sampler: sample::Sampler,
    pub procs: procs::Procs,
    pub signs: sign::Checker,
    pub selected: Option<u32>,
    pub selected_group: Option<String>,
    /// Açık/kapalı gruplar ve son değişim anı (animasyon).
    pub expanded: HashMap<String, (bool, Instant)>,
    pub sort: (SortCol, bool),
    pub unsigned_first: bool,
    pub hide_windows: bool,
    pub filter: String,
    /// Ctrl+A ile süzgecin tamamı seçili.
    pub filter_all: carlui_ui::select::All,
    pub scroll: HashMap<Tab, f32>,
    pub max_scroll: HashMap<Tab, f32>,
    pub startup: Option<Vec<startup::Item>>,
    startup_slot: Arc<Mutex<Option<Vec<startup::Item>>>>,
    pub start_selected: Option<usize>,
    pub start_hide_windows: bool,
    pub cpu_detail: bool,
    /// Performans sekmesinde seçili disk ve son açık alt sayfa.
    pub perf_disk: usize,
    pub perf_last: Tab,
    /// Pencerenin bulunduğu ekran küçük (düşük çözünürlük): Performans listesi sıkışık çizilir.
    pub compact: bool,
    pub mode: power::Mode,
    pub routes: HashMap<u32, (power::Route, Option<bool>)>,
    message: Option<(String, Instant)>,
    /// Yönetici yetkisiyle mi çalışıyoruz (düğme yerine rozet gösterilir).
    admin: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

impl App {
    pub fn say(&mut self, s: impl Into<String>) {
        self.message = Some((s.into(), Instant::now()));
    }

    pub fn visible_startup(&self) -> Vec<(usize, &startup::Item)> {
        let f = self.filter.to_lowercase();
        let mut v: Vec<(usize, &startup::Item)> = self.startup.iter().flatten().enumerate().filter(|(_, i)| !(self.start_hide_windows && i.windows)).filter(|(_, i)| f.is_empty() || i.name.to_lowercase().contains(&f) || i.command.to_lowercase().contains(&f)).collect();
        // İmzasızlar önce; açıp kapatınca satır yer değiştirmesin diye durum sıralamaya girmez.
        v.sort_by_key(|(_, i)| (self.signs.get(&i.path).rank(), i.name.to_lowercase()));
        v
    }

    fn selected_row(&self) -> Option<&procs::Row> {
        self.selected.and_then(|pid| self.procs.rows.iter().find(|r| r.pid == pid))
    }

    /// Düğmelerin uygulanacağı süreçler: seçili grup (tümü) ya da tek süreç.
    pub fn targets(&self) -> (String, Vec<procs::Row>) {
        if let Some(k) = &self.selected_group {
            let rows: Vec<procs::Row> = self.procs.rows.iter().filter(|r| groups::key_of(r) == *k).cloned().collect();
            let name = rows.first().map(|r| r.name.clone()).unwrap_or_default();
            return (if rows.len() > 1 { t!(format!("{name} ({} süreç)", rows.len()), format!("{name} ({} processes)", rows.len())) } else { name }, rows);
        }
        match self.selected_row() {
            Some(r) => (r.name.clone(), vec![r.clone()]),
            None => (String::new(), Vec::new()),
        }
    }

    fn start_scan(&mut self) {
        self.startup = None;
        let slot = self.startup_slot.clone();
        let hwnd = self.hwnd.0 as isize;
        std::thread::spawn(move || {
            let items = startup::scan();
            info!("başlangıç taraması: {} öğe", items.len());
            if let Ok(mut s) = slot.lock() {
                *s = Some(items);
            }
            unsafe {
                let _ = PostMessageW(HWND(hwnd as _), WM_APP_SIGNED, WPARAM(0), LPARAM(0));
            }
        });
    }

    fn refresh_routes(&mut self) {
        let mut top: Vec<&procs::Row> = self.procs.rows.iter().filter(|r| !r.windows).collect();
        top.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
        let pids: Vec<u32> = top.iter().take(40).map(|r| r.pid).chain(self.selected).collect();
        self.routes = pids.into_iter().map(|p| (p, (power::route(p), power::eco(p)))).collect();
    }

    fn tick(&mut self) {
        self.sampler.tick();
        self.procs.tick();
        if self.tab == Tab::Routing {
            self.refresh_routes();
            self.mode = power::mode();
        }
        self.invalidate();
    }

    fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    fn hit_at(&self, pt: (f32, f32)) -> Option<Act> {
        // Sonra çizilen üstte: sondan ara, gövde (Scroll) en son seçenek.
        self.hits.iter().rev().filter(|(r, a)| r.contains(pt) && *a != Act::Scroll).map(|(_, a)| a.clone()).next()
    }

    /// `dirty`: yeniden çizilecek bölge (piksel). İçerik korunduğu için yalnızca
    /// fare vurgusu değişince küçük bir bölge çizilir; gerisi önceki karede kalır.
    fn paint(&mut self, dirty: RECT) -> Result<()> {
        self.last_paint = std::time::Instant::now();
        let mut rc = RECT::default();
        unsafe { GetClientRect(self.hwnd, &mut rc)? };
        let (pw, ph) = ((rc.right - rc.left).max(1) as u32, (rc.bottom - rc.top).max(1) as u32);
        // Yeni ya da boyutu değişen hedefte eski içerik yok: hepsi çizilir.
        let mut full = self.rt.is_none();
        if self.rt.is_none() {
            let props = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: self.hwnd, pixelSize: D2D_SIZE_U { width: pw, height: ph }, presentOptions: D2D1_PRESENT_OPTIONS_RETAIN_CONTENTS };
            let rt = unsafe { self.factory.CreateHwndRenderTarget(&props, &hp)? };
            unsafe { rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
            self.rt = Some(rt);
        }
        let rt = self.rt.clone().unwrap();
        unsafe {
            let size = rt.GetPixelSize();
            if size.width != pw || size.height != ph {
                rt.Resize(&D2D_SIZE_U { width: pw, height: ph })?;
                full = true;
            }
        }
        let s = self.scale;
        let band = carlui_ui::caption::inset(self.hwnd);
        let (w, h) = (pw as f32 / s, (ph as i32 - band).max(1) as f32 / s);
        let mut hits = std::mem::take(&mut self.hits);
        hits.clear();
        unsafe {
            rt.BeginDraw();
            rt.SetTransform(&Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: 0.0, M32: band as f32 });
        }
        // Yalnızca kirli bölge: dışı GPU'da hiç çizilmez, önceki kare kalır.
        let partial = !full && (dirty.left > 0 || dirty.top > 0 || dirty.right < rc.right || dirty.bottom < rc.bottom) && dirty.right > dirty.left && dirty.bottom > dirty.top;
        unsafe {
            if partial {
                let c = D2D_RECT_F { left: dirty.left as f32 / s, top: (dirty.top - band) as f32 / s, right: dirty.right as f32 / s, bottom: (dirty.bottom - band) as f32 / s };
                rt.PushAxisAlignedClip(&c, D2D1_ANTIALIAS_MODE_ALIASED);
            }
            rt.Clear(Some(&carlui_ui::tone::backdrop()));
        }
        carlui_ui::paint::hover_frame();
        let base: ID2D1RenderTarget = rt.cast()?;
        self.scene(&base, &mut hits, w, h);
        carlui_ui::caption::band(&base, self.hwnd);
        carlui_ui::frame::finish(&base, self.hwnd);
        self.hits = hits;
        unsafe {
            if partial {
                rt.PopAxisAlignedClip();
            }
            if rt.EndDraw(None, None).is_err() {
                self.rt = None;
            }
        }
        Ok(())
    }

    /// Pencerenin bütün içeriği (`paint` ve `snapshot` ortak kullanır).
    fn scene(&mut self, base: &ID2D1RenderTarget, hits: &mut Vec<(R, Act)>, w: f32, h: f32) {
        // Ayar izleyicisi temayı uyguladıysa vurgu da yeni renge geçer.
        if let Some(a) = carlui_ui::tone::followed_accent() {
            self.accent = a;
        }
        let mut p = Painter { rt: base, fonts: &self.fonts, mouse: self.mouse, hits, accent: carlui_ui::tone::accent(self.accent) };
        // Hafif koyu ton: akrilik çok açık arka planlarda da okunaklı kalsın.
        p.base(R::new(0.0, 0.0, w, h));
        p.side(R::new(0.0, 0.0, SIDEBAR, h));
        self.sidebar(&mut p, h);
        self.compact = low_res(self.hwnd, self.scale);
        let area = R::new(SIDEBAR + 24.0, 18.0, w - SIDEBAR - 48.0, h - 36.0);
        let max = match self.tab {
            Tab::Processes => pages::processes::paint(self, &mut p, area),
            Tab::Startup => pages::startup::paint(self, &mut p, area),
            Tab::Routing => pages::routing::paint(self, &mut p, area),
            Tab::Cpu | Tab::Gpu | Tab::Ram | Tab::Disk | Tab::Net => pages::perf::paint(self, &mut p, area),
        };
        if let Some((m, at)) = &self.message {
            if at.elapsed().as_secs() < 5 {
                let tw = p.fonts.width(m, 13.0, false) + 28.0;
                let r = R::new(SIDEBAR + (w - SIDEBAR - tw) / 2.0, h - 52.0, tw, 34.0);
                p.round(r, 17.0, 0x202024, 0.96);
                p.outline(r, 17.0, 0xFFFFFF, 0.12);
                p.text(m, r, 13.0, false, TEXT, 0.95, Align::Center);
            }
        }
        self.max_scroll.insert(self.tab, max);
    }

    fn sidebar(&self, p: &mut Painter, h: f32) {
        p.text(t!("Görev Yöneticisi", "Task Manager"), R::new(20.0, 14.0, SIDEBAR - 30.0, 30.0), 15.0, true, TEXT, 0.95, Align::Left);
        let sm = &self.sampler;
        let cpu_t = sm.temps.as_ref().map(|t| format!(" · {:.0}°", t.package)).unwrap_or_default();
        // CPU, bellek, ağ ve GPU tek "Performans" sekmesinde, diskler ayrı (bkz. pages::perf).
        let disk_busy = sm.disks.iter().map(|d| d.active).fold(0.0_f32, f32::max);
        let tabs: [(Tab, char, &str, String); 5] = [
            (Tab::Processes, '\u{E9F5}', t!("İşlemler", "Processes"), format!("{}", self.procs.rows.len())),
            (Tab::Startup, '\u{E7E8}', t!("Başlangıç", "Startup"), String::new()),
            (self.perf_last, '\u{E9D9}', t!("Performans", "Performance"), format!("{}{cpu_t}", carlui_core::lang::pct(sm.now.usage))),
            (Tab::Disk, '\u{EDA2}', t!("Diskler", "Disks"), if sm.disks.is_empty() { String::new() } else { carlui_core::lang::pct(disk_busy) }),
            (Tab::Routing, '\u{E8AB}', t!("CPU yönlendirme", "CPU routing"), String::new()),
        ];
        for (i, (t, g, label, value)) in tabs.iter().enumerate() {
            let r = R::new(10.0, 56.0 + i as f32 * 42.0, SIDEBAR - 20.0, 38.0);
            let on = self.tab == *t || (pages::perf::is_perf(*t) && pages::perf::is_perf(self.tab));
            if on {
                p.round(r, 7.0, 0xFFFFFF, 0.10);
                p.round(R::new(r.x, r.y + 10.0, 3.0, r.h - 20.0), 1.5, carlui_ui::tone::accent(self.accent), 1.0);
            } else if p.hover(r) {
                p.row(r, 0.55);
            }
            p.glyph(*g, R::new(r.x + 10.0, r.y, 24.0, r.h), 15.0, TEXT, 0.9);
            p.text(label, R::new(r.x + 42.0, r.y, r.w - 50.0, r.h), 13.5, on, TEXT, 0.92, Align::Left);
            p.text(value, R::new(r.x + 42.0, r.y, r.w - 52.0, r.h), 12.0, false, TEXT, 0.5, Align::Right);
            p.hit(r, Act::Tab(*t));
        }
        // En altta: yönetici değilsek düğme, yöneticiysek yalnızca rozet.
        let r = R::new(10.0, h - 52.0, SIDEBAR - 20.0, 38.0);
        if self.admin {
            p.glyph('\u{EA18}', R::new(r.x + 10.0, r.y, 24.0, r.h), 15.0, carlui_ui::tone::accent(self.accent), 1.0);
            p.text(t!("Yönetici olarak çalışıyor", "Running as admin"), R::new(r.x + 42.0, r.y, r.w - 50.0, r.h), 12.5, false, TEXT, 0.6, Align::Left);
        } else {
            p.round(r, 7.0, if p.hover(r) { p.accent } else { 0xFFFFFF }, if p.hover(r) { 0.26 } else { 0.06 });
            p.outline(r, 7.0, 0xFFFFFF, 0.10);
            p.glyph('\u{EA18}', R::new(r.x + 10.0, r.y, 24.0, r.h), 15.0, TEXT, 0.9);
            p.text(t!("Yönetici olarak çalıştır", "Run as administrator"), R::new(r.x + 42.0, r.y, r.w - 50.0, r.h), 13.0, false, TEXT, 0.92, Align::Left);
            p.hit(r, Act::RunAsAdmin);
        }
    }
}

fn main() -> Result<()> {
    log::init("taskmgr");
    // Ayarı okumak arayüz dilini de uygular.
    let cfg = carlui_core::config::load();
    sample::set_len(cfg.taskmgr.history_secs);
    carlui_ui::tone::follow(&cfg.theme);
    // Yönetici izni gereken başlangıç değişikliği için kendini UAC ile açtığında.
    let argv: Vec<String> = std::env::args().collect();
    if let Some(i) = argv.iter().position(|a| a == "--startup-set") {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        std::process::exit(startup::run_helper(&argv[i + 1..]));
    }
    let pid_arg = std::env::args().skip_while(|a| a != "--pid").nth(1).and_then(|s| s.parse::<u32>().ok());
    let tab_arg = std::env::args().skip_while(|a| a != "--tab").nth(1).and_then(|s| s.parse::<usize>().ok()).and_then(|i| TABS.get(i).copied());
    let replace = argv.iter().any(|a| a == "--replace");
    let admin = admin::is_elevated();
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if !admin::single_instance(replace) {
            if let Ok(h) = FindWindowW(w!("CarlUI.TaskMgr"), None) {
                carlui_ui::place::reveal(h);
            }
            return Ok(());
        }
        if admin {
            // Uygulama başına ağ (İşlemler sayfası); yalnızca yöneticiyle mümkün.
            crate::net::start();
        }
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc),
            hInstance: inst,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: LoadIconW(inst, PCWSTR(1 as _)).or_else(|_| LoadIconW(None, IDI_APPLICATION))?,
            lpszClassName: w!("CarlUI.TaskMgr"),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let dpi = GetDpiForSystem().max(96) as f32 / 96.0;
        let (ww, wh) = ((1180.0 * dpi) as i32, (760.0 * dpi) as i32);
        let sw = GetSystemMetrics(SM_CXSCREEN);
        let sh = GetSystemMetrics(SM_CYSCREEN);
        let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), w!("CarlUI.TaskMgr"), &HSTRING::from(if admin { t!("Görev Yöneticisi (Yönetici)", "Task Manager (Administrator)") } else { t!("Görev Yöneticisi", "Task Manager") }), WS_OVERLAPPEDWINDOW, (sw - ww) / 2, (sh - wh) / 2, ww, wh, None, None, inst, None)?;
        // Ayarlar'da dil değişince (ayar dosyası yeniden okunur, dil uygulanır)
        // başlık ve sayfa hemen yeni dile geçer.
        {
            let h = hwnd.0 as isize;
            carlui_core::config::watch(move |cfg| {
                sample::set_len(cfg.taskmgr.history_secs);
                let hwnd = HWND(h as _);
                carlui_ui::tone::follow_window(&cfg.theme, hwnd);
                let title = if admin { t!("Görev Yöneticisi (Yönetici)", "Task Manager (Administrator)") } else { t!("Görev Yöneticisi", "Task Manager") };
                let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(hwnd, &HSTRING::from(title));
                let _ = InvalidateRect(hwnd, None, false);
            });
        }
        // Görüntü kipi pencereyi ilk boyutunda çizer, kaydı da değiştirmez.
        let show = if std::env::var_os("CARLUI_SNAPSHOT").is_some() { SW_SHOW } else { carlui_ui::place::restore(hwnd, "taskmgr", true) };
        let on = i32::from(!carlui_ui::tone::light());
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as _, 4);
        carlui_ui::tone::caption(hwnd);
        carlui_ui::tone::glass_frame(hwnd);

        let signs = sign::Checker::new({
            let h = hwnd.0 as isize;
            move || {
                let _ = PostMessageW(HWND(h as _), WM_APP_SIGNED, WPARAM(0), LPARAM(0));
            }
        });
        let mut app = App {
            hwnd,
            rt: None,
            factory: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
            fonts: Fonts::new()?,
            scale: GetDpiForWindow(hwnd).max(96) as f32 / 96.0,
            mouse: (-1.0, -1.0),
            hover_pending: None,
            last_paint: std::time::Instant::now(),
            hits: Vec::new(),
            accent: glassmenu::system_accent(),
            tab: tab_arg.unwrap_or(Tab::Processes),
            sampler: sample::Sampler::new(),
            procs: procs::Procs::new(),
            signs,
            selected: pid_arg,
            selected_group: None,
            expanded: HashMap::new(),
            sort: (SortCol::Cpu, true),
            unsigned_first: false,
            hide_windows: false,
            filter: String::new(),
            filter_all: Default::default(),
            scroll: HashMap::new(),
            max_scroll: HashMap::new(),
            startup: None,
            startup_slot: Arc::default(),
            start_selected: None,
            start_hide_windows: true,
            cpu_detail: false,
            perf_disk: 0,
            perf_last: Tab::Cpu,
            compact: false,
            mode: power::mode(),
            routes: HashMap::new(),
            message: None,
            admin,
        };
        if app.tab == Tab::Startup {
            app.start_scan();
        }
        // --pid ile gelindiyse süreci listede bulunur yap (ada göre sırala, filtrele).
        if let Some(pid) = pid_arg {
            if let Some(r) = app.procs.rows.iter().find(|r| r.pid == pid) {
                app.filter = r.name.clone();
            }
        }
        if let Some(dir) = std::env::var_os("CARLUI_SNAPSHOT") {
            let r = snapshot::run(&mut app, std::path::Path::new(&dir));
            let _ = DestroyWindow(hwnd);
            return r;
        }
        APP.with(|a| *a.borrow_mut() = Some(app));
        SetTimer(hwnd, TIMER_TICK, 1000, None);
        let _ = ShowWindow(hwnd, show);
        let _ = SetForegroundWindow(hwnd);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // Direct2D kaynakları süreç kapanmadan bırakılır (bkz. carlui-setup).
        let app = APP.with(|a| a.borrow_mut().take());
        drop(app);
    }
    Ok(())
}

/// Pencerenin ekranı düşük çözünürlüklü mü (mantıksal piksel; ör. 1366×768 ya
/// da %150 ölçekli 1080p). `CARLUI_COMPACT=1|0` zorlar (ekran görüntüsü testi).
fn low_res(hwnd: HWND, scale: f32) -> bool {
    if let Ok(v) = std::env::var("CARLUI_COMPACT") {
        return v == "1";
    }
    unsafe {
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return false;
        }
        let s = scale.max(1.0);
        let (w, h) = ((mi.rcWork.right - mi.rcWork.left) as f32 / s, (mi.rcWork.bottom - mi.rcWork.top) as f32 / s);
        w < 1400.0 || h < 820.0
    }
}
