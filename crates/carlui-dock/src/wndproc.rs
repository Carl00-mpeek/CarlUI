//! Dock penceresinin mesaj işleyicisi: fare ve sürükleme, önizleme ve gizleme
//! zamanlayıcıları, veriyolu, kısayol tuşları, ekran ve görev çubuğu değişiklikleri.

use super::*;

/// WM_LBUTTONUP yakalamayı kendisi bırakıyor: bu, kayıp yakalama sayılmaz.
static RELEASING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Dock penceresi: önce asıl işleyici, sonra canlı dock (yalnızca açıksa)
/// aynı mesaja bakar. Kapalıyken maliyet tek bir `Option` kontrolüdür.
pub(crate) extern "system" fn dock_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // Kullanıcı Windows'un animasyon ayarını değiştirdiyse yeniden uygulansın.
    if msg == WM_SETTINGCHANGE && wp.0 == SPI_SETANIMATION.0 as usize {
        fly::settings_changed();
    }
    let r = dock_proc_inner(hwnd, msg, wp, lp);
    with_app(|a| {
        if let Some(l) = a.live.as_mut() {
            l.on_message(&a.gfx, &a.dock, a.fullscreen, a.tracker.windows.len(), msg, wp, lp);
        }
        // Pencere listesi ya da dock'un görünürlüğü değiştiyse Windows'un kendi
        // küçülme geçişini buna göre aç/kapat.
        a.sync_native();
        // Kar topu bırakıldı: tutarken ertelenen gizleme yeniden denensin.
        if msg == input::WM_APP_SNOW && wp.0 == 1 {
            a.arm_autohide(700);
        }
    });
    r
}

