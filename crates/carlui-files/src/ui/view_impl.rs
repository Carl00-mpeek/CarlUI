//! Pencere olayları (`View`): tıklama, sürükleme, klavye, zamanlayıcı ve bırakma.

use super::*;

impl View for Ui {
    type A = A;

    fn paint(&mut self, p: &mut carlui_ui::paint::Painter<A>, w: f32, h: f32) {
        self.sync_caption();
        draw::paint(self, p, w, h);
    }

    fn click(&mut self, a: A, _ctx: &mut Ctx) {
        if self.modal.is_some() && !matches!(a, A::ModalOk | A::ModalCancel | A::ModalField) {
            return;
        }
        // Adres kutusunun dışına tıklamak yazı kipini kapatır.
        if self.focus == Focus::Address && !matches!(a, A::AddrField | A::AddrPick(_) | A::Address(_)) {
            self.addr = None;
            self.focus = Focus::Panel;
        }
        match a {
            A::Nothing | A::Splitter | A::AddrField => {}
            A::Address(s) => {
                if self.focus != Focus::Address {
                    self.edit_address(s);
                }
            }
            A::AddrPick(i) => {
                if let Some(a) = self.addr.as_mut() {
                    a.pick = Some(i);
                }
                self.address_go();
            }
            A::Search => self.focus = Focus::Search,
            A::Scope(s) => {
                self.scope = s;
                if matches!(self.panels[self.side].loc, Loc::Search(..)) || !self.search.text.trim().is_empty() {
                    self.run_search();
                }
            }
            A::Hidden => {
                HIDDEN.store(!show_hidden(), Ordering::Relaxed);
                for p in &mut self.panels {
                    p.refilter_keep(show_hidden());
                }
            }
            A::Swap => {
                if self.split {
                    self.swap();
                }
            }
            A::Split => self.set_split(!self.split),
            A::Preview => {
                self.preview = !self.preview;
                self.save();
            }
            A::Fwd(s) => {
                self.side = s;
                self.forward(s);
            }
            A::Nav(loc) => {
                self.focus = Focus::Panel;
                let s = self.side;
                self.navigate(s, loc);
            }
            A::Back(s) => {
                self.side = s;
                self.back(s);
            }
            A::Up(s) => {
                self.side = s;
                self.up(s);
            }
            A::Refresh(s) => {
                self.side = s;
                if matches!(self.panels[s].loc, Loc::Search(..)) {
                    self.load(s);
                } else {
                    self.refresh(s);
                }
            }
            A::Go(s, loc) => {
                self.side = s;
                self.focus = Focus::Panel;
                self.navigate(s, loc);
            }
            A::Col(s, c) => {
                self.side = s;
                self.panels[s].sort_by(c);
            }
            A::Row(s, _) | A::List(s) => {
                self.side = s;
                self.focus = Focus::Panel;
                if matches!(a, A::List(_)) && !view::ctrl() {
                    self.panels[s].sel.clear();
                }
            }
            A::ClearFilter(s) => {
                self.panels[s].filter.clear();
                self.panels[s].refilter_keep(show_hidden());
            }
            A::PickDir => self.pick_dir(),
            A::PickAll => {
                self.pick_all = !self.pick_all;
                self.apply_pick_rule();
            }
            A::PickSel => self.pick_selected(),
            A::PickCancel => unsafe {
                let _ = PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            A::PickNative => {
                if let Some(d) = self.pick.take() {
                    carlui_core::filedlg::reveal(HWND(d as _));
                }
                unsafe {
                    let _ = PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            A::Cancel => {
                if let Some(j) = &self.job {
                    j.prog.cancel.store(true, Ordering::Relaxed);
                }
            }
            A::ModalField => {}
            A::ModalOk => self.modal_ok(),
            A::ModalCancel => {
                self.modal = None;
                self.focus = Focus::Panel;
            }
        }
    }

    fn right_click(&mut self, a: A, _ctx: &mut Ctx) {
        if self.modal.is_some() {
            return;
        }
        let (side, row) = match a {
            A::Row(s, r) => (s, Some(r)),
            A::List(s) => (s, None),
            A::Nav(loc) => return self.nav_menu(loc),
            // Adres çubuğu: yolu kopyala / düzenle.
            A::Address(s) => return self.address_menu(s, None),
            A::Go(s, loc) => return self.address_menu(s, Some(loc)),
            _ => return,
        };
        self.side = side;
        self.focus = Focus::Panel;
        let p = &mut self.panels[side];
        if let Some(r) = row {
            if !p.view.get(r).is_some_and(|&i| p.is_selected(i)) {
                p.click_row(r, false, false);
            }
        } else {
            p.sel.clear();
        }
        self.run_menu(side, row);
    }

    fn press(&mut self, a: &A, at: (f32, f32), _ctx: &mut Ctx) -> bool {
        if self.modal.is_some() {
            return false;
        }
        if matches!(a, A::Splitter) {
            self.side_w = draw::side_width(self.side_w, self.win_w);
            self.side_drag = Some((at.0, self.side_w));
            return true;
        }
        let (side, pos) = match *a {
            A::Row(s, p) => (s, Some(p)),
            A::List(s) => (s, None),
            _ => return false,
        };
        self.side = side;
        self.focus = Focus::Panel;
        let (ctrl, shift) = (view::ctrl(), view::shift());
        // Adın dışındaki boşluktan (ya da listenin boş yerinden) basılırsa
        // çerçeveyle seçim başlar.
        let on_name = pos.is_some_and(|r| {
            let p = &self.panels[side];
            let g = self.geo[side];
            let end = r.checked_sub(p.scroll).and_then(|k| p.name_end.get(k)).copied().unwrap_or(f32::MAX);
            at.0 <= g.list.x + end
        });
        if !on_name {
            let g = self.geo[side];
            let p = &mut self.panels[side];
            if !ctrl && !shift {
                p.sel.clear();
            }
            let anchor = p.scroll as f32 + ((at.1 - g.list.y) / g.row_h.max(1.0)).max(0.0);
            self.band = Some(Band { side, anchor, base: p.sel.clone(), moved: false, start: at, row: pos });
            self.drag_at = at;
            return true;
        }
        let pos = pos.unwrap_or(0);
        let p = &mut self.panels[side];
        let was_sel = p.view.get(pos).is_some_and(|&i| p.is_selected(i));
        // Ctrl: seçili değilse hemen eklenir; seçiliyse bırakınca çıkar
        // (sürükleme başlarsa seçim bozulmasın diye).
        if shift || !was_sel {
            p.click_row(pos, ctrl, shift);
        } else {
            p.cursor = pos;
        }
        self.drag = Some(Drag { side, pos, start: at, moved: false, was_sel });
        self.drag_at = at;
        true
    }

    fn sizing(&self, a: &A) -> bool {
        matches!(a, A::Splitter)
    }

    fn drag(&mut self, at: (f32, f32), ctx: &mut Ctx) {
        if let Some((x0, w0)) = self.side_drag {
            self.side_w = draw::side_width(w0 + at.0 - x0, self.win_w);
            return;
        }
        self.drag_at = at;
        if let Some(b) = self.band.as_mut() {
            if !b.moved && ((at.0 - b.start.0).powi(2) + (at.1 - b.start.1).powi(2)).sqrt() > 4.0 {
                b.moved = true;
            }
            let (side, moved, anchor) = (b.side, b.moved, b.anchor);
            let g = self.geo[side];
            let p = &mut self.panels[side];
            if at.1 < g.list.y + 8.0 && p.scroll > 0 {
                p.scroll -= 1;
            } else if at.1 > g.list.bottom() - 8.0 {
                p.scroll += 1;
                p.clamp_scroll();
            }
            if moved {
                let cur = p.scroll as f32 + ((at.1.clamp(g.list.y, g.list.bottom() - 1.0) - g.list.y) / g.row_h.max(1.0));
                let (a, c) = (anchor.floor() as usize, cur.max(0.0).floor() as usize);
                let base = self.band.as_ref().map(|b| b.base.clone()).unwrap_or_default();
                let p = &mut self.panels[side];
                if a.min(c) < p.view.len() {
                    p.select_band(&base, a, c);
                } else {
                    p.sel = base;
                }
            }
            return;
        }
        if let Some(d) = self.drag.as_mut() {
            if !d.moved && ((at.0 - d.start.0).powi(2) + (at.1 - d.start.1).powi(2)).sqrt() > 6.0 && !matches!(self.panels[d.side].loc, Loc::Drives | Loc::Trash) {
                d.moved = true;
            }
        }
        // Pencerenin dışına çıktı: Windows sürükle-bırakına devret (masaüstü, Gezgin…).
        if self.outside(at) && self.win_h > 0.0 && self.drag.as_ref().is_some_and(|d| d.moved) && !alt() {
            self.drag_out(ctx.hwnd);
            return;
        }
        // Kenarda bekleyince liste kayar.
        if let Some(side) = self.panel_at(at).filter(|_| self.drag.as_ref().is_some_and(|d| d.moved)) {
            let g = self.geo[side];
            let p = &mut self.panels[side];
            if at.1 < g.list.y + 12.0 && p.scroll > 0 {
                p.scroll -= 1;
            } else if at.1 > g.list.bottom() - 12.0 {
                p.scroll += 1;
                p.clamp_scroll();
            }
        }
    }

    fn release(&mut self, at: (f32, f32), _ctx: &mut Ctx) {
        if self.side_drag.take().is_some() {
            self.save();
            return;
        }
        self.drag_at = at;
        if let Some(b) = self.band.take() {
            // Satırın boş yerine tek tıklama: o satır seçilir (Gezgin gibi).
            if !b.moved {
                if let Some(r) = b.row {
                    let (ctrl, shift) = (view::ctrl(), view::shift());
                    self.panels[b.side].click_row(r, ctrl, shift);
                    let dbl = unsafe { GetDoubleClickTime() } as u128;
                    let double = self.last_click.as_ref().is_some_and(|&(s, rr, t)| s == b.side && rr == r && t.elapsed().as_millis() <= dbl);
                    if double && !ctrl && !shift {
                        self.last_click = None;
                        self.open_current(b.side);
                    } else {
                        self.last_click = Some((b.side, r, Instant::now()));
                    }
                }
            }
            return;
        }
        let target = self.drop_target();
        let side_to = self.side_target();
        let Some(d) = self.drag.take() else { return };
        if !d.moved {
            let (ctrl, shift) = (view::ctrl(), view::shift());
            let p = &mut self.panels[d.side];
            if !ctrl && !shift {
                p.click_row(d.pos, false, false);
            } else if ctrl && d.was_sel {
                // Seçiliydi: Ctrl ile tıklama seçimden çıkarır.
                p.click_row(d.pos, true, false);
            }
            let dbl = unsafe { GetDoubleClickTime() } as u128;
            let double = self.last_click.as_ref().is_some_and(|&(s, r, t)| s == d.side && r == d.pos && t.elapsed().as_millis() <= dbl);
            if double && !ctrl && !shift {
                self.last_click = None;
                self.open_current(d.side);
            } else {
                self.last_click = Some((d.side, d.pos, Instant::now()));
            }
            return;
        }
        if alt() {
            self.drag = Some(d);
            let folder = self.drag_folder();
            let side = self.drag.take().map_or(0, |d| d.side);
            match folder {
                Some(loc) => self.open_beside(side, loc),
                None => self.say(vec![t!("Yan yana açmak için bir klasör sürükleyin.", "Drag a folder to open it side by side.").into()], false),
            }
            return;
        }
        // Sol menüdeki klasöre (Masaüstü, İndirilenler…) bırakıldı.
        if let Some(dir) = side_to {
            let src = &self.panels[d.side];
            let items = src.picked();
            let mv = !view::ctrl();
            self.later(Op::Transfer { items, src: src.loc.clone(), ro: src.unpacked.is_some(), to: Target::Dir(dir), mv });
            return;
        }
        // Zip'ten çıkarma sürerken masaüstüne bırakıldı: bitince oraya konur.
        if self.job.is_some() && matches!(self.panels[d.side].loc, Loc::Zip(..)) && self.outside(at) {
            self.drop_desktop = over_desktop();
            return;
        }
        let Some((side, row)) = target else { return };
        let Some(to) = self.target_of(side, row) else { return };
        let src = &self.panels[d.side];
        let items = src.picked();
        // Ctrl: kopyala; Shift ya da tuşsuz: taşı (kes).
        let mv = !view::ctrl();
        self.later(Op::Transfer { items, src: src.loc.clone(), ro: src.unpacked.is_some(), to, mv });
    }

    fn wheel(&mut self, delta: f32, at: (f32, f32), _ctx: &mut Ctx) {
        if self.side_rect.contains(at) {
            self.side_scroll = (self.side_scroll - delta * 48.0).max(0.0);
            return;
        }
        if let Some(s) = self.panel_at(at) {
            let p = &mut self.panels[s];
            let n = (-delta * 3.0).round() as isize;
            p.scroll = (p.scroll as isize + n).max(0) as usize;
            p.clamp_scroll();
        }
    }

    fn side_button(&mut self, forward: bool, at: (f32, f32), _ctx: &mut Ctx) -> bool {
        if self.modal.is_some() || self.drag.is_some() {
            return true;
        }
        // İmlecin altındaki panel (yoksa etkin panel) geri/ileri gider.
        let side = self.panel_at(at).unwrap_or(self.side);
        self.side = side;
        if forward {
            self.forward(side);
        } else {
            self.back(side);
        }
        true
    }

    fn char(&mut self, c: char, _ctx: &mut Ctx) {
        match self.focus {
            Focus::Search => self.search.char(c),
            Focus::Address => {
                if let Some(a) = self.addr.as_mut() {
                    a.field.char(c);
                }
                self.suggest();
            }
            Focus::Modal => {
                if let Some(m) = self.modal.as_mut() {
                    m.field.char(c);
                    m.error = None;
                }
            }
            Focus::Panel => {
                if view::ctrl() {
                    return;
                }
                let p = self.panel();
                if c == ' ' && p.filter.is_empty() {
                    return;
                }
                p.filter.push(c);
                p.refilter_keep(show_hidden());
                p.cursor = 0;
                p.reveal();
            }
        }
    }

    fn key(&mut self, vk: u16, _ctx: &mut Ctx) -> bool {
        let ctrl = view::ctrl();
        const ESC: u16 = 0x1B;
        const ENTER: u16 = 0x0D;
        const TAB: u16 = 0x09;
        match self.focus {
            Focus::Modal => {
                match vk {
                    ENTER => self.modal_ok(),
                    ESC => {
                        self.modal = None;
                        self.focus = Focus::Panel;
                    }
                    _ => {
                        if let Some(m) = self.modal.as_mut() {
                            m.field.key(vk, ctrl);
                        }
                    }
                }
                true
            }
            Focus::Search => {
                match vk {
                    ENTER => self.run_search(),
                    ESC => {
                        if self.search.text.is_empty() {
                            self.focus = Focus::Panel;
                        } else {
                            self.search.text.clear();
                        }
                    }
                    TAB | 0x28 => self.focus = Focus::Panel,
                    _ => {
                        self.search.key(vk, ctrl);
                    }
                }
                true
            }
            Focus::Address => {
                let Some(a) = self.addr.as_mut() else {
                    self.focus = Focus::Panel;
                    return true;
                };
                let n = a.sugg.len();
                match vk {
                    ENTER => self.address_go(),
                    ESC if a.pick.is_some() || !a.sugg.is_empty() => {
                        a.sugg.clear();
                        a.pick = None;
                    }
                    ESC => {
                        self.addr = None;
                        self.focus = Focus::Panel;
                    }
                    TAB => self.complete(),
                    0x26 | 0x28 if n > 0 => {
                        let down = vk == 0x28;
                        a.pick = match a.pick {
                            None if down => Some(0),
                            None => Some(n - 1),
                            Some(i) if down => (i + 1 < n).then_some(i + 1),
                            Some(i) => i.checked_sub(1),
                        };
                    }
                    0x26 | 0x28 => {}
                    _ => {
                        if a.field.key(vk, ctrl) {
                            // Yalnız yazıyı değiştiren tuşlar önerileri yeniler.
                            if matches!(vk, 0x08 | 0x2E) || (ctrl && vk == 0x56) {
                                self.suggest();
                            }
                        }
                    }
                }
                true
            }
            Focus::Panel => {
                if vk == 0x12 {
                    // Alt tek başına menü kipine geçmesin (Alt+sürükle için).
                    return true;
                }
                if vk == ESC {
                    if self.panel().filter.is_empty() && self.panel().sel.is_empty() {
                        if let Some(j) = &self.job {
                            j.prog.cancel.store(true, Ordering::Relaxed);
                        }
                        return true;
                    }
                    let p = self.panel();
                    if !p.filter.is_empty() {
                        p.filter.clear();
                        p.refilter_keep(show_hidden());
                    } else if !p.sel.is_empty() {
                        p.sel.clear();
                    }
                    return true;
                }
                self.panel_key(vk)
            }
        }
    }

    fn tick(&mut self, _ctx: &mut Ctx) {
        // Kutu kapandıysa (uygulamada İptal) seçicinin işi kalmadı.
        if self.pick.is_some_and(|d| !unsafe { IsWindow(HWND(d as _)).as_bool() }) {
            self.pick = None;
            unsafe {
                let _ = PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        let msgs = std::mem::take(&mut *self.mail.queue.lock().unwrap_or_else(|e| e.into_inner()));
        for m in msgs {
            self.receive(m);
        }
        if let Some(op) = self.pending.take() {
            match op {
                Op::Transfer { items, src, ro, to, mv } => self.run_transfer(items, src, ro, to, mv),
                Op::Delete { paths, permanent } => self.run_delete(paths, permanent),
                Op::Open { side, entry } => self.run_open(side, entry),
                Op::Menu { side, row } => self.run_menu(side, row),
                Op::Purge(items) => self.run_trash(items, true),
                Op::DragOut => self.drag_out(self.hwnd),
            }
        }
        self.sync_edits();
        self.ticks = self.ticks.wrapping_add(1);
        if self.ticks.is_multiple_of(40) {
            self.scan_drives();
            self.scan_pins();
        }
        if self.ticks.is_multiple_of(4) {
            self.watch();
        }
        if self.toast.as_ref().is_some_and(|t| t.1.elapsed().as_secs() >= if t.2 { 9 } else { 4 }) {
            self.toast = None;
        }
    }

    fn animating(&self) -> bool {
        self.icons.missed || self.job.is_some() || self.panels.iter().any(|p| p.loading || !p.search_done)
    }

    fn opened(&mut self, hwnd: HWND) {
        self.hwnd = hwnd;
        self.mail.hwnd = hwnd.0 as isize;
        self.load(0);
        self.load(1);
        self.scan_drives();
        self.scan_pins();
        unsafe {
            // Gezgin'den / masaüstünden bırakılanları kabul et (WM_DROPFILES).
            // Yönetici olarak açıldıysa düşük yetkili Gezgin'in mesajları da geçsin.
            for m in [WM_DROPFILES, WM_COPYDATA, 0x0049 /* WM_COPYGLOBALDATA */] {
                let _ = ChangeWindowMessageFilterEx(hwnd, m, MSGFLT_ALLOW, None);
            }
            // OLE bırakma hedefi: sürüklerken hedef vurgulanır (+ WM_DROPFILES yedeği).
            view::accept_drops::<Ui>(hwnd);
        }
    }

    fn drop_over(&mut self, paths: &[PathBuf], at: (f32, f32), keys: u32, _ctx: &mut Ctx) -> u32 {
        self.drag_at = at;
        // Alt: bırakılan klasör ya da arşiv yan yana açılır (kopyalanmaz).
        if alt_drop(keys) && !paths.is_empty() {
            self.ext_hl = None;
            return view::DROP_COPY;
        }
        match self.ext_pick(paths, at) {
            Some((hl, to)) => {
                let mv = drop_moves(paths, &to, keys);
                self.ext_hl = Some(hl);
                if mv {
                    view::DROP_MOVE
                } else {
                    view::DROP_COPY
                }
            }
            None => {
                self.ext_hl = None;
                view::DROP_NONE
            }
        }
    }

    fn drop_leave(&mut self, _ctx: &mut Ctx) {
        self.ext_hl = None;
    }

    fn dropped(&mut self, paths: Vec<PathBuf>, at: (f32, f32), keys: u32, _ctx: &mut Ctx) {
        self.ext_hl = None;
        unsafe {
            let _ = SetForegroundWindow(self.hwnd);
        }
        if paths.is_empty() {
            return;
        }
        if alt_drop(keys) {
            return self.open_dropped_beside(paths, at);
        }
        let Some((hl, to)) = self.ext_pick(&paths, at) else {
            self.say(vec![t!("Buraya bırakılamaz.", "Can't drop here.").into()], true);
            return;
        };
        if let Hl::Panel(side, _) = hl {
            self.side = side;
        }
        let mv = drop_moves(&paths, &to, keys);
        let src = paths[0].parent().map(Path::to_path_buf).unwrap_or_default();
        let items = paths
            .into_iter()
            .map(|p| Entry { name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), dir: p.is_dir(), path: p, ..Default::default() })
            .collect();
        self.later(Op::Transfer { items, src: Loc::Dir(src), ro: false, to, mv });
    }

    fn closing(&mut self) -> bool {
        if let Some(j) = &self.job {
            let rows = vec![
                Row::Header(t!(format!("“{}” sürüyor. Durdurup kapatılsın mı?", j.title), format!("“{}” is running. Stop and close?", j.title))),
                item(1, t!("Durdur ve kapat", "Stop and close"), '\u{E711}'),
                item(0, t!("Bekle", "Keep running"), '\u{E768}'),
            ];
            if glassmenu::run_popup(self.hwnd, rows, None, cursor()) != Some(1) {
                return false;
            }
            j.prog.cancel.store(true, Ordering::Relaxed);
        }
        for s in &self.stops {
            s.store(true, Ordering::Relaxed);
        }
        self.save();
        true
    }
}

impl Ui {
    pub(super) fn panel_key(&mut self, vk: u16) -> bool {
        let (ctrl, shift) = (view::ctrl(), view::shift());
        let rows = self.panels[self.side].rows.max(1) as isize;
        match vk {
            0x09 if self.split => {
                self.side = 1 - self.side;
            }
            0x0D if self.pick.is_some() && ctrl => self.pick_dir(),
            // Klasör seçicide Enter klasöre girer (Seç düğmesi seçer).
            0x0D if self.pick.is_some() && self.pick_info.kind == PickKind::Folder => self.open_current(self.side),
            0x0D if self.pick.is_some() => self.pick_selected(),
            0x0D => self.open_current(self.side),
            0x08 => {
                let p = self.panel();
                if p.filter.is_empty() {
                    if ctrl {
                        self.back(self.side);
                    } else {
                        let s = self.side;
                        self.up(s);
                    }
                } else {
                    p.filter.pop();
                    p.refilter_keep(show_hidden());
                }
            }
            0x26 => self.panel().step(-1, shift),
            0x28 => self.panel().step(1, shift),
            0x21 => self.panel().step(-rows + 1, shift),
            0x22 => self.panel().step(rows - 1, shift),
            0x24 => self.panel().step(-1_000_000, shift),
            0x23 => self.panel().step(1_000_000, shift),
            0x25 if alt() => {
                let s = self.side;
                self.back(s);
            }
            0x27 if alt() => {
                let s = self.side;
                self.forward(s);
            }
            0x25 if !ctrl => {
                let s = self.side;
                self.up(s);
            }
            0x27 if !ctrl => {
                if self.panels[self.side].current().is_some_and(|e| e.dir) {
                    self.open_current(self.side);
                }
            }
            0x2D => self.panel().toggle_current(),
            0x71 => self.rename(),
            0x74 | 0x75 if !self.split => {
                self.set_split(true);
                self.say(vec![t!("Hedef panel açıldı: sağda hedefe gidip yeniden F5/F6.", "Target panel opened: go to the target on the right, then F5/F6 again.").into()], false);
            }
            0x74 => self.transfer_to_other(false),
            0x75 => self.transfer_to_other(true),
            // Ctrl+L, Alt+D, F4: adresi yazarak düzenle (Gezgin gibi).
            0x4C if ctrl => self.edit_address(self.side),
            0x44 if alt() => self.edit_address(self.side),
            0x73 => self.edit_address(self.side),
            0x44 if ctrl => self.click(A::Split, &mut Ctx { hwnd: self.hwnd, close: false }),
            0x50 if alt() => self.click(A::Preview, &mut Ctx { hwnd: self.hwnd, close: false }),
            0x76 => self.new_dir(),
            0x2E => self.delete(shift),
            0x41 if ctrl => self.panel().select_all(),
            0x46 if ctrl => self.focus = Focus::Search,
            0x52 if ctrl => {
                let s = self.side;
                self.refresh(s);
            }
            0x43 if ctrl => self.copy_clip(false),
            0x58 if ctrl => self.copy_clip(true),
            0x56 if ctrl => self.paste(),
            0x55 if ctrl => self.click(A::Swap, &mut Ctx { hwnd: self.hwnd, close: false }),
            0x48 if ctrl => self.click(A::Hidden, &mut Ctx { hwnd: self.hwnd, close: false }),
            0x5D => {
                let p = &self.panels[self.side];
                let row = p.current().map(|_| p.cursor);
                self.later(Op::Menu { side: self.side, row });
            }
            _ => return false,
        }
        true
    }
}
