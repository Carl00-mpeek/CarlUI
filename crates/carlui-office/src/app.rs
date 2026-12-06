//! Bu modül "tek pencerede dört belge türü (tablo, metin, sunu, PDF) aynı
//! menü, kaydetme ve kapatma akışıyla çalışsın" sorununu çözüyor. Her tür
//! `View` arayüzünü uygular; pencere olayları (tuş, fare, çizim) etkin
//! görünüme iletilir. Belge yokken ana ekran (yeni / aç / son dosyalar) çizilir.
//! Her belge kendi sürecinde açılır: ikinci dosya yeni pencere demektir,
//! pencere kapanınca süreç biter, arka planda hiçbir şey kalmaz.

use crate::{dialog, recent};
use carlui_core::t;
use carlui_ui::paint::{Painter, R};
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    time::Instant,
};
use windows::{
    core::HSTRING,
    Win32::{Foundation::HWND, UI::WindowsAndMessaging::*},
};

/// Araç çubuğu ve menü komutları (tüm görünümler için ortak; ilgisiz olanı görünüm yok sayar).
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Bold,
    Italic,
    Underline,
    Strike,
    Align(crate::rich::PAlign),
    /// Punto artır (+1) / azalt (-1).
    Size(i8),
    /// 0 = normal, 1.. = başlık düzeyi.
    Heading(u8),
    Color(u32),
    ColorMenu,
    Undo,
    Redo,
    Zoom(i8),
    /// Sayfa / slayt / sekme seç.
    Pick(usize),
    Add,
    Remove,
    Duplicate,
    Rotate,
    /// PDF'ye not ekleme kipini aç/kapat.
    NoteTool,
    Merge,
    Extract,
    Present,
    /// Slayta metin kutusu ekle.
    TextBox,
    /// Sayı biçimi: 0 genel, 1 sayı, 2 para, 3 yüzde, 4 tarih.
    NumFmt(u8),
    /// Görünüme özel menü (sağ tık / "daha fazla").
    More,
    /// Görünüme özel araç (tabloda: otomatik toplam, sırala, süz, dondur, bul…).
    Tool(u8),
    /// Sekmeye sağ tık: sekme menüsü.
    TabMenu(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    NewSheet,
    NewDoc,
    Open,
    Recent(usize),
    Save,
    SaveAs,
    FileMenu,
    Print,
    ExportPdf,
    /// Tablo / belge için koyu kâğıt aç-kapat.
    DarkPaper,
    View(Cmd),
    /// Belge alanı: fare olayı görünüme gider.
    Content,
    Scroll,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mouse {
    Down,
    Double,
    Move,
    Up,
    Right,
}

pub struct Keys {
    pub ctrl: bool,
    pub shift: bool,
}

/// `View::alt`a Alt+= için verilen sözde tuş kodu (gerçek tuşu klavyeye göre değişir).
pub const ALT_EQ: u16 = u16::MAX;

/// Her belge türünün görünümü.
pub trait View {
    /// Araç çubuğunun görünüme ait kısmı (`r` içinde, soldan sağa).
    fn toolbar(&mut self, p: &mut Painter<Act>, r: R);
    /// Belge alanı.
    fn paint(&mut self, p: &mut Painter<Act>, area: R);
    /// Alt durum çubuğundaki metin.
    fn status(&self) -> String {
        String::new()
    }
    fn cmd(&mut self, c: Cmd);
    /// Tuş; işlendiyse true.
    fn key(&mut self, vk: u16, k: &Keys) -> bool;
    /// Alt ile basılan tuş; işlendiyse true.
    fn alt(&mut self, _vk: u16, _ctrl: bool) -> bool {
        false
    }
    fn char(&mut self, ch: char) -> bool;
    fn mouse(&mut self, m: Mouse, pt: (f32, f32), k: &Keys);
    fn wheel(&mut self, d: f32, k: &Keys);
    fn dirty(&self) -> bool;
    /// Kaydedilecek dosya uzantısı (farklı kaydet önerisi).
    fn ext(&self) -> &'static str;
    /// Bu uzantılara kaydedebilir mi.
    fn can_save(&self, ext: &str) -> bool {
        ext == self.ext()
    }
    fn save(&mut self, path: &Path) -> Result<(), String>;
    /// Çizim hedefi yeniden kuruldu: bitmap/düzen önbelleklerini boşalt.
    fn reset_device(&mut self) {}
    /// İmleç yanıp sönmeli mi / arka planda iş var mı (zamanlayıcı için).
    fn ticking(&self) -> bool {
        false
    }
    /// Yazı imleci gösteriliyor mu.
    fn editing(&self) -> bool {
        false
    }
    /// Koyu kâğıt düğmesi gösterilsin mi (tablo, belge).
    fn paper(&self) -> bool {
        false
    }
    /// Tam ekran (sunu) kipi: çerçeve ve araç çubukları gizlenir.
    fn fullscreen(&self) -> bool {
        false
    }
    /// Yazdırma hazırlığı: sayfaların boyutu (96 dpi). Düzenler `rt` için kurulur.
    fn print_pages(&mut self, _rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget) -> Result<Vec<(f32, f32)>, String> {
        Err(t!("Bu dosya yazdırılamıyor.", "This file can't be printed.").into())
    }
    /// `print_pages`in bir sayfasını (0, 0)'dan başlayarak çizer.
    fn print_page(&mut self, _p: &mut Painter<Act>, _i: usize) {}
}

thread_local! {
    static NOTICE: RefCell<Option<Notice>> = const { RefCell::new(None) };
    static HWND_: Cell<isize> = const { Cell::new(0) };
    static CARET: Cell<Option<Instant>> = const { Cell::new(None) };
}

#[derive(Clone)]
pub struct Notice {
    pub text: String,
    pub at: Instant,
    /// İş yapıldı (✓) ya da yalnızca uyarı (i).
    pub done: bool,
}

/// Alttan kayan kısa bilgi: iş yapıldı.
pub fn toast(m: impl Into<String>) {
    NOTICE.with(|n| *n.borrow_mut() = Some(Notice { text: m.into(), at: Instant::now(), done: true }));
}

/// Alttan kayan uyarı: iş yapılmadı ya da dikkat isteyen bir şey var.
pub fn note(m: impl Into<String>) {
    NOTICE.with(|n| *n.borrow_mut() = Some(Notice { text: m.into(), at: Instant::now(), done: false }));
}

pub fn notice() -> Option<Notice> {
    NOTICE.with(|n| n.borrow().clone())
}

pub fn hwnd() -> HWND {
    HWND(HWND_.with(|h| h.get()) as _)
}

/// İmleç yeniden görünür olsun (tuşa basınca yanıp sönme baştan başlar).
pub fn caret_reset() {
    CARET.with(|c| c.set(Some(Instant::now())));
}

/// İmleç şu an görünür mü (530 ms yanar / söner).
pub fn caret_on() -> bool {
    let t = CARET.with(|c| c.get()).map(|t| t.elapsed().as_millis()).unwrap_or(0);
    (t / 530).is_multiple_of(2)
}

pub fn ask(text: &str, buttons: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    unsafe { MessageBoxW(hwnd(), &HSTRING::from(text), &HSTRING::from("Carl Office"), buttons) }
}

pub fn error(text: &str) {
    ask(text, MB_OK | MB_ICONWARNING);
}

/// Dosyayı önce yanına geçici adla yazar, sonra yerine taşır: yazma yarıda
/// kalırsa (disk dolu, elektrik) özgün dosya bozulmaz.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".carl-tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

pub struct App {
    pub view: Option<Box<dyn View>>,
    pub path: Option<PathBuf>,
    pub recent: Vec<PathBuf>,
    pub title: String,
}

impl App {
    pub fn new(hwnd: HWND) -> Self {
        HWND_.with(|h| h.set(hwnd.0 as isize));
        App { view: None, path: None, recent: recent::load(), title: String::new() }
    }

    pub fn name(&self) -> String {
        match &self.path {
            Some(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            None => match self.view.as_ref().map(|v| v.ext()) {
                Some("xlsx") => t!("Yeni tablo", "New spreadsheet").to_string(),
                Some("docx") => t!("Yeni belge", "New document").to_string(),
                Some(_) => t!("Adsız", "Untitled").to_string(),
                None => String::new(),
            },
        }
    }

    pub fn dirty(&self) -> bool {
        self.view.as_ref().is_some_and(|v| v.dirty())
    }

    /// Pencere başlığı değiştiyse günceller.
    pub fn sync_title(&mut self) {
        let t = match &self.view {
            None => "Carl Office".to_string(),
            Some(_) => format!("{}{} — Carl Office", if self.dirty() { "• " } else { "" }, self.name()),
        };
        if t != self.title {
            unsafe {
                let _ = SetWindowTextW(hwnd(), &HSTRING::from(t.as_str()));
            }
            self.title = t;
        }
    }

    /// Dosyayı açar. Bu pencerede zaten belge varsa yeni süreçte açar.
    pub fn open(&mut self, path: &Path) {
        if self.view.is_some() {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).arg(path).spawn();
            }
            return;
        }
        match crate::load(path) {
            Ok(v) => {
                self.view = Some(v);
                self.path = Some(path.to_path_buf());
                self.recent = recent::add(path);
                carlui_core::info!("açıldı: {}", path.display());
            }
            Err(e) => {
                carlui_core::warn!("açılamadı {}: {e}", path.display());
                error(&format!("{}\n\n{}\n{e}", t!("Dosya açılamadı.", "Couldn't open the file."), path.display()));
            }
        }
    }

    fn new_view(&mut self, v: Box<dyn View>, arg: &str) {
        if self.view.is_some() {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).arg(arg).spawn();
            }
            return;
        }
        self.view = Some(v);
        self.path = None;
    }

    pub fn act(&mut self, a: Act) {
        match a {
            Act::NewSheet => self.new_view(Box::new(crate::sheet::view::SheetView::new(crate::sheet::Book::new_blank())), "--new-sheet"),
            Act::NewDoc => self.new_view(Box::new(crate::doc::view::DocView::new(crate::doc::Document::blank())), "--new-doc"),
            Act::Open => {
                if let Some(p) = dialog::open(hwnd()) {
                    self.open(&p);
                }
            }
            Act::Recent(i) => {
                if let Some(p) = self.recent.get(i).cloned() {
                    self.open(&p);
                }
            }
            Act::Save => {
                self.save(false);
            }
            Act::SaveAs => {
                self.save(true);
            }
            Act::FileMenu => self.file_menu(),
            Act::Print => self.print(),
            Act::ExportPdf => self.export_pdf(),
            Act::DarkPaper => {
                let on = crate::paper::toggle();
                toast(if on { t!("Koyu kâğıt açık", "Dark paper on") } else { t!("Koyu kâğıt kapalı", "Dark paper off") });
            }
            Act::View(c) => {
                if let Some(v) = self.view.as_mut() {
                    v.cmd(c);
                }
            }
            Act::Content | Act::Scroll => {}
        }
    }

    fn file_menu(&mut self) {
        use carlui_ui::glassmenu::{run, Icon, Row};
        let item = |id, text: &str, g| Row::Item { id, text: text.to_string(), icon: Icon::Glyph(g, None) };
        let mut rows = vec![
            item(1, t!("Yeni tablo", "New spreadsheet"), '\u{E80A}'),
            item(2, t!("Yeni belge", "New document"), '\u{E8A5}'),
            item(3, t!("Aç…  (Ctrl+O)", "Open…  (Ctrl+O)"), '\u{E8E5}'),
            Row::Sep,
        ];
        if self.view.is_some() {
            rows.push(item(4, t!("Kaydet  (Ctrl+S)", "Save  (Ctrl+S)"), '\u{E74E}'));
            rows.push(item(5, t!("Farklı kaydet…", "Save as…"), '\u{E792}'));
            if self.view.as_ref().is_some_and(|v| v.ext() != "pdf") {
                rows.push(item(8, t!("PDF olarak kaydet…", "Save as PDF…"), '\u{EA90}'));
            }
            rows.push(item(7, t!("Yazdır…  (Ctrl+P)", "Print…  (Ctrl+P)"), '\u{E749}'));
        }
        if let Some(p) = &self.path {
            if p.parent().is_some() {
                rows.push(item(6, t!("Klasörde göster", "Show in folder"), '\u{E838}'));
            }
        }
        let mut pt = windows::Win32::Foundation::POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        match run(hwnd(), rows, None, (pt.x, pt.y)) {
            Some(1) => self.act(Act::NewSheet),
            Some(2) => self.act(Act::NewDoc),
            Some(3) => self.act(Act::Open),
            Some(4) => self.act(Act::Save),
            Some(5) => self.act(Act::SaveAs),
            Some(7) => self.act(Act::Print),
            Some(8) => self.act(Act::ExportPdf),
            Some(6) => {
                if let Some(p) = &self.path {
                    let _ = std::process::Command::new("explorer.exe").arg(format!("/select,{}", p.display())).spawn();
                }
            }
            _ => {}
        }
    }

    /// Dosya adı (uzantısız); kaydedilmemişse türün adı.
    fn stem(&self) -> String {
        let ext = self.view.as_ref().map_or("", |v| v.ext());
        self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| self_name(ext))
    }

    fn print(&mut self) {
        let title = self.stem();
        let Some(v) = self.view.as_mut() else { return };
        match crate::print::dialog(hwnd(), v.as_mut(), &title) {
            Ok(Some(n)) => {
                carlui_core::info!("yazdırıldı: {n} sayfa");
                toast(if carlui_core::lang::is_tr() { format!("{n} sayfa yazıcıya gönderildi") } else { format!("Sent {n} pages to the printer") });
            }
            Ok(None) => {}
            Err(e) => {
                carlui_core::warn!("yazdırılamadı: {e}");
                error(&format!("{}\n\n{e}", t!("Yazdırılamadı.", "Couldn't print.")));
            }
        }
    }

    fn export_pdf(&mut self) {
        let title = self.stem();
        let Some(v) = self.view.as_mut() else { return };
        let Some(to) = dialog::save(hwnd(), &format!("{title}.pdf"), "pdf") else { return };
        match crate::print::to_pdf(v.as_mut(), &title).and_then(|b| write_atomic(&to, &b)) {
            Ok(()) => {
                carlui_core::info!("PDF yazıldı: {}", to.display());
                toast(t!("PDF kaydedildi", "PDF saved"));
            }
            Err(e) => {
                carlui_core::warn!("PDF yazılamadı {}: {e}", to.display());
                error(&format!("{}\n\n{e}", t!("PDF kaydedilemedi.", "Couldn't save the PDF.")));
            }
        }
    }

    /// Kaydeder; başarılıysa true. `as_new`: her zaman yer sor.
    pub fn save(&mut self, as_new: bool) -> bool {
        let Some(v) = self.view.as_mut() else { return false };
        let cur_ext = self.path.as_ref().and_then(|p| p.extension()).map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        // Biçim yazılamıyorsa (.xls) farklı kaydet'e düş.
        let target = match &self.path {
            Some(p) if !as_new && v.can_save(&cur_ext) => p.clone(),
            _ => {
                let stem = self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| self_name(v.ext()));
                let Some(p) = dialog::save(hwnd(), &format!("{stem}.{}", v.ext()), v.ext()) else { return false };
                p
            }
        };
        match v.save(&target) {
            Ok(()) => {
                self.path = Some(target.clone());
                self.recent = recent::add(&target);
                toast(t!("Kaydedildi", "Saved"));
                carlui_core::info!("kaydedildi: {}", target.display());
                true
            }
            Err(e) => {
                carlui_core::warn!("kaydedilemedi {}: {e}", target.display());
                error(&format!("{}\n\n{e}", t!("Kaydedilemedi.", "Couldn't save.")));
                false
            }
        }
    }

    /// Kapatmadan önce: değişiklik varsa sor. Kapanabilirse true.
    pub fn confirm_close(&mut self) -> bool {
        if !self.dirty() {
            return true;
        }
        let q = format!("{}\n\n{}", t!("Değişiklikler kaydedilsin mi?", "Save your changes?"), self.name());
        match ask(&q, MB_YESNOCANCEL | MB_ICONQUESTION) {
            IDYES => self.save(false),
            IDNO => true,
            _ => false,
        }
    }
}

fn self_name(ext: &str) -> String {
    match ext {
        "xlsx" => t!("Tablo", "Spreadsheet").to_string(),
        "docx" => t!("Belge", "Document").to_string(),
        "pptx" => t!("Sunu", "Presentation").to_string(),
        _ => t!("Belge", "Document").to_string(),
    }
}
