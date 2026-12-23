//! Uygulama tarafı: çekimi başlatma, bitirme, yazı ve QR işleri.

use super::*;

/// Başlat, arama ya da bildirim paneli mi? (Mağaza oyunları da aynı sınıfı kullanır.)
fn shell_panel(hwnd: HWND) -> bool {
    use carlui_core::win;
    win::class_name(hwnd) == "Windows.UI.Core.CoreWindow" && {
        let exe = win::window_exe(hwnd);
        ["startmenuexperiencehost.exe", "searchapp.exe", "searchui.exe", "shellexperiencehost.exe"].iter().any(|n| exe.ends_with(n))
    }
}

/// Öndeki oyun ekranı gerçekten ele geçirmiş mi? Üstüne pencere açılmaz.
fn owned(front: HWND) -> bool {
    carlui_core::win::maybe_exclusive(front) && carlui_core::win::owns_display(front)
}

impl App {
    /// Düzenleyici açık ya da açılıp açılamayacağına bakılıyor mu?
    fn shot_busy(&self) -> bool {
        self.shots.overlay.is_some() || self.shots.trial.as_ref().is_some_and(|t| t.at.elapsed() < Duration::from_secs(2))
    }

    /// Kısayola basıldı: ekranı dondur, düzenleyiciyi aç.
    pub(super) fn shot_start(&mut self) {
        if self.shot_busy() {
            return;
        }
        // Alt bırakılınca öndeki uygulamanın menüsü açılmasın.
        unsafe {
            let k = |up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } } };
            SendInput(&[k(false), k(true)], std::mem::size_of::<INPUT>() as i32);
        }
        let t = Instant::now();
        // "Tam ekranda da alan seç" kapalıysa özel tam ekran oyunun ekranı olduğu
        // gibi alınır; alan, oyundan sonra bildirimdeki "Düzenle" ile kırpılır.
        // Açıksa aşağıdaki normal yol kullanılır: düzenleyici odaksız açılır,
        // görünemediği oyunda yine buradaki gibi bütün ekran alınır (`shot_seen`).
        // Ekran kartı oyunun mülkiyetindeyse ("tam ekran iyileştirmeleri" kapalı oyunlar)
        // ayara bakılmaz: orada açılan pencere, 254 opaklıkla ve odaksız da olsa,
        // oyunu ara sıra tam ekrandan düşürüyor (ölçüldü).
        let front = unsafe { GetForegroundWindow() };
        if owned(front) || (self.exclusive && !self.cfg.shots.select_in_fullscreen) {
            let mon = unsafe { MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST) };
            let Some(frame) = capture::monitor(mon) else {
                carlui_core::warn!("ekran yakalanamadı");
                return;
            };
            info!("özel tam ekran: ekran doğrudan alındı {}×{} ({} ms)", frame.w, frame.h, t.elapsed().as_millis());
            if let Some(png) = encode(&frame) {
                self.shot_store(png, frame.w, frame.h, Out::Enter, None, true);
            }
            return;
        }
        let Some(frame) = capture::all() else {
            carlui_core::warn!("ekran yakalanamadı");
            return;
        };
        info!("ekranlar yakalandı {}×{}, {} monitör ({} ms)", frame.w, frame.h, frame.monitors.len(), t.elapsed().as_millis());
        self.shot_open(frame, None, false);
    }

    /// Bildirimdeki "Düzenle": kayıtlı resmi düzenleyicide aç.
    pub(crate) fn shot_edit(&mut self, path: &str) {
        if self.shot_busy() {
            return;
        }
        match load_png(path) {
            Some(mut f) => {
                f.rect = self.mon;
                self.shot_open(f, Some(PathBuf::from(path)), false);
            }
            None => open(path),
        }
    }

    /// `text`: Win+X ile açıldı.
    pub(super) fn shot_open(&mut self, frame: capture::Frame, editing: Option<PathBuf>, text: bool) {
        // Ekranı ele geçirmiş olabilecek oyunun üstüne düzenleyici sorulmadan
        // açılmaz: orada görünmez, üstelik oyunu ara sıra tam ekrandan düşürür
        // (ölçüldü). Önce küçük bir işaretin görünüp görünmediğine bakılır (bkz. `seen`).
        let front = unsafe { GetForegroundWindow() };
        if !(self.exclusive || carlui_core::win::maybe_exclusive(front)) {
            return self.shot_show(frame, editing, text);
        }
        let mon = unsafe { MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST) };
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe {
            let _ = GetMonitorInfoW(mon, &mut mi);
        }
        let gen = seen::check(self.island.hwnd, mon, mi.rcMonitor);
        self.shots.trial = Some(Trial { gen, at: Instant::now(), frame, editing, text, area: mi.rcMonitor });
    }

    /// `seen::check`'in cevabı geldi.
    pub(super) fn shot_seen(&mut self, ok: bool, gen: u32) {
        let Some(t) = self.shots.trial.take_if(|t| t.gen == gen) else { return };
        if self.shots.overlay.is_some() {
            return;
        }
        if ok {
            return self.shot_show(t.frame, t.editing, t.text);
        }
        // Oyun ekranı tek başına kullanıyor: oyuna dokunmadan bütün ekranı
        // alınır, alan sonra seçilir.
        carlui_core::warn!("oyunun üstünde pencere görünmüyor, düzenleyici açılmadı");
        if t.editing.is_some() || t.text {
            return self.shot_refused(t.editing);
        }
        if let Some(f) = capture::crop(&t.frame, t.area) {
            if let Some(png) = encode(&f) {
                self.shot_store(png, f.w, f.h, Out::Enter, None, true);
            }
        }
    }

    /// Oyunun üstünde açılamayan düzenleyici ya da metin seçme sessizce kapanmasın:
    /// nedeni bildirimle söylenir (tam ekranda saklanır, oyundan çıkınca gösterilir).
    fn shot_refused(&mut self, editing: Option<PathBuf>) {
        let (title, body) = if editing.is_some() {
            (
                t!("Düzenleyici oyunun üstünde açılamadı", "The editor can't open over the game"),
                t!("Oyundan çıkınca Düzenle düğmesine yeniden basabilirsin.", "Press Edit again after you leave the game."),
            )
        } else {
            (
                t!("Metin seçme oyunun üstünde açılamadı", "Text selection can't open over the game"),
                t!("Oyun ekranı tek başına kullanıyor. Kenarlıksız modda ya da oyundan çıkınca çalışır.", "The game has exclusive use of the screen. It works in borderless mode or after you leave the game."),
            )
        };
        let shot = editing.map(|p| p.display().to_string());
        // Üst üste denemeler tek bildirim bırakır.
        self.missed.retain(|n| n.title != title || n.shot != shot);
        self.deliver(Note { app: t!("Ekran görüntüsü", "Screenshot").into(), title: title.into(), body: body.into(), shot, ..Default::default() }, true);
    }

    fn shot_show(&mut self, frame: capture::Frame, editing: Option<PathBuf>, text: bool) {
        let r = if editing.is_some() { self.mon } else { frame.rect };
        // Odak alınmaz: tam ekran bir pencere odağı kaybedince simge durumuna
        // düşebilir ve onun oyun olduğu her zaman anlaşılmıyor. Tek istisna
        // Başlat, arama ve bildirim paneli: odak alınmazsa düzenleyicinin üstünde kalırlar.
        let front = unsafe { GetForegroundWindow() };
        let game = self.game || searching::game_in_front();
        let panel = shell_panel(front);
        let passive = game || (editing.is_none() && !panel);
        // Başlat'a odak geri verilmez: kapanmış olur.
        self.shots.back = (!passive && !panel && !front.is_invalid()).then_some(front);
        unsafe {
            let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | if passive { WS_EX_NOACTIVATE } else { WINDOW_EX_STYLE(0) };
            let Ok(hwnd) = CreateWindowExW(ex, CLASS, w!("CarlUI Screenshot"), WS_POPUP, r.left, r.top, r.right - r.left, r.bottom - r.top, None, None, GetModuleHandleW(None).unwrap_or_default(), None) else { return };
            // Ekranı kaplayan, tam opak ve üstte duran bir pencere belirince Windows
            // özel tam ekrandaki oyunu odak alınmasa da düşürüyor (ölçüldü). 255 yerine
            // 254 opaklık buna yol açmıyor; gözle ayırt edilmez.
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 254, LWA_ALPHA);
            let s = GetDpiForWindow(hwnd) as f32 / 96.0;
            match Overlay::new(hwnd, frame, editing, passive, s) {
                Ok(mut o) => {
                    // Win+X'te alan seçilince kopyalanmaz: önce metin seçilecek.
                    o.auto_copy = self.cfg.shots.copy_on_select && !text;
                    self.shots.overlay = Some(o);
                }
                Err(e) => {
                    carlui_core::warn!("düzenleyici açılamadı: {e}");
                    let _ = DestroyWindow(hwnd);
                    return;
                }
            }
            OVERLAY_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
            if passive {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOW);
                searching::force_foreground(hwnd);
            }
            // Donmuş kare hemen çizilsin (WM_PAINT'i beklemeden).
            if let Some(o) = self.shots.overlay.as_mut() {
                o.paint();
            }
        }
        if passive {
            self.shot_listen();
        }
        info!("ekran görüntüsü düzenleyicisi açıldı (odaksız: {passive})");
    }

    /// Odak almadan tuşları ve fareyi dinlemeye başla.
    fn shot_listen(&mut self) {
        PASSIVE.store(true, Ordering::SeqCst);
        self.shots.mouse = Some(mouse::MouseHook::start(mouse::locked()));
        // Yönetici penceresi öndeyken klavye kancası tuşları görmez; kısayol
        // olarak kaydedilen tuşlar orada da gelir. Kanca çalışıyorsa tuşu önce o
        // yutar. Esc her zaman kaydedilir: düzenleyici kapatılamaz hâle gelmesin.
        let blind = !self.shots.keys.live() || carlui_core::raise::elevated(unsafe { GetForegroundWindow() });
        let island = self.island.hwnd;
        self.shots.borrowed = Some(if blind { elevated::Borrowed::all(island) } else { elevated::Borrowed::esc(island) });
    }
    pub(super) fn shot_input(&mut self, f: impl FnOnce(&mut Overlay) -> Out) {
        let Some(o) = self.shots.overlay.as_mut() else { return };
        let out = f(o);
        if out != Out::None {
            self.shot_finish(out);
        }
    }

    /// Win+X: ekranı dondur, alan seçtir. Alan seçilince araç çubuğundaki
    /// "Metni seç" (ya da X) alandaki yazıyı okur; kelimeler sürükleyerek
    /// seçilip Ctrl+C ile panoya alınır.
    pub(crate) fn text_start(&mut self) {
        if self.shot_busy() {
            return;
        }
        if self.exclusive || owned(unsafe { GetForegroundWindow() }) {
            info!("metin seçme atlandı: özel tam ekran oyun önde");
            return self.shot_refused(None);
        }
        let Some(frame) = capture::all() else {
            carlui_core::warn!("ekran yakalanamadı");
            return;
        };
        self.shot_open(frame, None, true);
        info!("metin seçme: alan seçici açıldı");
    }

    /// Seçili alanı arka planda OCR ile oku (bkz. `text_words`).
    pub(super) fn text_ocr(&mut self, px: Vec<u8>, w: u32, h: u32, area: (u32, u32, u32, u32)) {
        let t = Instant::now();
        let gen = TEXT_GEN.fetch_add(1, Ordering::SeqCst) + 1;
        let island = self.island.hwnd.0 as isize;
        let _ = std::thread::Builder::new().name("text-ocr".into()).spawn(move || {
            let res = ocr::words(&px, w, h, area);
            drop(px);
            if TEXT_GEN.load(Ordering::SeqCst) != gen {
                return;
            }
            if let Ok(mut q) = TEXT_IN.lock() {
                q.push((gen, res));
            }
            unsafe {
                let _ = PostMessageW(HWND(island as _), WM_APP_TEXT_WORDS, WPARAM(0), LPARAM(0));
            }
            info!("metin seçme: OCR bitti ({} ms)", t.elapsed().as_millis());
        });
    }

    pub(super) fn text_words(&mut self) {
        let got: Vec<_> = TEXT_IN.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
        let gen = TEXT_GEN.load(Ordering::SeqCst);
        let Some(o) = self.shots.overlay.as_mut() else { return };
        let Some(tm) = o.text.as_mut() else { return };
        for (g, res) in got {
            if g != gen {
                continue;
            }
            tm.pending = tm.pending.saturating_sub(1);
            match res {
                Ok(v) => tm.words.extend(v),
                Err(e) => {
                    carlui_core::warn!("metin seçme OCR olmadı: {e}");
                    tm.error = Some(e);
                }
            }
        }
        o.redraw();
    }

    pub(super) fn text_copy(&mut self) {
        let text = self.shots.overlay.as_ref().and_then(|o| o.text.as_ref()).map(|t| t.selected()).unwrap_or_default();
        self.shot_close();
        if text.is_empty() {
            return;
        }
        let ok = carlui_clip::write::set(self.island.hwnd, carlui_clip::write::Data::Text(&text)).is_some();
        let n = text.split_whitespace().count();
        info!("metin seçme: {n} kelime panoya {}", if ok { "kopyalandı" } else { "konamadı" });
        let first: String = text.lines().next().unwrap_or_default().chars().take(60).collect();
        let head = if ok { t!("Yazı panoya kopyalandı", "Text copied to clipboard") } else { t!("Panoya konamadı", "Couldn't copy") };
        self.push_note(Note { app: t!("Ekrandaki yazı", "Screen text").into(), title: head.into(), body: first, ..Default::default() });
    }

    pub(super) fn shot_close(&mut self) {
        PASSIVE.store(false, Ordering::SeqCst);
        if TEXT_MODE.swap(false, Ordering::SeqCst) {
            TEXT_GEN.fetch_add(1, Ordering::SeqCst);
        }
        unsafe {
            self.shots.mouse = None;
            self.shots.borrowed = None;
            self.shots.trial = None;
            let back = self.shots.back.take();
            if let Some(o) = self.shots.overlay.take() {
                // Kullanıcı bu arada başka pencereye geçtiyse odağa dokunulmaz.
                if let Some(b) = back.filter(|b| GetForegroundWindow() == o.hwnd && IsWindow(*b).as_bool()) {
                    let _ = SetForegroundWindow(b);
                }
                let _ = DestroyWindow(o.hwnd);
            }
        }
        OVERLAY_HWND.store(0, Ordering::SeqCst);
    }

    pub(super) fn shot_finish(&mut self, out: Out) {
        let Some(o) = self.shots.overlay.as_ref() else { return };
        if out == Out::Cancel {
            self.shot_close();
            return;
        }
        if out == Out::Text {
            self.text_copy();
            return;
        }
        if out == Out::TextSel {
            // Düzenleyici açık kalır: alan okunurken kelimeler gelince görünür.
            let job = o.sel_px().map(|a| (o.frame.px.clone(), o.frame.w, o.frame.h, a));
            if let Some((px, w, h, a)) = job {
                self.text_ocr(px, w, h, a);
            }
            return;
        }
        if let Out::Qr(i, act) = out {
            let q = o.qr.get(i).map(|q| (q.kind, q.text.clone(), q.copy_text(), q.title()));
            // Tarayıcı ya da kasa öne gelebilsin: Windows bu hakkı öndeki sürece verir.
            if act != qr::Act::Copy {
                unsafe { searching::force_foreground(o.hwnd) };
                self.shots.back = None;
            }
            self.shot_close();
            if let Some(q) = q {
                self.qr_act(act, q);
            }
            return;
        }
        if out == Out::Record {
            let area = o.sel_px().map(|(a, b, c, d)| (o.frame.rect.left + a as i32, o.frame.rect.top + b as i32, c - a, d - b));
            self.shot_close();
            if let Some((x, y, w, h)) = area {
                let exe = carlui_core::paths::sibling_exe("carlui-replay.exe");
                if let Err(e) = std::process::Command::new(exe).arg("--area").arg(format!("{x},{y},{w},{h}")).spawn() {
                    warn!("alan kaydı başlatılamadı: {e}");
                }
            }
            return;
        }
        if out == Out::Ocr || out == Out::Translate {
            let area = o.sel_px();
            let px = self.shots.overlay.as_mut().map(|o| (std::mem::take(&mut o.frame.px), o.frame.w, o.frame.h));
            self.shot_close();
            if let (Some(area), Some((px, w, h))) = (area, px) {
                self.shot_ocr(px, w, h, area, out == Out::Translate);
            }
            return;
        }
        let Some((png, w, h)) = o.render_png() else {
            self.shot_close();
            return;
        };
        let editing = o.editing.clone();
        self.shot_close();
        self.shot_store(png, w, h, out, editing, false);
    }

    /// "Yazıyı kopyala": OCR arayüzü dondurmasın diye işçi iş parçacığında
    /// çalışır; metin panoya yazılır, sonuç adaya bildirim olarak düşer.
    /// `translate`: metin panoya değil çeviriye gider; çeviri yapay zekâ
    /// motorunu adaya yüklememek için `carlui-convert.exe --translate` ile
    /// ayrı süreçte yapılır (ilerleme ve sonuç onun kartında görünür).
    pub(super) fn shot_ocr(&mut self, px: Vec<u8>, w: u32, h: u32, area: (u32, u32, u32, u32), translate: bool) {
        let raw = self.island.hwnd.0 as isize;
        let notes = self.notes_in.clone();
        let _ = std::thread::Builder::new().name("ocr".into()).spawn(move || {
            let res = ocr::recognize(&px, w, h, area);
            drop(px);
            let (title, body) = match res {
                Ok(text) if text.is_empty() => (t!("Yazı bulunamadı", "No text found").to_string(), t!("Seçili alanda okunabilir yazı yok.", "No readable text in the selected area.").to_string()),
                Ok(text) if translate => match start_translate(&text) {
                    Ok(()) => return,
                    Err(e) => {
                        carlui_core::warn!("çeviri başlatılamadı: {e}");
                        (t!("Çeviri başlatılamadı", "Couldn't start translation").to_string(), e)
                    }
                },
                Ok(text) => {
                    let ok = carlui_clip::write::set(HWND(raw as _), carlui_clip::write::Data::Text(&text)).is_some();
                    let first: String = text.lines().next().unwrap_or_default().chars().take(60).collect();
                    let n = text.lines().count();
                    info!("OCR: {n} satır okundu");
                    let head = if ok { t!("Yazı panoya kopyalandı", "Text copied to clipboard") } else { t!("Panoya konamadı", "Couldn't copy") };
                    (head.to_string(), if n > 1 { t!(format!("{first} … ({n} satır)"), format!("{first} … ({n} lines)")) } else { first })
                }
                Err(e) => {
                    carlui_core::warn!("OCR olmadı: {e}");
                    (t!("Yazı okunamadı", "Couldn't read text").to_string(), e)
                }
            };
            if let Ok(mut q) = notes.lock() {
                q.push_back(Note { app: t!("Ekran görüntüsü", "Screenshot").into(), title, body, ..Default::default() });
            }
            unsafe {
                let _ = PostMessageW(HWND(raw as _), WM_APP_NOTE, WPARAM(0), LPARAM(0));
            }
        });
    }

    /// QR düğmesi: (tür, okunan metin, kopyalanacak metin, başlık).
    pub(crate) fn qr_act(&mut self, act: qr::Act, (kind, text, copy, title): (qr::Kind, Zeroizing<String>, Zeroizing<String>, String)) {
        let note = |app: &mut Self, title: String, body: String| app.push_note(Note { app: "QR".into(), title, body, ..Default::default() });
        match act {
            qr::Act::Vault if kind == qr::Kind::Totp => self.qr_to_vault(text),
            qr::Act::Open if kind == qr::Kind::Url => unsafe {
                info!("QR bağlantısı açıldı: {title}");
                ShellExecuteW(None, w!("open"), &HSTRING::from(text.trim()), None, None, SW_SHOWNORMAL);
            },
            qr::Act::Copy => {
                let ok = carlui_clip::write::set(self.island.hwnd, carlui_clip::write::Data::Text(&copy)).is_some();
                let head = if ok { t!("QR panoya kopyalandı", "QR copied to clipboard") } else { t!("Panoya konamadı", "Couldn't copy") };
                note(self, head.into(), title);
            }
            _ => {}
        }
    }

    /// 2FA QR'ını Carl Vault'a verir. Anahtar yalnızca kasanın doğrulanmış
    /// yerel borusuna gider (panoya ya da diske yazılmaz). Kasa kapalıysa
    /// açılır ve hazır olunca istek yinelenir.
    pub(super) fn qr_to_vault(&mut self, uri: Zeroizing<String>) {
        use carlui_core::vaultlink::{ask, Request};
        let raw = self.island.hwnd.0 as isize;
        let notes = self.notes_in.clone();
        let _ = std::thread::Builder::new().name("qr-vault".into()).spawn(move || {
            let mut req = Request::ImportTotp { uri: uri.to_string() };
            drop(uri);
            unsafe {
                // Kasa penceresi öne gelebilsin (odak şu an bizde).
                let _ = AllowSetForegroundWindow(ASFW_ANY);
            }
            let mut reply = ask(&req);
            if reply.is_err() {
                let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("carlui-vault.exe")));
                if exe.is_some_and(|e| std::process::Command::new(e).spawn().is_ok()) {
                    for _ in 0..30 {
                        std::thread::sleep(Duration::from_millis(250));
                        unsafe {
                            let _ = AllowSetForegroundWindow(ASFW_ANY);
                        }
                        reply = ask(&req);
                        if reply.is_ok() {
                            break;
                        }
                    }
                }
            }
            if let Request::ImportTotp { uri } = &mut req {
                uri.zeroize();
            }
            let (ok, msg) = match reply {
                Ok(r) => (r.ok, r.message),
                Err(m) => (false, m),
            };
            info!("QR: Carl Vault aktarımı {}: {msg}", if ok { "tamam" } else { "olmadı" });
            let (title, body) = if ok { (t!("2FA Carl Vault'a aktarıldı", "2FA sent to Carl Vault").to_string(), msg) } else { (t!("Carl Vault'a aktarılamadı", "Couldn't send to Carl Vault").to_string(), msg) };
            if let Ok(mut q) = notes.lock() {
                q.push_back(Note { app: "Carl Vault".into(), title, body, ..Default::default() });
            }
            unsafe {
                let _ = PostMessageW(HWND(raw as _), WM_APP_NOTE, WPARAM(0), LPARAM(0));
            }
        });
    }

    /// PNG'yi dosyaya (ve Kopyala'da panoya) yazar, adaya bildirim düşer.
    /// `game`: alan seçilmeden bütün oyun ekranı alındı.
    pub(super) fn shot_store(&mut self, png: Vec<u8>, w: u32, h: u32, out: Out, editing: Option<PathBuf>, game: bool) {
        // Enter (ve özel tam ekran) ayardaki varsayılan eylemi yapar.
        let (copy, save) = match out {
            Out::Copy => (true, false),
            Out::Save => (false, true),
            _ => match self.cfg.shots.action {
                ShotAction::Copy => (true, false),
                ShotAction::Save => (false, true),
                ShotAction::Both => (true, true),
            },
        };
        let jpg = self.cfg.shots.format == ShotFormat::Jpg;
        let (date, time) = stamp();
        let base = self.cfg.shots.file_name(&date, &time);
        let ext = if jpg { "jpg" } else { "png" };
        let path = match &editing {
            Some(p) => p.clone(),
            None if crate::sandbox::on() => unique(&crate::sandbox::dir(), &base, ext),
            None if save => unique(&desktop(), &base, ext),
            // Yalnızca kopyalanan da bir yere yazılır ki "Aç / Düzenle" çalışsın.
            None => {
                let dir = carlui_core::paths::data_dir().join("shots");
                let _ = std::fs::create_dir_all(&dir);
                unique(&dir, &base, ext)
            }
        };
        // Düzenlenen dosya kendi biçiminde kalır.
        let as_jpg = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"));
        let bytes = if as_jpg { carlui_clip::image::wic().and_then(|wic| carlui_clip::image::png_to_jpg(&wic, &png)) } else { None };
        if let Err(e) = std::fs::write(&path, bytes.as_deref().unwrap_or(&png)) {
            carlui_core::warn!("ekran görüntüsü yazılamadı: {e}");
        }
        let out = if copy { Out::Copy } else { Out::Save };
        let mut clip_id = None;
        if copy
            && carlui_clip::write::set(self.island.hwnd, carlui_clip::write::Data::Png(&png)).is_some() {
                clip_id = Some(format!("t:{}", carlui_clip::store::now_ms()));
            }
        let p = path.display().to_string();
        info!("ekran görüntüsü {}×{}: {} ({})", w, h, p, if out == Out::Copy { "kopyalandı" } else { "kaydedildi" });
        self.shots.last = Some(p.clone());
        self.shots.count += 1;
        let thumb = carlui_clip::image::wic().and_then(|wic| carlui_clip::image::thumb_png(&wic, &png, 96)).map(Arc::new);
        // Düzenlenen resmin eski bildirimi yenisiyle değişsin.
        self.hub.notes.retain(|n| n.shot.as_deref() != Some(p.as_str()));
        let body = match (out, editing.is_some()) {
            (Out::Copy, false) if game => t!(format!("Oyun ekranı panoda · {w}×{h} · alan için Düzenle"), format!("Game screen on clipboard · {w}×{h} · Edit to crop")),
            (Out::Copy, false) if save => t!(format!("Panoya kopyalandı, masaüstüne kaydedildi · {w}×{h}"), format!("Copied and saved to desktop · {w}×{h}")),
            (Out::Copy, _) => t!(format!("Panoya kopyalandı · {w}×{h}"), format!("Copied to clipboard · {w}×{h}")),
            (_, true) => t!("Düzenleme kaydedildi", "Edit saved").to_string(),
            _ => t!(format!("Masaüstüne kaydedildi · {w}×{h}"), format!("Saved to desktop · {w}×{h}")),
        };
        self.push_note(Note { app: t!("Ekran görüntüsü", "Screenshot").into(), title: t!("Ekran görüntüsü", "Screenshot").into(), body, logo: thumb, shot: Some(p), clip_id, ..Default::default() });
    }

    /// Test: `shot-start`, `shot-edit {path}`, `shot-key {vk, ctrl}`, `shot-down/move/up {x, y}`, `shot-char {c}`.
    pub(crate) fn shot_event(&mut self, name: &str, data: &serde_json::Value) {
        let f = |k: &str| data.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        match name {
            "shot-start" => self.shot_start(),
            "shot-edit" => self.shot_edit(data.get("path").and_then(|v| v.as_str()).unwrap_or_default()),
            "shot-key" => {
                let (vk, ctrl) = (f("vk") as u16, data.get("ctrl").and_then(|v| v.as_bool()).unwrap_or(false));
                self.shot_input(|o| o.key(vk, ctrl));
            }
            "shot-down" => self.shot_input(|o| o.down(f("x"), f("y"))),
            "shot-move" => self.shot_input(|o| {
                o.moved(f("x"), f("y"), true);
                Out::None
            }),
            "shot-up" => self.shot_input(|o| o.up(f("x"), f("y"))),
            "shot-char" => {
                for c in data.get("c").and_then(|v| v.as_str()).unwrap_or_default().chars() {
                    self.shot_input(|o| {
                        o.char(c);
                        Out::None
                    });
                }
            }
            _ => {}
        }
    }
}
