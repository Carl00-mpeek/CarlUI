//! Düğme ve menü işleri (`Act`) ile sağ tık menüsü.

use super::*;

impl App {
    pub(super) fn act(&mut self, a: Act) {
        match a {
            Act::Tab(t) => {
                self.tab = t;
                if pages::perf::is_perf(t) {
                    self.perf_last = t;
                }
                self.filter.clear();
                if t == Tab::Startup && self.startup.is_none() {
                    self.start_scan();
                }
                if t == Tab::Routing {
                    self.mode = power::mode();
                    self.refresh_routes();
                }
            }
            Act::Sort(c) => {
                self.sort = if self.sort.0 == c { (c, !self.sort.1) } else { (c, !matches!(c, SortCol::Name | SortCol::Pid)) };
            }
            Act::Proc(pid) => {
                self.selected = Some(pid);
                self.selected_group = None;
                if self.tab == Tab::Routing {
                    self.routes.insert(pid, (power::route(pid), power::eco(pid)));
                }
            }
            Act::Group(key) => {
                self.selected_group = Some(key);
                self.selected = None;
            }
            Act::Expand(key) => {
                groups::toggle(self, &key);
                unsafe {
                    SetTimer(self.hwnd, TIMER_ANIM, 15, None);
                }
            }
            Act::Kill => {
                let (name, rows) = self.targets();
                if !rows.is_empty() {
                    let ok = rows.iter().filter(|r| carlui_sys::process::terminate(r.pid)).count();
                    // CarlUI koruyucusuyla birlikte kapandıysa görev çubuğu gizli kalır.
                    if let Some(r) = rows.iter().find(|r| r.name.eq_ignore_ascii_case("carlui.exe") && !r.path.is_empty()) {
                        let _ = std::process::Command::new(&r.path).arg("--repair").spawn();
                    }
                    self.say(if ok == rows.len() {
            t!(format!("{name} kapatıldı"), format!("{name} ended"))
        } else if ok > 0 {
            t!(format!("{name}: {ok}/{} süreç kapatıldı (kalanlar için yönetici izni gerekebilir)", rows.len()), format!("{name}: {ok}/{} processes ended (the rest may need admin rights)", rows.len()))
        } else {
            t!(format!("{name} kapatılamadı (yönetici izni gerekebilir)"), format!("Couldn't end {name} (may need admin rights)"))
        });
                    self.procs.tick();
                }
            }
            Act::Suspend | Act::Resume => {
                let (name, rows) = self.targets();
                if !rows.is_empty() {
                    let ok = rows.iter().filter(|r| if a == Act::Suspend { carlui_sys::process::suspend(r.pid) } else { carlui_sys::process::resume(r.pid) }).count();
                    let verb = if a == Act::Suspend { t!("durduruldu", "suspended") } else { t!("sürdürüldü", "resumed") };
                    self.say(if ok > 0 { format!("{name} {verb}") } else { t!(format!("{name}: işlem yapılamadı (yönetici izni gerekebilir)"), format!("{name}: action failed (may need admin rights)")) });
                    self.procs.tick();
                }
            }
            Act::Reveal => {
                if let Some(r) = self.targets().1.into_iter().find(|r| !r.path.is_empty()) {
                    util::reveal(&r.path);
                }
            }
            Act::UnsignedFirst => self.unsigned_first = !self.unsigned_first,
            Act::HideWindows => self.hide_windows = !self.hide_windows,
            Act::ClearFilter => self.filter.clear(),
            Act::StartRow(i) => self.start_selected = Some(i),
            Act::StartHideWindows => self.start_hide_windows = !self.start_hide_windows,
            Act::StartSwitch(i) => {
                self.start_selected = Some(i);
                self.act(Act::StartToggle);
            }
            Act::StartToggle => {
                let item = self.start_selected.and_then(|i| self.startup.as_ref().and_then(|s| s.get(i)).cloned());
                if let (Some(i), Some(item)) = (self.start_selected, item) {
                    match startup::set_enabled(&item, !item.enabled) {
                        Ok(()) => {
                            if let Some(s) = self.startup.as_mut().and_then(|s| s.get_mut(i)) {
                                s.enabled = !item.enabled;
                            }
                            self.say(format!("{} {}", item.name, if item.enabled { t!("devre dışı bırakıldı", "disabled") } else { t!("etkinleştirildi", "enabled") }));
                        }
                        Err(e) => self.say(e),
                    }
                }
            }
            Act::StartReveal => {
                if let Some(item) = self.start_selected.and_then(|i| self.startup.as_ref().and_then(|s| s.get(i))) {
                    util::reveal(&item.path.clone());
                }
            }
            Act::StartRefresh => self.start_scan(),
            Act::PerfDisk(i) => {
                self.tab = Tab::Disk;
                self.perf_disk = i;
            }
            Act::CpuDetail(on) => self.cpu_detail = on,
            Act::Mode(m) => {
                if power::set_mode(m) {
                    self.mode = power::mode();
                } else {
                    self.say(t!("Güç modu değiştirilemedi", "Couldn't change the power mode"));
                }
            }
            Act::Route(r) => {
                let (name, rows) = self.targets();
                if !rows.is_empty() {
                    let ok = rows.iter().filter(|row| power::set_route(row.pid, r)).count();
                    self.say(if ok > 0 { format!("{name} → {}", r.label()) } else { t!(format!("{name}: çekirdek ataması yapılamadı (yönetici izni gerekebilir)"), format!("{name}: couldn't set core affinity (may need admin rights)")) });
                    for row in &rows {
                        self.routes.insert(row.pid, (power::route(row.pid), power::eco(row.pid)));
                    }
                }
            }
            Act::Eco => {
                let (name, rows) = self.targets();
                if let Some(first) = rows.first() {
                    let on = !power::eco(first.pid).unwrap_or(false);
                    let ok = rows.iter().filter(|row| power::set_eco(row.pid, on)).count();
                    self.say(if ok > 0 {
            t!(format!("{name}: verimlilik modu {}", if on { "açık" } else { "kapalı" }), format!("{name}: efficiency mode {}", if on { "on" } else { "off" }))
        } else {
            t!(format!("{name}: verimlilik modu değiştirilemedi"), format!("{name}: couldn't change efficiency mode"))
        });
                    for row in &rows {
                        self.routes.insert(row.pid, (power::route(row.pid), power::eco(row.pid)));
                    }
                }
            }
            Act::RunAsAdmin => {
                let tab = TABS.iter().position(|t| *t == self.tab).unwrap_or(0);
                if admin::relaunch(tab) {
                    info!("yönetici olarak yeniden açılıyor");
                    // Yeni (yönetici) kopya kilidi hemen alsın: bu kopyanın kapanışı
                    // (ör. süren imza denetimi yüzünden) gecikse bile o açılır.
                    admin::release_instance();
                    unsafe {
                        let _ = DestroyWindow(self.hwnd);
                    }
                    return;
                }
                self.say(t!("Yönetici izni verilmedi", "Admin permission was not given"));
            }
            Act::Scroll => {}
        }
        self.invalidate();
    }

