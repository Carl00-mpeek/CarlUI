//! Ana pencerenin mesajları.

use super::*;

/// Fare noktası (fiziksel piksel); Windows 10 camında başlık şeridi düşülür.
pub(super) fn xy(hwnd: HWND, lp: LPARAM) -> (f32, f32) {
    ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32 - carlui_ui::caption::inset(hwnd) as f32)
}

pub(super) unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(hwnd, &mut ps);
            with_app(|a| a.paint(ps.rcPaint).ok());
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            with_app(|a| a.invalidate());
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_TICK => {
            with_app(|a| {
                a.tick();
                if a.tab == Tab::Startup {
                    if let Some(s) = a.startup_slot.lock().ok().and_then(|mut s| s.take()) {
                        a.startup = Some(s);
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_HOVER => {
            let _ = KillTimer(hwnd, TIMER_HOVER);
            with_app(|a| {
                if let Some(r) = a.hover_pending.take() {
                    let _ = InvalidateRect(hwnd, Some(&r), false);
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_ANIM => {
            with_app(|a| {
                if !groups::animating(a) {
                    let _ = KillTimer(hwnd, TIMER_ANIM);
                }
                a.invalidate();
            });
            LRESULT(0)
        }
        WM_APP_SIGNED => {
            with_app(|a| {
                if let Some(s) = a.startup_slot.lock().ok().and_then(|mut s| s.take()) {
                    a.startup = Some(s);
                }
                a.invalidate();
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            with_app(|a| {
                let (x, y) = xy(hwnd, lp);
                let pt = (x / a.scale, y / a.scale);
                // Her fare hareketinde bütün pencereyi (yüzlerce satır + akrilik)
                // yeniden çizmek zayıf ekran kartlarında %15'e varan GPU yiyordu.
                // Vurgu yalnızca imlecin altındaki öğe değişince değişir; o zaman çizilir.
                // Üstelik yalnızca değişen vurgunun bölgesi çizilir (satırdan
                // satıra geçerken iki satır), pencerenin tamamı değil.
                let dirty = carlui_ui::paint::hover_dirty(&a.hits, a.mouse, pt);
                a.mouse = pt;
                if let Some(d) = dirty {
                    let s = a.scale;
                    let band = carlui_ui::caption::inset(hwnd);
                    let r = RECT { left: (d.x * s).floor() as i32 - 2, top: (d.y * s).floor() as i32 - 2 + band, right: (d.right() * s).ceil() as i32 + 2, bottom: (d.bottom() * s).ceil() as i32 + 2 + band };
                    let since = a.last_paint.elapsed().as_millis();
                    if since >= HOVER_FRAME_MS && a.hover_pending.is_none() {
                        let _ = InvalidateRect(hwnd, Some(&r), false);
                    } else {
                        // Hızlı harekette bölgeler birikir, kalan süre dolunca tek seferde çizilir.
                        let first = a.hover_pending.is_none();
                        let p = a.hover_pending.get_or_insert(r);
                        *p = RECT { left: p.left.min(r.left), top: p.top.min(r.top), right: p.right.max(r.right), bottom: p.bottom.max(r.bottom) };
                        if first {
                            SetTimer(hwnd, TIMER_HOVER, (HOVER_FRAME_MS.saturating_sub(since) as u32).max(1), None);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            with_app(|a| {
                let (x, y) = xy(hwnd, lp);
                let pt = (x / a.scale, y / a.scale);
                if a.filter_all.on() {
                    a.filter_all.clear();
                    a.invalidate();
                }
                if let Some(act) = a.hit_at(pt) {
                    a.act(act);
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let target = with_app(|a| {
                let (x, y) = xy(hwnd, lp);
                match a.hit_at((x / a.scale, y / a.scale)) {
                    Some(Act::Proc(pid)) => Some(Act::Proc(pid)),
                    Some(Act::Group(k)) | Some(Act::Expand(k)) => Some(Act::Group(k)),
                    _ => None,
                }
            })
            .flatten();
            if let Some(sel) = target {
                with_app(|a| a.context_menu(sel));
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            with_app(|a| {
                let d = (wp.0 >> 16) as i16 as f32 / 120.0;
                let max = a.max_scroll.get(&a.tab).copied().unwrap_or(0.0);
                let s = a.scroll.entry(a.tab).or_insert(0.0);
                *s = (*s - d * 90.0).clamp(0.0, max);
                a.invalidate();
            });
            LRESULT(0)
        }
        WM_CHAR => {
            with_app(|a| {
                if !matches!(a.tab, Tab::Processes | Tab::Startup) {
                    return;
                }
                if a.filter_all.apply(&mut a.filter, wp.0 as u32, false) {
                    if a.filter.is_empty() {
                        a.scroll.insert(a.tab, 0.0);
                    }
                    a.invalidate();
                    return;
                }
                let c = char::from_u32(wp.0 as u32).unwrap_or('\0');
                match c {
                    '\u{8}' => {
                        a.filter.pop();
                    }
                    '\u{1b}' => a.filter.clear(),
                    c if !c.is_control() => a.filter.push(c),
                    _ => return,
                }
                a.scroll.insert(a.tab, 0.0);
                a.invalidate();
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if VIRTUAL_KEY(wp.0 as u16) == VK_DELETE {
                with_app(|a| {
                    // Süzgeç seçiliyken Delete yazıyı siler, süreci sonlandırmaz.
                    if a.filter_all.on() {
                        a.filter_all.clear();
                        a.filter.clear();
                        a.scroll.insert(a.tab, 0.0);
                        a.invalidate();
                    } else if a.tab == Tab::Processes {
                        a.act(Act::Kill);
                    }
                });
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_DPICHANGED => {
            with_app(|a| {
                a.scale = (wp.0 & 0xFFFF) as f32 / 96.0;
                a.rt = None;
            });
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let mm = &mut *(lp.0 as *mut MINMAXINFO);
            mm.ptMinTrackSize = POINT { x: 1000, y: 560 };
            LRESULT(0)
        }
        WM_DESTROY => {
            net::stop();
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
