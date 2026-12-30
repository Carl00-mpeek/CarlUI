//! Ada penceresinin mesaj işleyicisi: fare, zamanlayıcılar, veriyolu, medya,
//! bildirim ve ses mesajları, kısayol tuşları ve ekran değişiklikleri.

use super::*;

pub(crate) extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(r) = clipping::window_message(hwnd, msg, wp, lp) {
        return r;
    }
    if let Some(r) = searching::window_message(hwnd, msg, wp, lp) {
        return r;
    }
    if let Some(r) = listening::window_message(msg, wp) {
        return r;
    }
    if let Some(r) = hubbing::window_message(hwnd, msg, wp, lp) {
        return r;
    }
    if let Some(r) = shots::window_message(hwnd, msg, wp, lp) {
        return r;
    }
    if let Some(r) = volkeys::window_message(msg) {
        return r;
    }
    if let Some(r) = mediakeys::window_message(msg, wp) {
        return r;
    }
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => {
                let open = with_app(|a| a.spot.open && !a.listen_passive()).unwrap_or(false);
                LRESULT(if open { MA_ACTIVATE } else { MA_NOACTIVATE } as isize)
            }
            WM_MOUSEMOVE => {
                let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut tme);
                let (x, y) = xy(lp);
                with_app(|a| {
                    let _ = KillTimer(hwnd, TIMER_COLLAPSE);
                    a.hub_hover();
                    if a.island.view == View::Search {
                        // İçerik değişince Windows imleç kımıldamadan da WM_MOUSEMOVE
                        // yollar; yalnızca gerçek hareket seçimi değiştirsin.
                        let p = cursor();
                        if (p.x, p.y) == a.last_mouse {
                            return;
                        }
                        a.last_mouse = (p.x, p.y);
                        if let Hit::Row(i) | Hit::Tile(i) | Hit::Chip(i) = a.island.hit(x, y) {
                            if a.spot.hover(i) {
                                a.refresh(true);
                            }
                        }
                        return;
                    }
                    match a.dragging {
                        Hit::Volume => {
                            if let Some(v) = a.island.drag_bar(Hit::Volume, x) {
                                a.set_app_volume(v, false);
                            }
                        }
                        Hit::Seek => {
                            a.island.drag_bar(Hit::Seek, x);
                        }
                        _ => {}
                    }
                    // Medya kartı kaydırılıyor: kart parmağı izler (küçük
                    // kıpırtılar tıklamayı bozmasın diye birkaç piksel sonra).
                    if let Some((x0, y0)) = a.swipe {
                        let (dx, dy) = ((x - x0) as f32, (y - y0) as f32);
                        let d = if dx.abs() >= dy.abs() { dx } else { dy };
                        let dead = 6.0 * a.island.s;
                        if d.abs() > dead {
                            if a.pressed != Hit::None {
                                // Düğmeye basıp kaydırdıysa düğme çalışmasın;
                                // basma küçülmesi de geri alınır (kart küçük kalmasın).
                                if a.pressed != Hit::Pill {
                                    a.island.press_extra(a.pressed, false);
                                }
                                a.island.press(false);
                                a.pressed = Hit::None;
                            }
                            let cut = |v: f32| if v.abs() > dead { v - dead * v.signum() } else { 0.0 };
                            a.island.swipe_drag(cut(dx), cut(dy));
                        }
                    }
                });
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                with_app(|a| {
                    a.hub_leave();
                    if (a.expanded || a.dl_open || a.timer_open || a.hub.level > 0) && a.dragging == Hit::None {
                        SetTimer(hwnd, TIMER_COLLAPSE, if a.hub.level > 0 { 650 } else { 900 }, None);
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let (x, y) = xy(lp);
                with_app(|a| {
                    let h = a.island.hit(x, y);
                    a.pressed = h;
                    match h {
                        Hit::Seek | Hit::Volume => {
                            a.dragging = h;
                            SetCapture(hwnd);
                            if let Some(v) = a.island.press_bar(h, x) {
                                if h == Hit::Volume {
                                    a.set_app_volume(v, false);
                                }
                            }
                        }
                        Hit::Pill if a.island.view != View::Search => a.island.press(true),
                        // Basıldığı an tepki: yuva küçülür (komut bırakınca gider).
                        Hit::Shuffle | Hit::Repeat | Hit::Like | Hit::Play | Hit::Prev | Hit::Next => a.island.press_extra(h, true),
                        _ => {}
                    }
                    // Medya kartında basılı tutup sağa/sola ya da yukarı/aşağı
                    // kaydırmak çalan kaynağı değiştirir; bırakırken bakılır.
                    // Üstüne gelince açılan büyük ada (hub) da medya panelini taşır.
                    if a.dragging == Hit::None && a.media.is_some() && a.island.swipe_zone(x, y) {
                        a.swipe = Some((x, y));
                        SetCapture(hwnd);
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let (x, y) = xy(lp);
                with_app(|a| a.mouse_up(x, y));
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                let (x, y) = xy(lp);
                with_app(|a| match a.island.view {
                    View::Search => {
                        if let Hit::Row(i) | Hit::Tile(i) | Hit::Chip(i) = a.island.hit(x, y) {
                            let o = a.spot.open_actions(i);
                            a.spot_outcome(o);
                        }
                    }
                    View::Note => {
                        if let Some(n) = a.note.take() {
                            a.archive(n);
                        }
                        a.show_next_note();
                    }
                    View::Hub => a.hub_close(),
                    View::MediaFull | View::Date | View::Download | View::Timer => {
                        a.expanded = false;
                        a.date = false;
                        a.dl_open = false;
                        a.timer_open = false;
                        a.refresh(false);
                    }
                    _ => {}
                });
                LRESULT(0)
            }
            WM_TIMER => {
                with_app(|a| match wp.0 {
                    island::TIMER_REGION => a.island.region_done(),
                    island::TIMER_SWIPE => a.island.swipe_back(),
                    island::TIMER_FX => a.island.fx_tick(),
                    island::TIMER_LYRICS => {
                        let pos = a.media.as_ref().map(|m| m.position());
                        match pos.map(|p| a.island.lyric_tick(&a.gfx, p)) {
                            Some(Ok(true)) => {}
                            // Söz alanı bozuldu: paneli yerinde yeniden kur, sözler dönsün.
                            Some(Err(_)) if !a.fullscreen => {
                                let _ = KillTimer(hwnd, island::TIMER_LYRICS);
                                a.refresh(true);
                            }
                            _ => {
                                let _ = KillTimer(hwnd, island::TIMER_LYRICS);
                            }
                        }
                    }
                    TIMER_CLOCK => {
                        let (_, sec, _, _) = island::now_hm();
                        SetTimer(hwnd, TIMER_CLOCK, (60 - sec as u32) * 1000 + 50, None);
                        a.flyout.sync(a.cfg.notify.volume_osd);
                        if matches!(a.island.view, View::Clock | View::Date | View::Media | View::Search) {
                            a.refresh(true);
                        }
                    }
                    TIMER_NOTE => {
                        // Fare bildirimin üstündeyse okunuyor demektir: bekle.
                        let p = cursor();
                        let mut wr = RECT::default();
                        let _ = GetWindowRect(hwnd, &mut wr);
                        if a.island.hit(p.x - wr.left, p.y - wr.top) != Hit::None {
                            SetTimer(hwnd, TIMER_NOTE, 800, None);
                        } else {
                            if let Some(n) = a.note.take() {
                                a.archive(n);
                            }
                            a.show_next_note();
                        }
                    }
                    TIMER_OSD => {
                        let _ = KillTimer(hwnd, TIMER_OSD);
                        // Fare ses kartının üstündeyse düğmelerine basılacaktır: bekle.
                        if a.island.osd_card() {
                            let p = cursor();
                            let mut wr = RECT::default();
                            let _ = GetWindowRect(hwnd, &mut wr);
                            if a.island.hit(p.x - wr.left, p.y - wr.top) != Hit::None {
                                SetTimer(hwnd, TIMER_OSD, 800, None);
                                return;
                            }
                        }
                        a.osd = None;
                        a.refresh(false);
                        // Gösterge başka monitördeyse sönme bittikten sonra yerine dön:
                        // görünür hâliyle oyunun monitörüne girmesin.
                        SetTimer(hwnd, TIMER_HOME, 600, None);
                    }
                    TIMER_HOME => {
                        let _ = KillTimer(hwnd, TIMER_HOME);
                        // Özel tam ekran oyun sürüyorsa yerine (oyunun monitörüne) dönme:
                        // en üstte bir pencerenin oyunun ekranına girmesi oyunu masaüstüne
                        // düşürür (şarkı değişince oyundan atılma). Oyun bitince
                        // `Event::Fullscreen` adayı yerine götürür.
                        if a.osd.is_none() && !a.exclusive {
                            if a.taken_screen(true).is_some() {
                                SetTimer(hwnd, TIMER_HOME, 5000, None);
                            } else {
                                a.restore_monitor();
                            }
                        }
                    }
                    TIMER_MISSED => {
                        let _ = KillTimer(hwnd, TIMER_MISSED);
                        a.show_missed();
                    }
                    TIMER_RESUME => a.wake_from_fullscreen(),
                    TIMER_COLLAPSE => {
                        let _ = KillTimer(hwnd, TIMER_COLLAPSE);
                        a.expanded = false;
                        a.dl_open = false;
                        a.timer_open = false;
                        if a.hub.level > 0 {
                            a.hub_close();
                        } else {
                            a.refresh(false);
                        }
                    }
                    TIMER_DATE => {
                        let _ = KillTimer(hwnd, TIMER_DATE);
                        a.date = false;
                        a.refresh(false);
                    }
                    TIMER_TICK => {
                        if let Some(m) = a.media.clone() {
                            a.island.tick_elapsed(&a.gfx, &m);
                        }
                    }
                    TIMER_FG => {
                        let _ = KillTimer(hwnd, TIMER_FG);
                        a.check_foreground();
                    }
                    timing::TIMER_COUNT => a.timer_tick(),
                    timing::TIMER_SCHED => a.sched_tick(),
                    dlman::TIMER_DL => a.dl_tick(),
                    crate::offer_fold::TIMER_OFFER_FOLD => a.offer_fold_tick(),
                    TIMER_PAUSED => {
                        let _ = KillTimer(hwnd, TIMER_PAUSED);
                        a.refresh(false);
                    }
                    TIMER_PEEK => {
                        let p = cursor();
                        let mut wr = RECT::default();
                        let _ = GetWindowRect(hwnd, &mut wr);
                        // Fare hâlâ üst kenardaki tetik şeridindeyse açık kalsın.
                        let edge = p.y <= PEEK_TOP.load(Ordering::Relaxed) + 1 && p.x >= PEEK_L.load(Ordering::Relaxed) && p.x <= PEEK_R.load(Ordering::Relaxed);
                        if !edge && a.island.hit(p.x - wr.left, p.y - wr.top) == Hit::None {
                            let _ = KillTimer(hwnd, TIMER_PEEK);
                            a.peek = false;
                            a.refresh(false);
                        }
                    }
                    _ => {}
                });
                LRESULT(0)
            }
            WM_APP_PEEK => {
                with_app(|a| {
                    if !a.peek {
                        a.peek = true;
                        a.refresh(false);
                        SetTimer(hwnd, TIMER_PEEK, 1500, None);
                    }
                });
                LRESULT(0)
            }
            WM_APP_FG => {
                SetTimer(hwnd, TIMER_FG, 150, None);
                LRESULT(0)
            }
            WM_APP_MEDIA => {
                with_app(|a| a.on_media());
                LRESULT(0)
            }
            WM_APP_LYRICS => {
                // Sözler geldi: medya paneli açıksa söz alanıyla yeniden kurulur.
                with_app(|a| {
                    if matches!(a.island.view, View::MediaFull | View::Hub | View::Media) {
                        a.refresh(true);
                    }
                });
                LRESULT(0)
            }
            WM_APP_EQ => {
                let (v, live) = meter::unpack(wp.0);
                with_app(|a| {
                    // Kuyrukta kalmış son ölçümler oyunda gizli çubukları sürmesin.
                    if !a.fullscreen {
                        a.island.eq_levels(v, live);
                    }
                });
                LRESULT(0)
            }
            WM_APP_VOLUME => {
                with_app(|a| {
                    if a.cfg.notify.volume_osd {
                        let (level, muted) = audio::decode_level(wp.0);
                        a.show_osd(Osd::Volume { level, muted });
                        a.flyout_volume();
                    }
                });
                LRESULT(0)
            }
            winflyout::WM_APP_FLYOUT => {
                with_app(|a| a.flyout_shown(lp.0, wp.0));
                LRESULT(0)
            }
            bridge::WM_APP_OFFER => {
                with_app(|a| a.offers_arrived());
                LRESULT(0)
            }
            WM_APP_NOTE => {
                with_app(|a| {
                    let notes: Vec<Note> = a.notes_in.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default();
                    for n in notes {
                        a.push_note(n);
                    }
                });
                LRESULT(0)
            }
            WM_APP_CONFIG => {
                with_app(|a| {
                    if let Some(cfg) = a.cfg_slot.lock().ok().and_then(|mut c| c.take()) {
                        a.apply_config(cfg);
                    }
                });
                LRESULT(0)
            }
            WM_APP_BUS => {
                with_app(|a| {
                    let events: Vec<Event> = a.inbox.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default();
                    for ev in events {
                        a.handle_event(ev);
                    }
                });
                LRESULT(0)
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED => {
                with_app(|a| a.place_window());
                LRESULT(0)
            }
            WM_DESTROY => {
                // Ada yokken bildirimler görünmez kalmasın: balonları geri aç.
                notify::set_hide_banners(false);
                banners::sync_sound(false);
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