    /// Sağ tık: tek süreç ya da bir uygulamanın tüm süreçleri için.
    pub(super) fn context_menu(&mut self, sel: Act) {
        self.act(sel);
        let (name, targets) = self.targets();
        let Some(first) = targets.first() else { return };
        let pid = first.pid;
        let suspended = targets.iter().all(|r| r.suspended);
        // Boş bölge = tam kare (kırpma yok).
        self.paint(RECT::default()).ok();
        let g = |c: char| Icon::Glyph(c, None);
        let item = |id: usize, t: &str, icon: Icon| Row::Item { id, text: t.into(), icon };
        let eco = power::eco(pid).unwrap_or(false);
        let rows = vec![
            Row::Label(name, Icon::None),
            item(1, t!("Dosya konumunu aç", "Open file location"), g('\u{E838}')),
            Row::Sep,
            Row::Header(t!("Çekirdekler", "Cores").into()),
            item(4, t!("Yalnızca P çekirdekleri", "P-cores only"), g('\u{E945}')),
            item(5, t!("Yalnızca E çekirdekleri", "E-cores only"), g('\u{EC0A}')),
            item(6, t!("Tüm çekirdekler", "All cores"), g('\u{E950}')),
            item(7, if eco { t!("Verimlilik modunu kapat", "Turn off efficiency mode") } else { t!("Verimlilik modu", "Efficiency mode") }, g('\u{EC0A}')),
            Row::Sep,
            if suspended { item(3, t!("Sürdür", "Resume"), g('\u{E768}')) } else { item(2, t!("Durdur", "Suspend"), Icon::Glyph('\u{E733}', Some(draw::RED))) },
            item(8, t!("Görevi sonlandır", "End task"), Icon::Glyph('\u{E711}', Some(draw::RED))),
        ];
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        // Menü imlecin altında değil üstünde açılır; ekrana sığdırılır.
        let n = rows.len() as i32;
        let at = (pt.x + 120, pt.y + (n * 32 * self.scale as i32) / 2);
        let id = glassmenu::run(self.hwnd, rows, Some(carlui_ui::tone::accent(self.accent)), at);
        let a = match id {
            Some(1) => Act::Reveal,
            Some(2) => Act::Suspend,
            Some(3) => Act::Resume,
            Some(4) => Act::Route(power::Route::Performance),
            Some(5) => Act::Route(power::Route::Efficient),
            Some(6) => Act::Route(power::Route::All),
            Some(7) => Act::Eco,
            Some(8) => Act::Kill,
            _ => return,
        };
        self.act(a);
    }
}
