//! Klavye kancası ile düzenleyici penceresinin mesajları.

use super::*;

pub(super) fn down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) < 0 }
}

pub(super) fn mods_now() -> u32 {
    (down(VK_CONTROL) as u32) | (down(VK_MENU) as u32) << 1 | (down(VK_SHIFT) as u32) << 2 | ((down(VK_LWIN) || down(VK_RWIN)) as u32) << 3
}

thread_local! {
    static KEYS: std::cell::RefCell<keys::Keys> = std::cell::RefCell::default();
}

/// Klavye kancası. Kendi iş parçacığında çalışır: ada çizerken tuşlar beklemez,
/// Windows da kancayı yavaş bulup kaldırmaz.
pub(super) struct KeyHook(u32);

static KB_LIVE: AtomicBool = AtomicBool::new(false);
/// Kancayı söküp yeniden kur (Windows sessizce kaldırmış olabilir).
const REHOOK: u32 = WM_APP;

impl KeyHook {
    pub fn start() -> Self {
        use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new().name("shot-keys".into()).spawn(move || unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            let hook = || {
                let h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_proc), GetModuleHandleW(None).unwrap_or_default(), 0).ok();
                KB_LIVE.store(h.is_some(), Ordering::SeqCst);
                if h.is_none() {
                    carlui_core::warn!("ekran görüntüsü kısayolu dinlenemiyor");
                }
                h
            };
            let mut msg = MSG::default();
            // Kuyruk, numara verilmeden önce kurulsun: kapatma iletisi kaybolmasın.
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            let mut now = hook();
            let _ = tx.send(GetCurrentThreadId());
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == REHOOK {
                    if let Some(h) = now.take() {
                        let _ = UnhookWindowsHookEx(h);
                    }
                    now = hook();
                }
            }
            if let Some(h) = now {
                let _ = UnhookWindowsHookEx(h);
            }
            KB_LIVE.store(false, Ordering::SeqCst);
        });
        Self(rx.recv().unwrap_or(0))
    }

    pub fn live(&self) -> bool {
        KB_LIVE.load(Ordering::SeqCst)
    }

    pub fn renew(&self) {
        unsafe {
            let _ = PostThreadMessageW(self.0, REHOOK, WPARAM(0), LPARAM(0));
        }
    }
}

impl Drop for KeyHook {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.0, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

/// Tuşun öndeki uygulamanın klavye düzeninde yazdığı karakterler.
pub(super) unsafe fn typed(vk: u32, scan: u32, state: &mut [u8; 256]) -> Vec<char> {
    if GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0 {
        state[VK_CAPITAL.0 as usize] = 1;
    }
    let mut buf = [0u16; 4];
    let layout = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None));
    let n = ToUnicodeEx(vk, scan, state, &mut buf, 4, layout);
    char::decode_utf16(buf[..n.clamp(0, 4) as usize].iter().copied()).flatten().collect()
}

/// Basılan tuşu ve (varsa) yazdığı karakteri düzenleyiciye gönderir.
unsafe fn send_key(island: HWND, k: &KBDLLHOOKSTRUCT) {
    let _ = PostMessageW(island, WM_APP_SHOT_KEY, WPARAM(k.vkCode as usize), LPARAM(down(VK_CONTROL) as isize));
    // Uzak masaüstü ve ekran klavyesi karakteri doğrudan yollayabilir.
    if k.vkCode == VK_PACKET.0 as u32 {
        let _ = PostMessageW(island, WM_APP_SHOT_CHAR, WPARAM(k.scanCode as usize), LPARAM(0));
        return;
    }
    let mut state = [0u8; 256];
    for vk in [VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_CONTROL, VK_MENU, VK_RMENU, VK_LCONTROL, VK_RCONTROL] {
        if down(vk) {
            state[vk.0 as usize] = 0x80;
        }
    }
    let chars = typed(k.vkCode, k.scanCode, &mut state);
    if !(down(VK_CONTROL) && !down(VK_MENU)) {
        for c in chars {
            let _ = PostMessageW(island, WM_APP_SHOT_CHAR, WPARAM(c as usize), LPARAM(0));
        }
    }
}

