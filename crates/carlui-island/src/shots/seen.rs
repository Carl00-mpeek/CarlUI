//! Oyunun üstünde açılan pencere gerçekten görünüyor mu? Oyun ekranı tek başına
//! kullanıyorsa pencere açılır ama görünmez; Windows bunu bildirmez. Köşeye küçük,
//! soluk bir işaret konur, ekrana basılan kareler okunup işaret orada mı diye
//! bakılır. Oyuna dokunulmaz, odak alınmaz.

use super::*;

/// İşaretin kenarı ve bir karesi, piksel.
const SIDE: i32 = 16;
const CELL: i32 = 4;
/// Ekran kartının ve 254 opaklığın payı.
const NEAR: u8 = 6;
const PATIENCE: Duration = Duration::from_millis(300);

static GEN: AtomicU32 = AtomicU32::new(0);

/// İşaretin kareleri: sırayla iki gri (dama deseni).
fn cell(x: i32, y: i32) -> u8 {
    if (x / CELL + y / CELL) % 2 == 0 { 40 } else { 90 }
}

/// Karenin sol üst köşesinde işaret var mı?
fn shows((w, h, px): &(u32, u32, Vec<u8>)) -> bool {
    if (*w as i32) < SIDE || (*h as i32) < SIDE {
        return false;
    }
    (0..SIDE).all(|y| {
        (0..SIDE).all(|x| {
            let i = (y as usize * *w as usize + x as usize) * 4;
            px.get(i..i + 3).is_some_and(|c| c.iter().all(|v| v.abs_diff(cell(x, y)) <= NEAR))
        })
    })
}

/// Ayrı iş parçacığında bakar; sonuç `WM_APP_SHOT_SEEN` ile adaya döner.
pub(super) fn check(island: HWND, mon: HMONITOR, area: RECT) -> u32 {
    let gen = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let (island, mon) = (island.0 as isize, mon.0 as isize);
    let answer = move |ok: bool| unsafe {
        let _ = PostMessageW(HWND(island as _), WM_APP_SHOT_SEEN, WPARAM(ok as usize), LPARAM(gen as isize));
    };
    let run = move || {
        let t = Instant::now();
        let ok = look(HMONITOR(mon as _), area);
        info!("işaret ekranda {} ({} ms)", if ok { "görünüyor" } else { "görünmüyor" }, t.elapsed().as_millis());
        answer(ok);
    };
    if std::thread::Builder::new().name("shot-seen".into()).spawn(run).is_err() {
        answer(false);
    }
    gen
}

/// Ekranın köşesindeki işaret; bırakılınca kalkar.
struct Mark(HWND);

impl Mark {
    fn new(area: RECT) -> Option<Self> {
        unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        unsafe {
            let inst = GetModuleHandleW(None).unwrap_or_default();
            let class = w!("CarlUI.ShotMark");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: class, ..Default::default() });
            let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
            let hwnd = CreateWindowExW(ex, class, w!(""), WS_POPUP, area.left, area.top, SIDE, SIDE, None, None, inst, None).ok()?;
            let mark = Self(hwnd);
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 254, LWA_ALPHA).ok()?;
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            Some(mark)
        }
    }

    fn draw(&self) {
        unsafe {
            let dc = GetDC(self.0);
            for y in (0..SIDE).step_by(CELL as usize) {
                for x in (0..SIDE).step_by(CELL as usize) {
                    let brush = CreateSolidBrush(COLORREF(cell(x, y) as u32 * 0x01_01_01));
                    FillRect(dc, &RECT { left: x, top: y, right: x + CELL, bottom: y + CELL }, brush);
                    let _ = DeleteObject(brush);
                }
            }
            ReleaseDC(self.0, dc);
            let _ = GdiFlush();
        }
    }
}

impl Drop for Mark {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

fn look(mon: HMONITOR, area: RECT) -> bool {
    let Some(watch) = capture::Watch::open(mon).filter(|w| !w.turned) else { return false };
    let Some(mark) = Mark::new(area) else { return false };
    let t = Instant::now();
    mark.draw();
    while t.elapsed() < PATIENCE {
        match watch.next(60) {
            Some(f) if shows(&f) => return true,
            Some(_) => std::thread::sleep(Duration::from_millis(4)),
            // Kare yalnız ekran değişince gelir.
            None => mark.draw(),
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(c: impl Fn(i32, i32) -> u8) -> (u32, u32, Vec<u8>) {
        (320, 200, (0..320 * 200).flat_map(|i| { let v = c(i % 320, i / 320); [v, v, v, 255] }).collect())
    }

    #[test]
    fn mark_is_seen_only_when_it_is_there() {
        assert!(shows(&screen(|x, y| cell(x, y) + 1)));
        for c in [0, 40, 65, 90, 255] {
            assert!(!shows(&screen(|_, _| c)));
        }
        assert!(!shows(&(8, 8, vec![0; 8 * 8 * 4])));
    }
}