//! Gizli ana pencerenin mesajları.

use super::*;

pub(super) extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_TIMER if wp.0 == TIMER_FULLSCREEN => {
                with_host(check_fullscreen);
                LRESULT(0)
            }
            WM_TIMER if wp.0 == TIMER_FS_SOON => {
                let _ = KillTimer(hwnd, TIMER_FS_SOON);
                with_host(check_fullscreen);
                LRESULT(0)
            }
            WM_TIMER if wp.0 == welcome::TIMER => {
                with_host(|h| {
                    let busy = h.fullscreen.active || fullscreen::query().active;
                    welcome::tick(hwnd, &h.cfg, busy);
                });
                LRESULT(0)
            }
            WM_TIMER if wp.0 == TIMER_REAPPLY => {
                let _ = KillTimer(hwnd, TIMER_REAPPLY);
                with_host(|h| {
                    if hiding(&h.cfg) {
                        taskbar::hide();
                    }
                    h.explorer_hook = hook_explorer(h.explorer_hook);
                });
                LRESULT(0)
            }
            WM_TIMER if wp.0 == TIMER_WINDOWS => {
                with_host(|h| {
                    if h.cfg.tools.window_memory && !h.fullscreen.active {
                        h.windows.snapshot();
                    }
                });
                LRESULT(0)
            }
            WM_TIMER if wp.0 == TIMER_PLAYLIST => {
                with_host(|h| {
                    if !h.fullscreen.active {
                        playlist::tick();
                    }
                });
                LRESULT(0)
            }
            WM_TIMER if wp.0 == TIMER_WINDOWS_BACK => {
                let _ = KillTimer(hwnd, TIMER_WINDOWS_BACK);
                with_host(|h| {
                    if h.cfg.tools.window_memory {
                        // Oyun az önce tam ekrandaydı: geri koyma oyunun üstüne pencere getirip
                        // onu arkaya atabilir (büyütülmüş pencere öne gelir).
                        let recent = h.fullscreen_at.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(30));
                        h.windows.restore(h.fullscreen.active || recent);
                    }
                });
                LRESULT(0)
            }
            WM_POWERBROADCAST if wp.0 == PBT_APMSUSPEND as usize => {
                with_host(|h| {
                    if h.cfg.tools.window_memory {
                        h.windows.snapshot();
                        h.windows.hold();
                    }
                });
                LRESULT(1)
            }
            WM_POWERBROADCAST if wp.0 == PBT_APMRESUMEAUTOMATIC as usize => {
                SetTimer(hwnd, TIMER_WINDOWS_BACK, 3000, None);
                LRESULT(1)
            }
            WM_INPUT => {
                with_host(|h| {
                    click::input(hwnd, lp, &h.cfg.cursor);
                    if !h.fullscreen.active {
                        shake::input(hwnd, &h.cfg.cursor);
                    }
                });
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            shake::FRAME => {
                with_host(|h| shake::tick(&h.cfg.cursor));
                click::tick();
                LRESULT(0)
            }
            WM_TIMER if wp.0 == TIMER_CURSOR => {
                let _ = KillTimer(hwnd, TIMER_CURSOR);
                with_host(|h| {
                    shake::stop();
                    click::stop();
                    if h.cfg.cursor.enabled {
                        pointer::sync(&h.cfg.cursor);
                    }
                });
                LRESULT(0)
            }
            WM_SETTINGCHANGE if wp.0 == SPI_SETCURSORS.0 as usize => {
                SetTimer(hwnd, TIMER_CURSOR, 400, None);
                LRESULT(0)
            }
            WM_SETTINGCHANGE if wp.0 == SPI_SETDESKWALLPAPER.0 as usize => {
                // Yalnızca haber verilir; okuma/çözme işçi iş parçacığında.
                wallpaper::wake();
                LRESULT(0)
            }
            WM_DISPLAYCHANGE => {
                wallpaper::wake();
                SetTimer(hwnd, TIMER_REAPPLY, 800, None);
                with_host(|h| {
                    if h.cfg.tools.window_memory {
                        h.windows.hold();
                    }
                });
                SetTimer(hwnd, TIMER_WINDOWS_BACK, 1500, None);
                LRESULT(0)
            }
            WM_APP_CONFIG => {
                with_host(|h| {
                    let Some(new) = h.pending_cfg.lock().ok().and_then(|mut p| p.take()) else { return };
                    match (hiding(&h.cfg), hiding(&new)) {
                        (false, true) => taskbar::hide(),
                        (true, false) => taskbar::restore(),
                        _ => {}
                    }
                    // Yalnızca sallama/tıklama ayarı değiştiyse imleç setini yeniden üretmeye gerek yok.
                    let mut same = new.cursor.clone();
                    same.shake = h.cfg.cursor.shake;
                    same.click = h.cfg.cursor.click;
                    if !new.cursor.shake {
                        shake::stop();
                    }
                    if !new.cursor.click {
                        click::stop();
                        click::forget();
                    } else if !h.cfg.cursor.click && h.cfg.cursor == same {
                        pointer::warm_click(&new.cursor);
                    }
                    if h.cfg.cursor != same {
                        shake::stop();
                        click::stop();
                        pointer::sync(&new.cursor);
                    }
                    listen_mouse(h.hwnd, &new.cursor, h.fullscreen.active);
                    if h.cfg.shortcuts != new.shortcuts || h.cfg.tools.rename_enabled != new.tools.rename_enabled || h.cfg.tools.disk_enabled != new.tools.disk_enabled || h.cfg.tools.unlock_enabled != new.tools.unlock_enabled {
                        hotkey::register(h.hwnd, &new);
                    }
                    if !new.tools.window_memory {
                        h.windows.clear();
                    }
                    wallpaper::sync(&new.theme);
                    zones::sync(&new, h.fullscreen.active);
                    corners::sync(&new, h.fullscreen.active);
                    filedlg::sync(new.tools.dialog_button, new.tools.dialog_direct);
                    h.cfg = new;
                });
                LRESULT(0)
            }
            WM_HOTKEY if wp.0 == hotkey::VAULT as usize => {
                hotkey::open_vault();
                LRESULT(0)
            }
            WM_HOTKEY => {
                hotkey::tool(wp.0 as i32);
                LRESULT(0)
            }
            WM_QUERYENDSESSION => LRESULT(1),
            WM_ENDSESSION if wp.0 != 0 => {
                with_host(shutdown);
                LRESULT(0)
            }
            WM_CLOSE => {
                with_host(shutdown);
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => {
                let created = with_host(|h| h.taskbar_created).unwrap_or(0);
                if created != 0 && msg == created {
                    // Tray modülü de ikonları yeniden istemek için bu yayını yapar;
                    // yalnızca explorer'ın süreci değiştiyse gerçek bir yeniden başlamadır.
                    let pid = explorer_pid();
                    let same = with_host(|h| std::mem::replace(&mut h.explorer_pid, pid) == pid).unwrap_or(false);
                    if same && pid != 0 {
                        return LRESULT(0);
                    }
                    info!("explorer yeniden başladı");
                    with_host(|h| h.bus.publish(&Event::ExplorerRestarted));
                    // Explorer çubuğu oluşturup bir süre sonra gösteriyor; biraz bekleyip gizle.
                    SetTimer(hwnd, TIMER_REAPPLY, 600, None);
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
        }
    }
}