pub(crate) fn dock_proc_inner(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            // Dock'a tıklamak odaktaki pencereden odağı çalmasın.
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_MOUSEMOVE => {
                track_leave(hwnd);
                let (x, y) = xy(lp);
                with_app(|a| {
                    a.dock.mouse_move(x, y);
                    let _ = KillTimer(hwnd, dock::TIMER_AUTOHIDE);
                    a.update_hover();
                });
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                if std::env::var_os("CARLUI_TRACE").is_some() {
                    info!("dock: fare çıktı");
                }
                with_app(|a| {
                    a.dock.mouse_leave();
                    a.update_hover();
                    a.arm_autohide(700);
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                SetCapture(hwnd);
                let (x, y) = xy(lp);
                with_app(|a| {
                    a.dock.mouse_down(x, y);
                });
                LRESULT(0)
            }
            // Basılıyken fare yakalaması elden gitti (başka pencere öne geldi,
            // Alt+Tab, UAC): bırakma mesajı gelmeyecek, basma/sürükleme iptal.
            // Kendi ReleaseCapture'ımız (WM_LBUTTONUP) sayılmaz: kullanıcı hemen yeniden
            // bastıysa düğme basılı görünür, az önceki bırakma iptal olurdu.
            WM_CAPTURECHANGED => {
                let ours = RELEASING.load(std::sync::atomic::Ordering::Relaxed);
                if !ours && HWND(lp.0 as _) != hwnd && GetAsyncKeyState(input::primary_button().0 as i32) < 0 {
                    with_app(|a| {
                        if a.dock.is_interacting() {
                            info!("dock: fare yakalaması kayboldu, basma iptal edildi");
                            a.dock.cancel_press();
                            a.after_modal();
                        }
                    });
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                RELEASING.store(true, std::sync::atomic::Ordering::Relaxed);
                let _ = ReleaseCapture();
                RELEASING.store(false, std::sync::atomic::Ordering::Relaxed);
                let (x, y) = xy(lp);
                with_app(|a| {
                    let clicked = a.dock.mouse_up(&a.gfx, &a.tracker, x, y);
                    a.update_span();
                    if clicked.is_none() {
                        // Görev çubuğu görünümünde sağ uçtaki durum alanı.
                        // Her simge kendi panelini açar: ağ → ağ listesi, ses → ses ve uygulama sesleri.
                        match a.dock.status_hit(x, y) {
                            Some(p @ (dock::Part::Net | dock::Part::Volume | dock::Part::Bluetooth)) if screens::child().is_none() => {
                                a.popup.hide();
                                let (r, top) = a.dock.status_rect(p);
                                let mode = match p {
                                    dock::Part::Net => "net",
                                    dock::Part::Bluetooth => "bt",
                                    _ => "sound",
                                };
                                a.send_bus(&Event::Custom {
                                    name: "tray-toggle".into(),
                                    data: serde_json::json!({ "l": r.left, "t": r.top, "r": r.right, "b": r.bottom, "dock_top": top, "side": a.dock.side() as u8, "mode": mode }),
                                });
                            }
                            Some(dock::Part::Battery) => dock::open_uri("ms-settings:batterysaver"),
                            Some(dock::Part::Bluetooth) => dock::open_uri("ms-settings:bluetooth"),
                            Some(dock::Part::Net | dock::Part::Volume) => dock::open_uri("ms-actioncenter:controlcenter/&showFooter=true"),
                            Some(dock::Part::Clock) => dock::open_uri("ms-actioncenter:"),
                            None => {}
                        }
                    }
                    if let Some(i) = clicked {
                        a.popup.hide();
                        if a.dock.entries[i].kind == Kind::Tray {
                            let (r, top) = a.dock.tray_button(i);
                            // Görev çubuğunda ses/ağ kendi simgelerinde: ok yalnızca uygulamalar ve parlaklık.
                            let mode = if a.dock.taskbar() { "tray" } else { "full" };
                            a.send_bus(&Event::Custom {
                                name: "tray-toggle".into(),
                                data: serde_json::json!({ "l": r.left, "t": r.top, "r": r.right, "b": r.bottom, "dock_top": top, "side": a.dock.side() as u8, "mode": mode }),
                            });
                        } else if a.dock.entries[i].kind == Kind::Folder {
                            a.dock.stack_menu(i);
                            a.after_modal();
                        } else {
                            // Birden çok pencere varken hiçbiri önde değilse hangisini
                            // istediğini tahmin etme: önizlemeden seçtir. Öndeyse sırayla dön.
                            let e = &a.dock.entries[i];
                            let fg = GetForegroundWindow();
                            if e.kind == Kind::App && e.windows.len() > 1 && !e.windows.contains(&fg) {
                                a.show_preview(i);
                            } else {
                                a.dock.activate(i, fg);
                            }
                        }
                    }
                    if a.sync_pending {
                        a.refresh_windows();
                    }
                });
                LRESULT(0)
            }
            WM_MBUTTONUP => {
                // Orta tık: yeni pencere.
                let (x, y) = xy(lp);
                with_app(|a| {
                    if let Some(i) = a.dock.hit(x, y).filter(|&i| a.dock.entries[i].kind == Kind::App) {
                        a.dock.launch(i);
                    }
                });
                LRESULT(0)
            }
            WM_HOTKEY if wp.0 as i32 == radial::HOTKEY_ID => {
                with_app(|a| a.toggle_radial(false, None));
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                let (x, y) = xy(lp);
                with_app(|a| {
                    let idx = a.dock.hit(x, y);
                    // Durum simgesine sağ tık: ağ → Ağ ve internet ayarları, Bluetooth → Bluetooth ayarları.
                    let page = match a.dock.status_hit(x, y) {
                        Some(dock::Part::Net) => Some("ms-settings:network"),
                        Some(dock::Part::Bluetooth) => Some("ms-settings:bluetooth"),
                        _ => None,
                    };
                    if let (None, Some(page)) = (idx, page) {
                        a.popup.hide();
                        dock::open_uri(page);
                        return;
                    }
                    a.context_menu(idx);
                });
                LRESULT(0)
            }
            WM_TIMER => {
                let id = wp.0;
                with_app(|a| match id {
                    radial::TIMER => a.radial_tick(),
                    dock::TIMER_REGION => a.dock.fit_region(),
                    dock::TIMER_CLEANUP => {
                        let _ = KillTimer(hwnd, id);
                        a.dock.cleanup();
                    }
                    dock::TIMER_AUTOHIDE => a.autohide_tick(),
                    // Kum havuzu: gizli dock'u geri getir, sonra yine gizlensin.
                    sandbox::TIMER_CYCLE => {
                        if a.dock.live_hidden().1 {
                            a.dock.slide(false);
                            a.arm_autohide(2500);
                        }
                    }
                    dock::TIMER_STATUS => {
                        if a.dock.taskbar() {
                            a.dock.status_tick(&a.gfx);
                        } else {
                            let _ = KillTimer(hwnd, id);
                        }
                    }
                    dock::TIMER_TRASH => {
                        if a.dock.cfg.dock.recycle_bin {
                            SetTimer(hwnd, dock::TIMER_TRASH, 3000, None);
                            a.dock.trash_tick(&a.gfx, false);
                        } else {
                            let _ = KillTimer(hwnd, id);
                        }
                    }
                    TIMER_PREVIEW => {
                        let _ = KillTimer(hwnd, id);
                        if let Some(i) = a.dock.hovered() {
                            if a.dock.entries[i].key == a.popup.key && !a.dock.entries[i].windows.is_empty() {
                                a.show_preview(i);
                            }
                        }
                    }
                    TIMER_REFRESH => {
                        let _ = KillTimer(hwnd, id);
                        a.refresh_windows();
                    }
                    TIMER_DISPLAY => {
                        let _ = KillTimer(hwnd, id);
                        a.display_dirty |= DISPLAY_MISSED.swap(false, std::sync::atomic::Ordering::SeqCst);
                        a.display_settled();
                    }
                    TIMER_PENDING => {
                        let _ = KillTimer(hwnd, id);
                        a.drain_events();
                        a.take_config();
                    }
                    TIMER_FS_HIDE => {
                        let _ = KillTimer(hwnd, id);
                        a.hide_for_fullscreen();
                    }
                    TIMER_FS_RESUME => a.wake_from_fullscreen(),
                    TIMER_GRACE => {
                        let _ = KillTimer(hwnd, id);
                        let over_popup = a.popup.mouse_inside && a.popup.mode == Mode::Preview;
                        if a.dock.hovered().is_none() && !over_popup {
                            a.popup.hide();
                        }
                    }
                    _ => {}
                });
                LRESULT(0)
            }
            carlui_core::win::WM_CARLUI_DOCK_HOLD => {
                with_app(|a| {
                    a.start_open = wp.0 != 0;
                    info!("Win menüsü {}", if a.start_open { "açık: dock tutuluyor" } else { "kapandı" });
                    if a.start_open {
                        // Tam ekran (çerçevesiz oyun/video) yüzünden kapalıysa da menüyle
                        // birlikte gelsin; özel tam ekranda menü zaten açılmaz.
                        a.dock.set_suppressed(false);
                        a.dock.show_now();
                    } else {
                        // Menü dock'a tıklanınca kapanır: tıklama işlenmeden gizlenmesin.
                        a.hide_for_fullscreen();
                        a.arm_autohide(900);
                    }
                });
                LRESULT(0)
            }
            tracker::WM_APP_WINDOWS => {
                // Menü açıkken gelen yenileme yutulursa tracker "bekliyor" bayrağı
                // açık kalır ve dock yeni pencereleri bir daha görmez: kısa süre sonra yeniden dene.
                if !with_app(|a| a.refresh_windows()) {
                    SetTimer(hwnd, TIMER_REFRESH, 150, None);
                }
                LRESULT(0)
            }
            tracker::WM_APP_MINMAX => {
                with_app(|a| a.fly(HWND(wp.0 as _), lp.0 != 0));
                LRESULT(0)
            }
            media::WM_APP_MEDIA => {
                with_app(|a| a.media_changed());
                LRESULT(0)
            }
            tracker::WM_APP_LOCATION => {
                tracker::location_handled();
                with_app(|a| a.intellihide_check());
                LRESULT(0)
            }
            input::WM_APP_EDGE => {
                if wp.0 == 1 {
                    with_app(|a| {
                        a.dock.slide(false);
                        // İmleç dock'a hiç girmezse bir süre sonra yine gizlensin.
                        a.arm_autohide(1200);
                    });
                }
                LRESULT(0)
            }
            input::WM_APP_WINKEY => {
                with_app(|a| a.win_key(wp.0));
                LRESULT(0)
            }
            input::WM_APP_CONVERT => {
                procs::converter();
                LRESULT(0)
            }
            WM_APP_BUS => {
                // Menü açıkken yutulursa olay bir sonrakine kadar beklerdi: tam
                // ekranda dock oyunun üstünde kalırdı.
                if !with_app(|a| a.drain_events()) {
                    SetTimer(hwnd, TIMER_PENDING, PENDING_RETRY_MS, None);
                }
                LRESULT(0)
            }
            WM_APP_CONFIG => {
                if !with_app(|a| a.take_config()) {
                    SetTimer(hwnd, TIMER_PENDING, PENDING_RETRY_MS, None);
                }
                LRESULT(0)
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED => {
                // Çözünürlük/ölçek değişince dock aynı ayarlarla yeniden kurulsun.
                // Hemen değil, ekran durulunca: özel tam ekran oyun açılıp kapanırken
                // çözünürlük birkaç kez değişir; oyun sürerken dock hiç kurulmaz.
                if !with_app(|a| a.display_dirty = true) {
                    DISPLAY_MISSED.store(true, std::sync::atomic::Ordering::SeqCst);
                }
                SetTimer(hwnd, TIMER_DISPLAY, DISPLAY_SETTLE_MS, None);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

pub(crate) extern "system" fn popup_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_MOUSEMOVE => {
                track_leave(hwnd);
                let (x, y) = xy(lp);
                with_app(|a| {
                    a.popup.mouse_move(x, y);
                    let _ = KillTimer(a.hwnd, TIMER_GRACE);
                    let _ = KillTimer(a.hwnd, dock::TIMER_AUTOHIDE);
                });
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                with_app(|a| {
                    a.popup.mouse_leave();
                    SetTimer(a.hwnd, TIMER_GRACE, 200, None);
                    a.arm_autohide(700);
                });
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let (x, y) = xy(lp);
                with_app(|a| match a.popup.click(x, y) {
                    Some(popup::Action::Activate(w)) => {
                        a.popup.hide();
                        carlui_core::raise::open(w);
                    }
                    Some(popup::Action::Close(w)) => tracker::close(w),
                    Some(popup::Action::Call(cmd)) => {
                        let Some((was, want)) = a.popup.toggle_call(cmd) else { return };
                        // Paylaşılacak ekran Discord'da seçilir: penceresi öne gelsin.
                        if cmd == discord::Cmd::Stream && was.stream == Some(false) {
                            a.popup.hide();
                            carlui_core::raise::open(HWND(was.hwnd as _));
                        }
                        discord::send(cmd, want, a.hwnd);
                    }
                    Some(popup::Action::Media(app, cmd)) => {
                        match cmd {
                            media::Cmd::PlayPause => a.popup.toggle_play(),
                            media::Cmd::Shuffle | media::Cmd::Repeat => a.popup.toggle_extra(cmd),
                            // Kalp tıklama anında dolar; beğenmeyi ada yapar (Web API orada).
                            media::Cmd::Like => {
                                if a.popup.toggle_like() {
                                    a.send_bus(&carlui_core::bus::Event::Custom { name: "media-like".into(), data: serde_json::Value::Null });
                                }
                                return;
                            }
                            _ => {}
                        }
                        // Spotify'ın karıştır/döngüsünü ada yönetir (akıllı karıştırma
                        // ve Web API orada); dock yalnızca ister.
                        let island = matches!(cmd, media::Cmd::Shuffle | media::Cmd::Repeat) && a.popup.extras_from_island();
                        if island {
                            a.send_bus(&carlui_core::bus::Event::Custom {
                                name: "media-extra".into(),
                                data: serde_json::json!({ "shuffle": cmd == media::Cmd::Shuffle }),
                            });
                        } else {
                            media::send(app, cmd, a.hwnd);
                        }
                    }
                    None => {}
                });
                LRESULT(0)
            }
            WM_TIMER => {
                with_app(|a| match wp.0 {
                    popup::TIMER_THUMBS => a.popup.show_thumbs(),
                    popup::TIMER_HIDE => a.popup.finish_hide(),
                    _ => {}
                });
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

pub(crate) extern "system" fn battery_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_MOUSEMOVE => {
                track_leave(hwnd);
                with_app(|a| {
                    if let Some(b) = a.battery.as_mut() {
                        b.enter();
                    }
                    let _ = KillTimer(a.hwnd, dock::TIMER_AUTOHIDE);
                });
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                with_app(|a| {
                    if let Some(b) = a.battery.as_mut() {
                        b.leave();
                    }
                    a.arm_autohide(700);
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                with_app(|a| {
                    if let Some(b) = a.battery.as_mut() {
                        b.press();
                    }
                });
                LRESULT(0)
            }
            battery::WM_APP_BATTERY => {
                with_app(|a| {
                    let pill = a.dock.pill_on_screen();
                    let at = a.dock.clock_center_x();
                    if let Some(b) = a.battery.as_mut() {
                        b.update(&a.gfx);
                        b.follow(pill, at);
                    }
                });
                LRESULT(0)
            }
            WM_TIMER => {
                with_app(|a| {
                    let pill = a.dock.pill_on_screen();
                    let at = a.dock.clock_center_x();
                    if let Some(b) = a.battery.as_mut() {
                        match wp.0 {
                            battery::TIMER_FOLLOW => b.follow(pill, at),
                            battery::TIMER_FOLD => b.fold(),
                            battery::TIMER_PEEK => b.end_peek(),
                            _ => {}
                        }
                    }
                });
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
