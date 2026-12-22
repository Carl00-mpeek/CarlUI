//! Başlat penceresinin mesaj işleyicisi: çizim, fare (tıklama, sürükleme,
//! tekerlek), klavye, odak kaybı, açma/kapama ve veriyolu mesajları.

use super::*;

pub(crate) unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(hwnd, &mut ps);
            with_app(|a| a.paint().ok());
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_CARLUI_START => {
            // wParam 1: test için durum dökümü.
            with_app(|a| if wp.0 == 1 { a.dump() } else { a.toggle() });
            LRESULT(0)
        }
        WM_APP_APPS => {
            with_app(|a| {
                a.refresh_list();
                a.invalidate();
            });
            LRESULT(0)
        }
        icons::WM_APP_ICON => {
            // Bir simge hazır: menü açıksa yeniden çiz (gizliyken bir sonraki açılışta çizilir).
            with_app(|a| {
                if a.visible {
                    a.invalidate();
                }
            });
            LRESULT(0)
        }
        WM_APP_WARM => {
            with_app(|a| a.warm());
            LRESULT(0)
        }
        WM_APP_FRAME => {
            with_app(|a| a.frame());
            LRESULT(0)
        }
        outside::WM_APP_OUTSIDE => {
            with_app(|a| {
                if a.visible {
                    a.outside_at = Some(Instant::now());
                    a.hide();
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            with_app(|a| {
                let (x, y) = xy(lp);
                a.mouse = (x / a.scale, y / a.scale);
                if let Some((_, _, p0)) = a.press {
                    if !a.drag && ((a.mouse.0 - p0.0).powi(2) + (a.mouse.1 - p0.1).powi(2)) > 36.0 {
                        a.drag = true;
                    }
                }
                // Sürüklerken kenara yaklaşınca kaydır.
                if a.drag {
                    let c = view::clip();
                    if a.mouse.1 > c.bottom() - 20.0 {
                        a.scroll = (a.scroll + 8.0).min(a.max_scroll);
                    } else if a.mouse.1 < c.y + 20.0 && a.mouse.1 > c.y {
                        a.scroll = (a.scroll - 8.0).max(0.0);
                    }
                }
                let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut tme);
                a.invalidate();
            });
            LRESULT(0)
        }
        0x02A3 /* WM_MOUSELEAVE */ => {
            with_app(|a| {
                if a.press.is_none() {
                    a.mouse = (-1.0, -1.0);
                    a.invalidate();
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            with_app(|a| {
                a.all.clear();
                let (x, y) = xy(lp);
                a.mouse = (x / a.scale, y / a.scale);
                if !a.visible {
                    return;
                }
                match a.hit_at(a.mouse) {
                    Some(Act::Tile(f, i)) => {
                        a.finish_rename();
                        a.press = Some((f, i, a.mouse));
                        a.drag = false;
                        SetCapture(hwnd);
                    }
                    Some(act) => a.act(act),
                    None => {
                        a.finish_rename();
                        a.invalidate();
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            with_app(|a| {
                let (x, y) = xy(lp);
                a.mouse = (x / a.scale, y / a.scale);
                if let Some((f, i, _)) = a.press {
                    let _ = ReleaseCapture();
                    if a.drag {
                        a.drop_drag();
                    } else {
                        a.press = None;
                        a.open_tile(f, i);
                    }
                    a.press = None;
                    a.drag = false;
                    a.invalidate();
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            with_app(|a| {
                let (x, y) = xy(lp);
                a.mouse = (x / a.scale, y / a.scale);
                let act = a.hit_at(a.mouse);
                a.context(act);
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            with_app(|a| {
                let d = (wp.0 >> 16) as i16 as f32 / 120.0;
                a.scroll = (a.scroll - d * 70.0).clamp(0.0, a.max_scroll);
                a.invalidate();
            });
            LRESULT(0)
        }
        // Ctrl+A ile seçili yazıda Delete, Geri gibi hepsini siler.
        WM_KEYDOWN if wp.0 == VK_DELETE.0 as usize && with_app(|a| a.all.on()) == Some(true) => wnd_proc(hwnd, WM_CHAR, WPARAM(0x08), lp),
        WM_CHAR => {
            with_app(|a| a.char(wp.0 as u16));
            LRESULT(0)
        }
        WM_ACTIVATE => {
            // Odak başka yere gitti: kapan. (Sağ tık menüsü açıkken `with_app`
            // meşgul olduğu için bu mesaj yok sayılır.)
            if wp.0 & 0xFFFF == 0 {
                with_app(|a| a.hide());
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_DPICHANGED => {
            with_app(|a| {
                a.scale = (wp.0 & 0xFFFF) as f32 / 96.0;
                a.rt = None;
                a.invalidate();
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
