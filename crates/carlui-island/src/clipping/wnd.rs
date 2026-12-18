//! Pano penceresinin mesajları.

use super::*;

/// Panoya ait pencere mesajları; ilgisizse None.
pub(crate) fn window_message(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    unsafe {
        match msg {
            WM_CLIPBOARDUPDATE => {
                with_app(|a| a.on_clipboard_update());
                Some(LRESULT(0))
            }
            WM_APP_CLIP => {
                with_app(|a| {
                    if a.clip.open {
                        a.clip.rebuild();
                        a.refresh_clip();
                    }
                });
                Some(LRESULT(0))
            }
            WM_CARLUI_SEARCH if wp.0 == 1 => {
                with_app(|a| a.toggle_clip());
                Some(LRESULT(0))
            }
            WM_HOTKEY if wp.0 as i32 == HOTKEY_CLIP => {
                with_app(|a| if searching::game_in_front() { a.hotkey_in_game(lp) } else { a.toggle_clip() });
                Some(LRESULT(0))
            }
            editor::WM_APP_EDIT_DONE => {
                with_app(|a| a.edit_done());
                Some(LRESULT(0))
            }
            WM_TIMER if wp.0 == TIMER_PASTE => {
                let _ = KillTimer(hwnd, TIMER_PASTE);
                write::paste();
                Some(LRESULT(0))
            }
            _ => None,
        }
    }
}