pub(super) unsafe extern "system" fn kb_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        let msg = wp.0 as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let injected = k.flags.0 & LLKHF_INJECTED.0 != 0;
        let island = HWND(HWND_ISLAND.load(Ordering::Relaxed) as _);
        let vk = VIRTUAL_KEY(k.vkCode as u16);
        // Ctrl, Alt ya da Win ile basılan ses tuşu başka bir kısayol olabilir.
        if mods_now() & !4 == 0 && volkeys::key(vk, is_down) {
            return LRESULT(1);
        }
        // Başka programın gönderdiği tuş (AnyDesk, tuş eşleme) düzenleyiciye yazar
        // ama onu açmaz.
        let open = PASSIVE.load(Ordering::Relaxed);
        if !injected || open || !is_down {
            let now = windows::Win32::System::SystemInformation::GetTickCount64();
            let press = keys::Press { vk: k.vkCode as u8, down: is_down, open, held: down(vk), alt: down(VK_MENU), now };
            match KEYS.with_borrow_mut(|s| s.way(&press)) {
                keys::Way::Eat => return LRESULT(1),
                keys::Way::Take => {
                    send_key(island, k);
                    return LRESULT(1);
                }
                keys::Way::Leave => {
                    let _ = PostMessageW(island, WM_APP_SHOT_LEAVE, WPARAM(0), LPARAM(0));
                }
                keys::Way::Pass if open => {}
                keys::Way::Pass => {
                    let want = SHOT_VK.load(Ordering::Relaxed);
                    if !injected && want != 0 && k.vkCode == want && is_down && mods_now() == SHOT_MODS.load(Ordering::Relaxed) {
                        KEYS.with_borrow_mut(|s| s.open_with(want as u8, now));
                        let _ = PostMessageW(island, WM_APP_SHOT, WPARAM(0), LPARAM(0));
                        return LRESULT(1);
                    }
                }
            }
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
            WM_MOUSEACTIVATE if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE.0 != 0 => LRESULT(MA_NOACTIVATE as isize),
            WM_SETCURSOR if mouse::OWN.load(Ordering::Relaxed) => {
                let _ = SetCursor(None);
                LRESULT(1)
            }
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
            // Kanca hareketi görüyorsa ikinci kez işlenmesin. Yönetici penceresi
            // öndeyken görmeyebilir; o zaman pencereye gelen hareket kullanılır.
            WM_MOUSEMOVE if mouse::OWN.load(Ordering::Relaxed) || mouse::HEARD.load(Ordering::Relaxed) => LRESULT(0),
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
                let (sx, sy) = if wp.0 as u32 == WM_MOUSEMOVE { mouse::take_pos() } else { ((lp.0 & 0xFFFF_FFFF) as u32 as i32, (lp.0 >> 32) as i32) };
                let mut p = POINT { x: sx, y: sy };
                let _ = ScreenToClient(hwnd, &mut p);
                let (x, y) = (p.x as f32, p.y as f32);
                let left = mouse::LEFT.load(Ordering::Relaxed);
                match wp.0 as u32 {
                    WM_LBUTTONDOWN => with_app(|a| a.shot_input(|o| o.down(x, y))),
                    WM_LBUTTONUP => with_app(|a| a.shot_input(|o| o.up(x, y))),
                    WM_RBUTTONUP => with_app(|a| a.shot_input(|o| if o.typing() || o.text.is_some() { o.key(0x1B, false) } else { Out::Cancel })),
                    _ => with_app(|a| a.shot_input(|o| {
                        o.moved(x, y, left);
                        if mouse::OWN.load(Ordering::Relaxed) {
                            o.redraw();
                        }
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
