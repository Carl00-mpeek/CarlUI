//! Klavye ve fare kancaları ile düzenleyici penceresinin mesajları.

use super::*;

pub(super) fn down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) < 0 }
}

pub(super) fn mods_now() -> u32 {
    (down(VK_CONTROL) as u32) | (down(VK_MENU) as u32) << 1 | (down(VK_SHIFT) as u32) << 2 | ((down(VK_LWIN) || down(VK_RWIN)) as u32) << 3
}

pub(super) unsafe extern "system" fn kb_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        let msg = wp.0 as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let injected = k.flags.0 & LLKHF_INJECTED.0 != 0;
        let island = HWND(HWND_ISLAND.load(Ordering::Relaxed) as _);
        if PASSIVE.load(Ordering::Relaxed) && !injected {
            // Düzenleyici oyun üstünde açık: tuşlar oyuna gitmesin.
            if is_down {
                let _ = PostMessageW(island, WM_APP_SHOT_KEY, WPARAM(k.vkCode as usize), LPARAM(down(VK_CONTROL) as isize));
                let mut state = [0u8; 256];
                for vk in [VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_CONTROL, VK_MENU, VK_RMENU, VK_LCONTROL, VK_RCONTROL] {
                    if down(vk) {
                        state[vk.0 as usize] = 0x80;
                    }
                }
                if GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0 {
                    state[VK_CAPITAL.0 as usize] = 1;
                }
                let mut buf = [0u16; 4];
                let layout = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None));
                let n = ToUnicodeEx(k.vkCode, k.scanCode, &state, &mut buf, 4, layout);
                if n > 0 && !(down(VK_CONTROL) && !down(VK_MENU)) {
                    for c in char::decode_utf16(buf[..n as usize].iter().copied()).flatten() {
                        let _ = PostMessageW(island, WM_APP_SHOT_CHAR, WPARAM(c as usize), LPARAM(0));
                    }
                }
            }
            // Değiştiriciler geçsin (sistem durumları bozulmasın), gerisi yutulur.
            let vk = VIRTUAL_KEY(k.vkCode as u16);
            if ![VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_CONTROL, VK_LCONTROL, VK_RCONTROL, VK_MENU, VK_LMENU, VK_RMENU].contains(&vk) {
                return LRESULT(1);
            }
        } else if !injected {
            let want = SHOT_VK.load(Ordering::Relaxed);
            if want != 0 && k.vkCode == want {
                if is_down && mods_now() == SHOT_MODS.load(Ordering::Relaxed) {
                    SWALLOW_UP.store(want, Ordering::Relaxed);
                    let _ = PostMessageW(island, WM_APP_SHOT, WPARAM(0), LPARAM(0));
                    return LRESULT(1);
                }
                if !is_down && SWALLOW_UP.swap(0, Ordering::Relaxed) == want {
                    return LRESULT(1);
                }
            }
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

pub(super) unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && PASSIVE.load(Ordering::Relaxed) {
        let m = &*(lp.0 as *const MSLLHOOKSTRUCT);
        let msg = wp.0 as u32;
        let ov = HWND(OVERLAY_HWND.load(Ordering::Relaxed) as _);
        let packed = LPARAM(((m.pt.y as i64) << 32 | (m.pt.x as u32 as i64)) as isize);
        match msg {
            WM_MOUSEMOVE => {
                let _ = PostMessageW(ov, WM_APP_SHOT_MOUSE, WPARAM(msg as usize), packed);
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP => {
                let _ = PostMessageW(ov, WM_APP_SHOT_MOUSE, WPARAM(msg as usize), packed);
                return LRESULT(1);
            }
            WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_MBUTTONUP | WM_MOUSEWHEEL | WM_MOUSEHWHEEL | WM_LBUTTONDBLCLK => return LRESULT(1),
            _ => {}
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

pub(super) extern "system" fn overlay_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let pt = |lp: LPARAM| ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32);
        match msg {
            WM_PAINT => {
                // Ada meşgulse (pencere açılırken eşzamanlı gelen ilk WM_PAINT) geçersiz
                // bırak: Windows boşalınca yeniden ister. Doğrulansaydı donmuş kare ilk
                // fare hareketine kadar hiç çizilmiyordu.
                let busy = with_app(|a| {
                    if let Some(o) = a.shots.overlay.as_mut() {
                        o.paint();
                    } else {
                        let _ = ValidateRect(hwnd, None);
                    }
                })
                .is_none();
                if busy {
                    let _ = DefWindowProcW(hwnd, msg, wp, lp);
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_TIMER if wp.0 == overlay::MORE_TIMER => {
                with_app(|a| {
                    if let Some(o) = a.shots.overlay.as_mut() {
                        o.tick();
                    }
                });
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_MOUSEACTIVATE if PASSIVE.load(Ordering::Relaxed) => LRESULT(MA_NOACTIVATE as isize),
            WM_SETCURSOR => {
                let c = if TEXT_MODE.load(Ordering::Relaxed) { IDC_IBEAM } else { IDC_CROSS };
                let _ = SetCursor(LoadCursorW(None, c).unwrap_or_default());
                LRESULT(1)
            }
            WM_LBUTTONDOWN => {
                let (x, y) = pt(lp);
                SetCapture(hwnd);
                with_app(|a| a.shot_input(|o| o.down(x, y)));
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let (x, y) = pt(lp);
                let b = wp.0 & 1 != 0;
                with_app(|a| a.shot_input(|o| {
                    o.moved(x, y, b);
                    Out::None
                }));
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let (x, y) = pt(lp);
                let _ = ReleaseCapture();
                with_app(|a| a.shot_input(|o| o.up(x, y)));
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                with_app(|a| a.shot_input(|o| if o.typing() || o.text.is_some() { o.key(0x1B, false) } else { Out::Cancel }));
                LRESULT(0)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                let vk = wp.0 as u16;
                with_app(|a| a.shot_input(|o| o.key(vk, ctrl)));
                LRESULT(0)
            }
            WM_CHAR => {
                if let Some(c) = char::from_u32(wp.0 as u32) {
                    with_app(|a| a.shot_input(|o| {
                        o.char(c);
                        Out::None
                    }));
                }
                LRESULT(0)
            }
            WM_APP_SHOT_MOUSE => {
                // Kancadan gelen ekran koordinatı → pencere içi.
                let (sx, sy) = ((lp.0 & 0xFFFF_FFFF) as u32 as i32, (lp.0 >> 32) as i32);
                let mut p = POINT { x: sx, y: sy };
                let _ = ScreenToClient(hwnd, &mut p);
                let (x, y) = (p.x as f32, p.y as f32);
                let left = down(VK_LBUTTON);
                match wp.0 as u32 {
                    WM_LBUTTONDOWN => with_app(|a| a.shot_input(|o| o.down(x, y))),
                    WM_LBUTTONUP => with_app(|a| a.shot_input(|o| o.up(x, y))),
                    WM_RBUTTONUP => with_app(|a| a.shot_input(|o| if o.typing() || o.text.is_some() { o.key(0x1B, false) } else { Out::Cancel })),
                    _ => with_app(|a| a.shot_input(|o| {
                        o.moved(x, y, left);
                        Out::None
                    })),
                };
                LRESULT(0)
            }
            WM_SIZE => {
                with_app(|a| {
                    if let Some(o) = a.shots.overlay.as_mut() {
                        o.resized();
                    }
                });
                LRESULT(0)
            }
            WM_CLOSE => {
                with_app(|a| a.shot_finish(Out::Cancel));
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