/// Pano panelinin kendi penceresi: fare, tekerlek, tuşlar, odak.
pub(super) extern "system" fn pop_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_TIMER && wp.0 == island::TIMER_REGION {
            with_app(|a| a.pop.region_done());
            return LRESULT(0);
        }
        if msg == WM_TIMER && wp.0 == TIMER_CARD {
            with_app(|a| a.card_ready());
            return LRESULT(0);
        }
        if msg == WM_TIMER && wp.0 == TIMER_UNDO {
            with_app(|a| a.undo_tick());
            return LRESULT(0);
        }
        if msg == WM_TIMER && wp.0 == TIMER_HOVER {
            let _ = KillTimer(hwnd, TIMER_HOVER);
            with_app(|a| {
                // Fare hâlâ resmin üstündeyse büyüt.
                let mut p = cursor();
                let _ = ScreenToClient(hwnd, &mut p);
                if a.clip.open && a.pop.hit(p.x, p.y) == Hit::Preview && a.pop.preview_is_image() && GetForegroundWindow() == hwnd {
                    a.open_view_card();
                }
            });
            return LRESULT(0);
        }
        if !with_app(|a| a.clip.open).unwrap_or(false) {
            return match msg {
                WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
                _ => DefWindowProcW(hwnd, msg, wp, lp),
            };
        }
        match msg {
            // Düzenleyici açıkken panele tıklamak odağı ondan almasın (Kaydet/X için);
            // oyun üstünde de odak oyunda kalır.
            WM_MOUSEACTIVATE => LRESULT(if editor::is_open() || clipgame::active() { MA_NOACTIVATE } else { MA_ACTIVATE } as isize),
            clipgame::WM_APP_CLIP_KEY => {
                with_app(|a| a.on_clip_key(VIRTUAL_KEY(wp.0 as u16)));
                LRESULT(0)
            }
            clipgame::WM_APP_CLIP_CHAR => {
                with_app(|a| {
                    if a.pop.card_open() || a.viewer.is_open() {
                        return;
                    }
                    let o = a.clip.char(wp.0 as u16);
                    a.clip_outcome(o);
                });
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32;
                let (x, y) = screen_to_client(hwnd, lp);
                with_app(|a| {
                    let keys = wp.0 & 0xFFFF;
                    let (ctrl, shift) = (keys & 0x8 != 0, keys & 0x4 != 0);
                    if a.viewer.is_open() {
                        let p = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
                        a.viewer.zoom(if delta > 0.0 { 1.2 } else { 1.0 / 1.2 }, Some(p));
                        return;
                    }
                    let card = a.pop.card_open().then_some(());
                    if card.is_some() {
                        return;
                    }
                    if let Some(at) = a.pop.preview_point(x, y) {
                        let px = delta / 120.0 * 90.0 * a.pop.s;
                        if ctrl {
                            a.pop.preview_zoom(if delta > 0.0 { 1.15 } else { 1.0 / 1.15 }, Some(at));
                        } else if shift {
                            a.pop.preview_scroll(-px, 0.0);
                        } else {
                            a.pop.preview_scroll(0.0, -px);
                        }
                    } else if card.is_none() && a.clip.wheel((delta / 40.0).round() as i32) {
                        a.refresh_clip();
                    }
                });
                LRESULT(0)
            }
            WM_MOUSEHWHEEL => {
                let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32;
                with_app(|a| a.pop.preview_scroll(delta / 120.0 * 90.0 * a.pop.s, 0.0));
                LRESULT(0)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let handled = with_app(|a| a.on_clip_key(VIRTUAL_KEY(wp.0 as u16))).unwrap_or(false);
                if handled { LRESULT(0) } else { DefWindowProcW(hwnd, msg, wp, lp) }
            }
            WM_CHAR => {
                with_app(|a| {
                    if a.pop.card_open() || a.viewer.is_open() {
                        return;
                    }
                    let o = a.clip.char(wp.0 as u16);
                    a.clip_outcome(o);
                });
                LRESULT(0)
            }
            WM_ACTIVATE => {
                // Odak kartın düzenleyicisine geçtiyse panel açık kalır.
                if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE && (!editor::is_open() || HWND(lp.0 as _) != editor::hwnd()) {
                    with_app(|a| a.close_clip(false));
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                with_app(|a| a.close_clip(true));
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let (x, y) = xy(lp);
                with_app(|a| {
                    if a.dragging == Hit::Preview {
                        a.pop.preview_drag(x, y);
                        return;
                    }
                    let p = cursor();
                    if (p.x, p.y) == a.last_mouse {
                        return;
                    }
                    a.last_mouse = (p.x, p.y);
                    let h = a.pop.hit(x, y);
                    if let Hit::ClipRow(i) = h {
                        if a.clip.hover(i) {
                            a.refresh_clip();
                        }
                    }
                    // Resmin üstünde biraz bekleyince büyüsün.
                    if h == Hit::Preview && a.pop.preview_is_image() {
                        if !HOVER_BLOCK.load(Ordering::Relaxed) && !a.viewer.is_open() {
                            SetTimer(hwnd, TIMER_HOVER, HOVER_MS.load(Ordering::Relaxed), None);
                        }
                    } else {
                        HOVER_BLOCK.store(false, Ordering::Relaxed);
                        let _ = KillTimer(hwnd, TIMER_HOVER);
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let (x, y) = xy(lp);
                with_app(|a| {
                    let h = a.pop.hit(x, y);
                    a.pressed = h;
                    // Metin önizlemesi ve resim kartı sürüklenir; resim önizlemesi tıklanır.
                    let pan = h == Hit::Preview && !a.pop.preview_is_image() && !a.viewer.is_open();
                    if pan {
                        a.dragging = Hit::Preview;
                        SetCapture(hwnd);
                        a.pop.preview_drag_start(x, y);
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let (x, y) = xy(lp);
                with_app(|a| {
                    let pressed = std::mem::replace(&mut a.pressed, Hit::None);
                    if a.dragging == Hit::Preview {
                        a.dragging = Hit::None;
                        let _ = ReleaseCapture();
                        // Metne kımıldamadan tıklandıysa: yerinde düzenle.
                        if a.pop.preview_drag_end(x, y) && pressed == Hit::Preview {
                            let o = a.clip.run(Act::Edit);
                            a.clip_outcome(o);
                        }
                        return;
                    }
                    let h = a.pop.hit(x, y);
                    if a.viewer.is_open() {
                        // Resim açıkken panele tıklamak resmi geri gönderir.
                        a.close_card();
                        return;
                    }
                    if a.pop.card_open() {
                        match (h, pressed) {
                            (Hit::CardBtn(0), Hit::CardBtn(0)) => editor::commit(true),
                            (Hit::CardBtn(1), Hit::CardBtn(1)) => editor::commit(false),
                            // Kartın dışına tıklama: kaydedip kapat.
                            (Hit::None, Hit::None) => {
                                if editor::is_open() {
                                    editor::commit(true);
                                } else {
                                    a.close_card();
                                }
                            }
                            _ => editor::focus(),
                        }
                        return;
                    }
                    if h != pressed {
                        return;
                    }
                    // Silme sorusu açıkken ✓/✗ dışındaki her tıklama soruyu kapatır;
                    // çöp kutusuna ikinci kez basmak da vazgeçmektir (çift tık kazayla silmesin).
                    if matches!(h, Hit::Card) {
                        return;
                    }
                    if !matches!(h, Hit::ClipBtn(7)) && a.clip.cancel_clear() {
                        a.clip_outcome(ClipOut::Redraw);
                    }
                    if !matches!(h, Hit::ClipBtn(4)) && a.clip.cancel_delete() {
                        if matches!(h, Hit::ClipBtn(2) | Hit::ClipBtn(5)) {
                            a.clip_outcome(ClipOut::Redraw);
                            return;
                        }
                        a.clip_outcome(ClipOut::Redraw);
                    }
                    let o = match h {
                        Hit::ClipRow(i) => a.clip.click(i, GetDoubleClickTime()),
                        Hit::ClipBtn(0) => a.clip.run(Act::Edit),
                        Hit::ClipBtn(1) => a.clip.run(Act::Pin),
                        Hit::ClipBtn(2) | Hit::ClipBtn(4) => a.clip.run(Act::Delete),
                        Hit::ClipBtn(6) => a.clip.undo(),
                        Hit::ClipBtn(7) => a.clip.clear_button(),
                        Hit::ClipBtn(3) | Hit::Preview => {
                            a.open_view_card();
                            ClipOut::Nothing
                        }
                        _ => ClipOut::Nothing,
                    };
                    a.clip_outcome(o);
                });
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                let (x, y) = xy(lp);
                with_app(|a| {
                    if let Hit::ClipRow(i) = a.pop.hit(x, y) {
                        let o = a.clip.context(i);
                        a.clip_outcome(o);
                    }
                });
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
