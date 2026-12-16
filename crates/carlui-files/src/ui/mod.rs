//! Pencere: iki panel, üstte arama, altta işlev tuşları ya da ilerleme.
//! Disk okuması, arama, kopyalama ve arşiv işleri arka planda yürür;
//! sonuçlar kuyruğa düşer ve `WM_APP_TICK` ile pencereye bildirilir.
//! Aynı anda tek aktarım işi çalışır (ilerleme çubuğu ve İptal onundur).

mod draw;
mod icons;
pub use icons::is_image;
mod panel;

use crate::{
    arc,
    field::Field,
    fsx::{self, Clash, Entry, Progress, Report},
    search,
};
pub use carlui_core::filedlg::Kind as PickKind;
use carlui_ui::{
    glassmenu::{self, Icon, Row},
    paint::R,
    view::{self, Ctx, Opts, View, WM_APP_TICK},
};
use icons::Icons;
use panel::{Loc, Panel, Unpacked};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Instant,
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::{Com::*, Ole::*},
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{GetDoubleClickTime, ReleaseCapture},
            Shell::{Common::ITEMIDLIST, ILCreateFromPathW, ILFree, SHCreateShellItemArrayFromIDLists, SHDoDragDrop, BHID_DataObject},
            WindowsAndMessaging::*,
        },
    },
};

static HIDDEN: AtomicBool = AtomicBool::new(false);

pub fn show_hidden() -> bool {
    HIDDEN.load(Ordering::Relaxed)
}

/// Seçici kipte listede gizlenenler: (kutu türü, izinli uzantılar, hepsini göster).
static PICK_RULE: Mutex<Option<(PickKind, Vec<String>, bool)>> = Mutex::new(None);

/// Seçici kipte bu öğe listede gösterilmez mi (klasör seçerken dosyalar,
/// dosya açarken süzgece uymayanlar).
pub fn pick_hides(e: &Entry) -> bool {
    let g = PICK_RULE.lock().unwrap_or_else(|e| e.into_inner());
    let Some((kind, exts, all)) = g.as_ref() else { return false };
    if e.dir || *all {
        return false;
    }
    if *kind == PickKind::Folder {
        return true;
    }
    !exts.is_empty() && !Path::new(&e.name).extension().is_some_and(|x| exts.iter().any(|w| x.to_string_lossy().eq_ignore_ascii_case(w)))
}

/// Alt basılı mı (Alt+sürükle: klasörü yan panelde aç).
pub fn alt() -> bool {
    unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x12) < 0 }
}

#[derive(Clone, Debug)]
pub enum A {
    Nothing,
    Search,
    Scope(u8),
    Hidden,
    Swap,
    Split,
    /// Önizleme panelini aç/kapat.
    Preview,
    Back(usize),
    Fwd(usize),
    /// Sol menü: etkin panelde aç.
    Nav(Loc),
    Up(usize),
    Refresh(usize),
    Go(usize, Loc),
    Col(usize, u8),
    Row(usize, usize),
    List(usize),
    ClearFilter(usize),
    Cancel,
    ModalField,
    ModalOk,
    ModalCancel,
    /// Sol menü ile liste arasındaki ayırıcı (sürüklenir).
    Splitter,
    /// Seçici kip: bulunulan klasörü kutuya ver.
    PickDir,
    /// Seçici kip: seçili dosyaları kutuya ver.
    PickSel,
    /// Seçici kip: vazgeç (gizli kutu da iptal edilir).
    PickCancel,
    /// Seçici kip: Windows'un kendi kutusuna dön.
    PickNative,
    /// Seçici kip: kutunun dosya türü süzgecini aç/kapat.
    PickAll,
    /// Adres çubuğunun boş yeri: tıklayınca yol yazılarak düzenlenir.
    Address(usize),
    /// Düzenlenen adres kutusu.
    AddrField,
    /// Adres önerilerinden biri.
    AddrPick(usize),
}

/// Adres çubuğu yazı kipindeyken: yazılan yol ve ona uyan alt klasörler.
pub struct Addr {
    pub field: Field,
    pub side: usize,
    /// Yazılanın son parçasıyla başlayan klasörler (açılır liste).
    pub sugg: Vec<PathBuf>,
    /// Listede seçili öneri (↑/↓).
    pub pick: Option<usize>,
    /// Son Enter'da yol bulunamadı (kırmızı çerçeve).
    pub bad: bool,
}

/// Yazılan yolu açar: tırnaklar, `~` ve `%DEĞİŞKEN%`.
fn expand(s: &str) -> PathBuf {
    let s = s.trim().trim_matches('"').replace('/', "\\");
    let mut out = String::new();
    let mut rest = s.as_str();
    while let Some(a) = rest.find('%') {
        let Some(b) = rest[a + 1..].find('%') else { break };
        out.push_str(&rest[..a]);
        let name = &rest[a + 1..a + 1 + b];
        match std::env::var(name) {
            Ok(v) if !name.is_empty() => out.push_str(&v),
            _ => out.push_str(&rest[a..a + 2 + b]),
        }
        rest = &rest[a + 2 + b..];
    }
    out.push_str(rest);
    if let Some(tail) = out.strip_prefix('~') {
        return fsx::home().join(tail.trim_start_matches('\\'));
    }
    // "C:" tek başına o sürücünün köküdür.
    if out.len() == 2 && out.ends_with(':') {
        out.push('\\');
    }
    PathBuf::from(out)
}

/// Dışarıdan sürüklenenlerin şu an vurgulanan hedefi.
#[derive(Clone, Debug)]
pub enum Hl {
    /// Panel; satır varsa o klasör, yoksa panelin kendisi.
    Panel(usize, Option<usize>),
    /// Sol menüdeki klasör.
    Side(PathBuf),
}

/// Dışarıdan sürüklerken Alt basılı mı. Sürükleme Gezgin'in döngüsünde
/// sürdüğü için tuş durumu OLE'nin verdiği `keys`ten (MK_ALT) okunur.
fn alt_drop(keys: u32) -> bool {
    keys & 0x20 != 0 || alt()
}

/// Gezgin gibi: Ctrl kopyalar, Shift taşır; tuşsuzken aynı sürücüde taşır,
/// başka sürücüye kopyalar. Arşive hep kopyalanır.
fn drop_moves(paths: &[PathBuf], to: &Target, keys: u32) -> bool {
    let drive = |p: &Path| p.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase());
    match (keys & 8 != 0, keys & 4 != 0) {
        (true, _) => false,
        (_, true) => !matches!(to, Target::Zip(..)),
        _ => match to {
            Target::Dir(d) => paths.iter().all(|p| drive(p) == drive(d)),
            Target::Zip(..) => false,
        },
    }
}

/// Aktarımın gideceği yer.
#[derive(Clone, Debug)]
enum Target {
    Dir(PathBuf),
    Zip(PathBuf, String),
}

/// Fare bırakılınca ya da tuşla başlatılan, `tick` içinde yürütülen iş
/// (soru menüsü fare yakalaması sürerken açılamaz).
enum Op {
    Transfer { items: Vec<Entry>, src: Loc, ro: bool, to: Target, mv: bool },
    Delete { paths: Vec<PathBuf>, permanent: bool },
    Open { side: usize, entry: Entry },
    Menu { side: usize, row: Option<usize> },
    /// Geri Dönüşüm Kutusu: seçilileri kalıcı sil.
    Purge(Vec<Entry>),
    /// Zip'ten çıkarılanlar hazır: süren sürüklemeyi Windows'a devret.
    DragOut,
}

/// İş bitince yapılacak.
enum After {
    Refresh,
    /// Salt okunur arşiv açıldı: panelde göster.
    Enter { side: usize, archive: PathBuf, root: PathBuf },
    /// Arşivden çıkarılan tek dosyayı aç.
    Launch(PathBuf),
    /// Zip'ten dışarı sürüklenenler geçici klasöre çıkarıldı.
    Staged(Staged),
}

/// Zip'ten dışarı sürüklenirken geçici klasöre çıkarılan öğeler. Aynı seçim
/// yeniden sürüklenirse bir daha çıkarılmaz.
struct Staged {
    zip: PathBuf,
    stamp: u64,
    picks: Vec<String>,
    made: Vec<PathBuf>,
}

enum Msg {
    Listed { side: usize, gen: u64, res: std::result::Result<Vec<Entry>, String>, zip: Option<Arc<Vec<arc::Item>>>, stamp: u64, note: Option<String> },
    Found { side: usize, gen: u64, items: Vec<Entry>, done: bool },
    Done(Report, After),
    Drives(Vec<Entry>),
    /// Hızlı Erişim'deki klasörler (dock'la ortak liste).
    Pins(Vec<PathBuf>),
}

#[derive(Clone)]
struct Mail {
    queue: Arc<Mutex<Vec<Msg>>>,
    hwnd: isize,
}

impl Mail {
    fn send(&self, m: Msg) {
        self.queue.lock().unwrap_or_else(|e| e.into_inner()).push(m);
        self.poke();
    }
    fn poke(&self) {
        unsafe {
            let _ = PostMessageW(HWND(self.hwnd as _), WM_APP_TICK, WPARAM(0), LPARAM(0));
        }
    }
}

fn work(mail: &Mail, f: impl FnOnce(&Mail) + Send + 'static) {
    let mail = mail.clone();
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        f(&mail);
    });
}

pub struct Job {
    pub title: String,
    pub prog: Arc<Progress>,
    pub started: Instant,
}

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum Focus {
    Panel,
    Search,
    Modal,
    /// Adres çubuğuna yol yazılıyor (`Ui::addr`).
    Address,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ModalKind {
    Rename,
    NewDir,
}

pub struct Modal {
    pub kind: ModalKind,
    pub side: usize,
    pub field: Field,
    pub old: Option<PathBuf>,
    pub error: Option<String>,
}

struct Drag {
    side: usize,
    pos: usize,
    start: (f32, f32),
    moved: bool,
    /// Basınca satır zaten seçiliydi (Ctrl+tık bırakınca çıkarır).
    was_sel: bool,
}

/// Fareyle çizilen seçim çerçevesi.
pub struct Band {
    pub side: usize,
    /// Başlangıç: liste içindeki satır konumu (kesirli, kaydırmadan bağımsız).
    pub anchor: f32,
    base: std::collections::HashSet<usize>,
    moved: bool,
    start: (f32, f32),
    row: Option<usize>,
}

/// Paneller ve satırları: çizimde ölçülür, fare olaylarında kullanılır.
#[derive(Clone, Copy, Default)]
pub struct Geo {
    pub card: R,
    pub list: R,
    pub row_h: f32,
}

struct Clip {
    items: Vec<Entry>,
    src: Loc,
    ro: bool,
    cut: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Saved {
    left: Option<PathBuf>,
    right: Option<PathBuf>,
    hidden: bool,
    sort: [(u8, bool); 2],
    #[serde(default)]
    split: bool,
    #[serde(default)]
    pins: Vec<PathBuf>,
    #[serde(default)]
    preview: bool,
    #[serde(default)]
    side_w: Option<f32>,
    /// Eski sabitlemeler dock'un Hızlı Erişim'ine bir kez aktarıldı mı.
    #[serde(default)]
    pins_linked: bool,
}

fn saved_file() -> PathBuf {
    carlui_core::paths::data_dir().join("files.json")
}

pub struct Ui {
    pub panels: [Panel; 2],
    pub side: usize,
    /// Yan yana iki panel mi (varsayılan tek panel).
    pub split: bool,
    /// Sağda seçili öğenin önizleme paneli (tek panelde).
    pub preview: bool,
    /// Hızlı erişime sabitlenen klasörler (sol menü). Dock'taki Hızlı Erişim
    /// yığınıyla aynı liste: `carlui_core::quick_access` klasöründeki kısayollar.
    pub pins: Vec<PathBuf>,
    pins_linked: bool,
    /// Sol menüdeki sürücüler.
    pub drives: Vec<Entry>,
    pub side_rect: R,
    /// Sol menüdeki klasör satırları (son çizim): sürüklenenler bunlara bırakılabilir.
    pub side_hits: Vec<(R, PathBuf)>,
    /// Son çizimdeki pencere yüksekliği (mantıksal piksel).
    pub win_h: f32,
    pub side_scroll: f32,
    /// Sol menünün istenen genişliği (ayırıcıyla değişir).
    pub side_w: f32,
    /// Ayırıcı sürükleniyor: (başlangıç x, başlangıç genişliği).
    pub side_drag: Option<(f32, f32)>,
    /// Son çizimdeki pencere genişliği (mantıksal piksel).
    pub win_w: f32,
    pub focus: Focus,
    pub search: Field,
    /// Adres yazı kipi (yalnız `focus == Focus::Address` iken geçerli).
    pub addr: Option<Addr>,
    /// Son çizimdeki adres kutusu.
    pub addr_rect: R,
    /// 0 bu klasörde, 1 her yerde.
    pub scope: u8,
    roots: [Vec<PathBuf>; 2],
    stops: [Arc<AtomicBool>; 2],
    pub job: Option<Job>,
    pending: Option<Op>,
    pub modal: Option<Modal>,
    pub toast: Option<(Vec<String>, Instant, bool)>,
    drag: Option<Drag>,
    staged: Option<Staged>,
    /// Çıkarma bitmeden masaüstüne bırakıldı: bitince oraya taşınır.
    drop_desktop: bool,
    pub band: Option<Band>,
    /// Dışarıdan sürüklenirken vurgulanan hedef.
    pub ext_hl: Option<Hl>,
    pub drag_at: (f32, f32),
    last_click: Option<(usize, usize, Instant)>,
    pub geo: [Geo; 2],
    pub places: Vec<(String, char, PathBuf)>,
    known: Vec<Unpacked>,
    clip: Option<Clip>,
    mail: Mail,
    pub icons: Icons,
    /// Fare üstündeki küçük resim (yol, zaman, satırdaki yeri): büyütülerek gösterilir.
    pub hover_thumb: Option<(PathBuf, u64, R)>,
    /// Farenin aynı küçük resimde beklemeye başladığı an.
    pub hover_since: Option<(PathBuf, Instant)>,
    /// Seçici kip: seçilen yolun yazılacağı Aç/Kaydet kutusu.
    pub pick: Option<isize>,
    /// Seçici kip: kutunun türü (aç / kaydet / klasör) ve süzgeci.
    pub pick_info: carlui_core::filedlg::Info,
    /// Seçici kip: süzgece uymayan dosyalar da gösteriliyor.
    pub pick_all: bool,
    /// Başlık çubuğunda gösterilen ad (son yazılan).
    shown: String,
    hwnd: HWND,
    ticks: u32,
}

pub fn fixed(p: &Path) -> bool {
    let s = p.to_string_lossy();
    let Some(root) = s.get(..3).filter(|r| r.ends_with(":\\")) else { return false };
    unsafe { windows::Win32::Storage::FileSystem::GetDriveTypeW(&HSTRING::from(root)) == 3 }
}

fn dir_stamp(p: &Path) -> u64 {
    use std::os::windows::fs::MetadataExt;
    std::fs::metadata(p).map(|m| m.last_write_time()).unwrap_or(0)
}

fn cursor() -> (i32, i32) {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    (pt.x, pt.y)
}

fn desktop() -> Option<PathBuf> {
    fsx::places().into_iter().find(|p| p.1 == '\u{E8FC}').map(|p| p.2)
}

/// Fare masaüstünün (simge alanının) üstünde mi.
fn over_desktop() -> bool {
    let (x, y) = cursor();
    let mut b = [0u16; 32];
    let n = unsafe { GetClassNameW(GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT), &mut b) };
    matches!(String::from_utf16_lossy(&b[..n.max(0) as usize]).as_str(), "Progman" | "WorkerW")
}

fn item(id: usize, text: &str, g: char) -> Row {
    Row::Item { id, text: text.to_string(), icon: Icon::Glyph(g, None) }
}

impl Ui {
    fn panel(&mut self) -> &mut Panel {
        &mut self.panels[self.side]
    }

    pub fn say(&mut self, lines: Vec<String>, bad: bool) {
        self.toast = Some((lines, Instant::now(), bad));
    }

    // ------------------------------------------------------------ yükleme

    fn load(&mut self, side: usize) {
        let mail = self.mail.clone();
        let p = &mut self.panels[side];
        p.gen += 1;
        let gen = p.gen;
        p.loading = true;
        p.error = None;
        match p.loc.clone() {
            Loc::Drives => work(&mail, move |m| m.send(Msg::Listed { side, gen, res: Ok(fsx::drives()), zip: None, stamp: 0, note: None })),
            Loc::Trash => work(&mail, move |m| m.send(Msg::Listed { side, gen, res: crate::trash::list(), zip: None, stamp: 0, note: None })),
            Loc::Dir(d) => work(&mail, move |m| {
                let stamp = dir_stamp(&d);
                m.send(Msg::Listed { side, gen, res: fsx::list_dir(&d), zip: None, stamp, note: None })
            }),
            Loc::Zip(f, inner) => {
                let stamp = dir_stamp(&f);
                if let Some(items) = p.zip.clone().filter(|_| p.stamp == stamp) {
                    p.set(arc::children(&items, &inner));
                    return;
                }
                work(&mail, move |m| {
                    let (res, zip, note) = match arc::zip_scan(&f) {
                        Ok(l) => {
                            let note = (!l.rejected.is_empty()).then(|| t!(format!("Güvenlik: {} güvensiz öğe gizlendi (yol kaçışı, aygıt adı ya da bağlantı)", l.rejected.len()), format!("Security: {} unsafe entries hidden (path escape, device name or link)", l.rejected.len())));
                            let items = Arc::new(l.items);
                            (Ok(arc::children(&items, &inner)), Some(items), note)
                        }
                        Err(e) => (Err(e), None, None),
                    };
                    m.send(Msg::Listed { side, gen, res, zip, stamp, note })
                });
            }
            Loc::Search(q, _) => {
                self.stops[side].store(true, Ordering::Relaxed);
                let stop = Arc::new(AtomicBool::new(false));
                self.stops[side] = stop.clone();
                let roots = self.roots[side].clone();
                let p = &mut self.panels[side];
                p.all.clear();
                p.view.clear();
                p.sel.clear();
                p.search_done = false;
                work(&mail, move |m| {
                    let query = search::Query::new(&q);
                    let mut sent = false;
                    search::run(roots, &query, 1, stop, |items, done| {
                        sent |= done;
                        m.send(Msg::Found { side, gen, items, done })
                    });
                    if !sent {
                        m.send(Msg::Found { side, gen, items: Vec::new(), done: true });
                    }
                });
            }
        }
    }

    pub fn navigate(&mut self, side: usize, loc: Loc) {
        if !matches!(loc, Loc::Search(..)) {
            self.stops[side].store(true, Ordering::Relaxed);
        }
        let p = &mut self.panels[side];
        p.go(loc);
        self.attach_unpacked(side);
        self.load(side);
    }

    /// Geçici çıkarma klasörüne (geri ile) dönüldüyse salt okunur kalsın.
    fn attach_unpacked(&mut self, side: usize) {
        let p = &mut self.panels[side];
        if p.unpacked.is_none() {
            if let Some(d) = p.loc.dir() {
                p.unpacked = self.known.iter().find(|u| fsx::inside(d, &u.root)).cloned();
            }
        }
    }

    fn back(&mut self, side: usize) {
        let p = &mut self.panels[side];
        let Some(l) = p.back.pop() else { return };
        let keep = p.loc.clone();
        let mut fwd = std::mem::take(&mut p.fwd);
        p.go(l);
        p.back.pop();
        fwd.push(keep.clone());
        p.fwd = fwd;
        // Geri dönülen yerde az önce çıkılan klasör seçili olsun.
        if let (Loc::Dir(d), Loc::Dir(old)) = (&p.loc, &keep) {
            if let Ok(rel) = old.strip_prefix(d) {
                if let Some(first) = rel.components().next() {
                    p.keep = vec![first.as_os_str().to_string_lossy().into_owned()];
                }
            }
        }
        self.attach_unpacked(side);
        self.load(side);
    }

    fn forward(&mut self, side: usize) {
        let p = &mut self.panels[side];
        let Some(l) = p.fwd.pop() else { return };
        let fwd = std::mem::take(&mut p.fwd);
        p.go(l);
        p.fwd = fwd;
        self.attach_unpacked(side);
        self.load(side);
    }

    fn up(&mut self, side: usize) {
        if let Some((loc, name)) = self.panels[side].parent() {
            self.navigate(side, loc);
            self.panels[side].keep = vec![name];
        } else if matches!(self.panels[side].loc, Loc::Search(..)) {
            self.back(side);
        }
    }

    fn receive(&mut self, m: Msg) {
        match m {
            Msg::Listed { side, gen, res, zip, stamp, note } => {
                let p = &mut self.panels[side];
                if gen != p.gen {
                    return;
                }
                p.stamp = stamp;
                if zip.is_some() {
                    p.zip = zip;
                }
                match res {
                    Ok(v) => p.set(v),
                    Err(e) => {
                        p.loading = false;
                        p.set(Vec::new());
                        p.error = Some(e);
                    }
                }
                if let Some(n) = note {
                    self.say(vec![n], true);
                }
            }
            Msg::Found { side, gen, items, done } => {
                let p = &mut self.panels[side];
                if gen != p.gen {
                    return;
                }
                p.loading = false;
                p.all.extend(items);
                p.search_done = done;
                p.refilter_keep(show_hidden());
            }
            Msg::Done(rep, after) => self.finished(rep, after),
            Msg::Drives(d) => self.drives = d,
            Msg::Pins(p) => self.pins = p,
        }
    }

    fn finished(&mut self, rep: Report, after: After) {
        let title = self.job.take().map(|j| j.title).unwrap_or_default();
        match after {
            After::Enter { side, archive, root } => {
                self.known.retain(|u| u.archive != archive);
                let u = Unpacked { archive, root: root.clone() };
                self.known.push(u.clone());
                self.panels[side].go(Loc::Dir(root));
                self.panels[side].unpacked = Some(u);
                self.load(side);
            }
            After::Launch(p) => {
                if !rep.failed.is_empty() {
                    self.report(&title, &rep);
                } else {
                    fsx::open(&p);
                }
                return;
            }
            After::Staged(st) => {
                let to_desktop = std::mem::take(&mut self.drop_desktop);
                let held = self.drag.as_ref().is_some_and(|d| d.moved);
                if rep.cancelled || st.made.is_empty() {
                    self.drag = None;
                    self.report(&title, &rep);
                    return;
                }
                let made = st.made.clone();
                self.staged = Some(st);
                if !rep.failed.is_empty() {
                    self.report(&title, &rep);
                }
                if held {
                    // Fare pencereye geri döndüyse yeniden çıkınca devredilir.
                    if self.outside(self.drag_at) {
                        self.later(Op::DragOut);
                    }
                } else if let (true, Some(to)) = (to_desktop, desktop()) {
                    self.staged = None;
                    let src = made[0].parent().map(Path::to_path_buf).unwrap_or_default();
                    let items = made.into_iter().map(|p| Entry { name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), dir: p.is_dir(), path: p, ..Default::default() }).collect();
                    self.later(Op::Transfer { items, src: Loc::Dir(src), ro: false, to: Target::Dir(to), mv: true });
                } else if rep.failed.is_empty() {
                    self.say(vec![t!("Dosyalar hazır; şimdi yeniden sürükleyip bırakın.", "Files are ready; drag them out again.").into()], false);
                }
                return;
            }
            After::Refresh => {
                // Yeni öğeler bulundukları panelde seçili gelsin.
                for side in 0..2 {
                    if let Some(d) = self.panels[side].loc.dir().map(Path::to_path_buf) {
                        let names: Vec<String> = rep.made.iter().filter(|m| m.parent() == Some(d.as_path())).filter_map(|m| m.file_name()).map(|n| n.to_string_lossy().into_owned()).collect();
                        if !names.is_empty() {
                            self.panels[side].keep = names;
                        }
                    }
                    self.panels[side].zip = None;
                    if !matches!(self.panels[side].loc, Loc::Search(..)) {
                        self.load(side);
                    }
                }
            }
        }
        self.report(&title, &rep);
    }

    fn report(&mut self, title: &str, rep: &Report) {
        if rep.cancelled {
            self.say(vec![t!(format!("{title}: iptal edildi"), format!("{title}: cancelled"))], true);
        } else if !rep.failed.is_empty() {
            let mut lines = vec![t!(format!("{title}: {} tamam, {} sorun", rep.ok, rep.failed.len()), format!("{title}: {} done, {} problems", rep.ok, rep.failed.len()))];
            lines.extend(rep.failed.iter().take(4).cloned());
            if rep.failed.len() > 4 {
                lines.push(t!(format!("… ve {} tane daha", rep.failed.len() - 4), format!("… and {} more", rep.failed.len() - 4)));
            }
            self.say(lines, true);
        } else if rep.ok > 0 && !title.is_empty() {
            self.say(vec![t!(format!("{title}: tamamlandı ({} öğe)", rep.ok), format!("{title}: finished ({} items)", rep.ok))], false);
        }
    }

    // ---------------------------------------------------------------- işler

    fn start(&mut self, title: String, f: impl FnOnce(&Progress) -> (Report, After) + Send + 'static) {
        if self.job.is_some() {
            self.say(vec![t!("Önce süren işin bitmesini bekleyin.", "Wait for the running job to finish first.").into()], true);
            return;
        }
        let prog = Arc::new(Progress::default());
        self.job = Some(Job { title, prog: prog.clone(), started: Instant::now() });
        work(&self.mail, move |m| {
            let (rep, after) = f(&prog);
            m.send(Msg::Done(rep, after));
        });
    }

    fn later(&mut self, op: Op) {
        self.pending = Some(op);
        self.mail.poke();
    }

    /// Paneldeki yerin aktarım hedefi olarak karşılığı.
    fn target_of(&self, side: usize, row: Option<usize>) -> Option<Target> {
        let p = &self.panels[side];
        if let Some(e) = row.and_then(|r| p.view.get(r)).map(|&i| &p.all[i]).filter(|e| e.dir) {
            return match &p.loc {
                Loc::Zip(f, _) => Some(Target::Zip(f.clone(), e.path.to_string_lossy().into_owned())),
                Loc::Drives => Some(Target::Dir(e.path.clone())),
                Loc::Trash => None,
                _ if p.unpacked.is_some() => None,
                _ => Some(Target::Dir(e.path.clone())),
            };
        }
        match &p.loc {
            Loc::Zip(f, inner) => Some(Target::Zip(f.clone(), inner.clone())),
            _ => p.writable_dir().map(|d| Target::Dir(d.to_path_buf())),
        }
    }

    fn transfer_to_other(&mut self, mv: bool) {
        let other = 1 - self.side;
        let Some(to) = self.target_of(other, None) else {
            self.say(vec![t!("Karşı panele yazılamaz (salt okunur ya da arama sonucu).", "Can't write to the other panel (read-only or search results).").into()], true);
            return;
        };
        let p = &self.panels[self.side];
        let items = p.picked();
        if items.is_empty() || matches!(p.loc, Loc::Drives | Loc::Trash) {
            return;
        }
        self.later(Op::Transfer { items, src: p.loc.clone(), ro: p.unpacked.is_some(), to, mv });
    }

    fn run_transfer(&mut self, items: Vec<Entry>, src: Loc, ro: bool, to: Target, mv: bool) {
        // Salt okunur kaynaktan (açılmış arşiv, zip) taşınamaz: kopyalanır.
        let mv = mv && !ro && !matches!(src, Loc::Zip(..));
        let n = items.len();
        match (&src, to) {
            (Loc::Zip(..), Target::Zip(..)) => {
                self.say(vec![t!("Arşivden arşive doğrudan aktarılamaz; önce bir klasöre çıkarın.", "Can't move between archives directly; extract to a folder first.").into()], true);
            }
            (Loc::Zip(f, base), Target::Dir(dest)) => {
                let clash = match self.ask_clash(&dest, items.iter().map(|e| e.name.clone())) {
                    Some(c) => c,
                    None => return,
                };
                let (f, base) = (f.clone(), base.clone());
                let picks: Vec<String> = items.iter().map(|e| e.path.to_string_lossy().into_owned()).collect();
                self.start(t!("Çıkarılıyor", "Extracting").into(), move |prog| (arc::zip_extract(&f, &picks, &base, &dest, clash, prog), After::Refresh));
            }
            (_, Target::Zip(f, inner)) => {
                if mv {
                    self.say(vec![t!("Arşive yalnızca kopyalanır; kaynak dosyalar yerinde kaldı.", "Archives only take copies; the source files stay put.").into()], false);
                }
                let paths: Vec<PathBuf> = items.iter().map(|e| e.path.clone()).collect();
                self.start(t!("Arşive ekleniyor", "Adding to archive").into(), move |prog| (arc::zip_add(&f, &paths, &inner, prog), After::Refresh));
            }
            (_, Target::Dir(dest)) => {
                let paths: Vec<PathBuf> = items.iter().map(|e| e.path.clone()).collect();
                if paths.iter().all(|p| p.parent() == Some(dest.as_path())) {
                    return;
                }
                if let Some(p) = paths.iter().find(|p| p.is_dir() && fsx::inside(&dest, p)) {
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    self.say(vec![t!(format!("“{name}” kendi içine aktarılamaz."), format!("“{name}” can't go inside itself."))], true);
                    return;
                }
                let clash = match self.ask_clash(&dest, paths.iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned())) {
                    Some(c) => c,
                    None => return,
                };
                let title = if mv { t!(format!("{n} öğe taşınıyor"), format!("Moving {n} items")) } else { t!(format!("{n} öğe kopyalanıyor"), format!("Copying {n} items")) };
                self.start(title, move |prog| (fsx::transfer(&paths, &dest, mv, clash, prog), After::Refresh));
            }
        }
    }

    /// Hedefte aynı adlı öğe varsa ne yapılacağını sorar; None = vazgeç.
    fn ask_clash(&self, dest: &Path, names: impl Iterator<Item = String>) -> Option<Clash> {
        let same: Vec<String> = names.filter(|n| dest.join(n).exists()).collect();
        if same.is_empty() {
            return Some(Clash::KeepBoth);
        }
        let head = if same.len() == 1 { t!(format!("“{}” hedefte zaten var", same[0]), format!("“{}” already exists there", same[0])) } else { t!(format!("{} öğe hedefte zaten var", same.len()), format!("{} items already exist there", same.len())) };
        let rows = vec![
            Row::Header(head),
            item(1, t!("Üzerine yaz", "Replace"), '\u{E7A7}'),
            item(2, t!("Atla", "Skip"), '\u{E893}'),
            item(3, t!("İkisini de tut", "Keep both"), '\u{E8C8}'),
            Row::Sep,
            item(0, t!("Vazgeç", "Cancel"), '\u{E711}'),
        ];
        match glassmenu::run_popup(self.hwnd, rows, None, cursor()) {
            Some(1) => Some(Clash::Overwrite),
            Some(2) => Some(Clash::Skip),
            Some(3) => Some(Clash::KeepBoth),
            _ => None,
        }
    }

    fn delete(&mut self, permanent: bool) {
        let p = &self.panels[self.side];
        if matches!(p.loc, Loc::Trash) {
            let items = p.picked();
            if !items.is_empty() {
                self.later(Op::Purge(items));
            }
            return;
        }
        if p.unpacked.is_some() || matches!(p.loc, Loc::Zip(..) | Loc::Drives) {
            self.say(vec![t!("Burada silinemez (salt okunur).", "Can't delete here (read-only).").into()], true);
            return;
        }
        let paths: Vec<PathBuf> = p.picked().into_iter().map(|e| e.path).collect();
        if !paths.is_empty() {
            self.later(Op::Delete { paths, permanent });
        }
    }

    fn run_delete(&mut self, paths: Vec<PathBuf>, permanent: bool) {
        if permanent {
            let n = paths.len();
            let rows = vec![
                Row::Header(t!(format!("{n} öğe kalıcı olarak silinsin mi? Geri alınamaz."), format!("Permanently delete {n} items? This can't be undone."))),
                item(1, t!("Kalıcı olarak sil", "Delete permanently"), '\u{E74D}'),
                item(0, t!("Vazgeç", "Cancel"), '\u{E711}'),
            ];
            // Enter onaylar (Shift+Delete → Enter), Esc vazgeçer.
            if glassmenu::run_popup_default(self.hwnd, rows, None, cursor(), 1) != Some(1) {
                return;
            }
        }
        let title = if permanent { t!("Siliniyor", "Deleting") } else { t!("Geri dönüşüm kutusuna", "To Recycle Bin") };
        self.start(title.into(), move |_| (fsx::delete(&paths, permanent), After::Refresh));
    }

    /// Kutudaki öğeleri geri yükler ya da (onayla) kalıcı siler.
    fn run_trash(&mut self, items: Vec<Entry>, purge: bool) {
        if purge {
            let n = items.len();
            let rows = vec![
                Row::Header(t!(format!("{n} öğe kalıcı olarak silinsin mi? Geri alınamaz."), format!("Permanently delete {n} items? This can't be undone."))),
                item(1, t!("Kalıcı olarak sil", "Delete permanently"), '\u{E74D}'),
                item(0, t!("Vazgeç", "Cancel"), '\u{E711}'),
            ];
            if glassmenu::run_popup_default(self.hwnd, rows, None, cursor(), 1) != Some(1) {
                return;
            }
            self.start(t!("Siliniyor", "Deleting").into(), move |_| (crate::trash::purge(&items), After::Refresh));
        } else {
            self.start(t!("Geri yükleniyor", "Restoring").into(), move |_| (crate::trash::restore(&items), After::Refresh));
        }
    }

    fn run_empty(&mut self) {
        let rows = vec![
            Row::Header(t!("Geri Dönüşüm Kutusu boşaltılsın mı? İçindekiler kalıcı olarak silinir.", "Empty the Recycle Bin? Everything in it is deleted permanently.").into()),
            item(1, t!("Kutuyu boşalt", "Empty Recycle Bin"), '\u{E74D}'),
            item(0, t!("Vazgeç", "Cancel"), '\u{E711}'),
        ];
        if glassmenu::run_popup_default(self.hwnd, rows, None, cursor(), 1) != Some(1) {
            return;
        }
        self.start(t!("Kutu boşaltılıyor", "Emptying Recycle Bin").into(), move |_| (crate::trash::empty(), After::Refresh));
    }

    /// Kutudaki öğenin sağ tık menüsü.
    fn trash_menu(&mut self, side: usize, row: Option<usize>) {
        let p = &self.panels[side];
        let picked = p.picked();
        let mut rows = Vec::new();
        let one = picked.first().filter(|_| row.is_some()).cloned();
        if let Some(e) = &one {
            if !e.dir {
                rows.push(item(1, t!("Aç", "Open"), '\u{E8E5}'));
            }
            rows.push(item(2, t!("Geri yükle", "Restore"), '\u{E7A7}'));
            rows.push(Row::Sep);
            rows.push(item(3, t!("Kalıcı olarak sil   Del", "Delete permanently   Del"), '\u{E74D}'));
        } else {
            rows.push(item(4, t!("Yenile   Ctrl+R", "Refresh   Ctrl+R"), '\u{E72C}'));
            if !p.all.is_empty() {
                rows.push(item(5, t!("Tümünü geri yükle", "Restore all items"), '\u{E7A7}'));
                rows.push(Row::Sep);
                rows.push(item(6, t!("Kutuyu boşalt", "Empty Recycle Bin"), '\u{E74D}'));
            }
        }
        let Some(id) = glassmenu::run_popup(self.hwnd, rows, None, cursor()) else { return };
        match id {
            1 => {
                if let Some(e) = one {
                    self.open_entry(side, e);
                }
            }
            2 => self.run_trash(picked, false),
            3 => self.run_trash(picked, true),
            4 => self.refresh(side),
            5 => {
                let all = self.panels[side].all.clone();
                self.run_trash(all, false);
            }
            6 => self.run_empty(),
            _ => {}
        }
    }

    // ------------------------------------------------------------- açmak

    fn open_current(&mut self, side: usize) {
        let Some(e) = self.panels[side].current().cloned() else { return };
        self.open_entry(side, e);
    }

    fn open_entry(&mut self, side: usize, e: Entry) {
        let p = &self.panels[side];
        match p.loc.clone() {
            Loc::Zip(f, _) => {
                if e.dir {
                    self.navigate(side, Loc::Zip(f, e.path.to_string_lossy().into_owned()));
                } else {
                    self.later(Op::Open { side, entry: e });
                }
            }
            // Kutudaki klasörün içi gezilmez (içinde değişiklik yapılabilirdi).
            Loc::Trash if e.dir => self.say(vec![t!("Klasörü açmak için önce geri yükleyin.", "Restore the folder first to open it.").into()], false),
            // Seçici kip: dosya (arşiv de) kutuya verilir.
            Loc::Dir(_) | Loc::Search(..) if !e.dir && self.pick.is_some() => self.pick_paths(vec![e.path]),
            _ => {
                if e.dir {
                    self.navigate(side, Loc::Dir(e.path));
                } else {
                    match arc::kind(&e.path) {
                        Some(arc::Kind::Zip) => self.navigate(side, Loc::Zip(e.path, String::new())),
                        Some(arc::Kind::Other) => self.unpack(side, e.path),
                        None => self.later(Op::Open { side, entry: e }),
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------- seçici kip

    /// Yolları Aç/Kaydet kutusuna yazar ve onaylar; başarılıysa pencere kapanır.
    fn pick_paths(&mut self, paths: Vec<PathBuf>) {
        let Some(dlg) = self.pick else { return };
        let list: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
        if carlui_core::filedlg::deliver(HWND(dlg as _), &list) {
            info!("seçici: {} öğe kutuya verildi", list.len());
            self.pick = None;
            // Kutu kapanmazsa onu pencere hâlâ öndeyken geri göster (sonra öne getirme izni kalmaz).
            carlui_core::filedlg::finish(HWND(dlg as _), true);
            unsafe {
                let _ = PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        } else {
            self.say(vec![t!("Seçim kutuya yazılamadı; kutu kapanmış ya da yanıt vermiyor olabilir.", "Couldn't fill the dialog; it may be closed or not responding.").into()], true);
        }
    }

    /// Bulunulan klasörü kutuya verir. Klasör seçicide o klasör seçilir;
    /// Kaydet'te uygulamanın önerdiği adla oraya kaydedilir; Aç'ta kutu
    /// o klasöre gider.
    fn pick_dir(&mut self) {
        let p = &self.panels[self.side];
        let Some(d) = p.loc.dir().filter(|_| p.unpacked.is_none()).map(Path::to_path_buf) else {
            return self.say(vec![t!("Burası bir klasör değil.", "This isn't a folder.").into()], false);
        };
        if self.pick_info.kind == PickKind::Save {
            let name = self.pick.map(|h| carlui_core::filedlg::name_text(HWND(h as _))).unwrap_or_default();
            let name = Path::new(name.trim().trim_matches('"')).file_name().map(|n| n.to_owned());
            if let Some(n) = name {
                return self.pick_paths(vec![d.join(n)]);
            }
        }
        self.pick_paths(vec![d]);
    }

    /// Seç: kutunun türüne göre seçili öğeleri verir; uygun seçim yoksa
    /// imleçteki öğeyi açar (klasörse içine girer).
    fn pick_selected(&mut self) {
        let p = &self.panels[self.side];
        if matches!(p.loc, Loc::Dir(_) | Loc::Search(..)) && p.unpacked.is_none() {
            let kind = self.pick_info.kind;
            let want_dir = kind == PickKind::Folder;
            let mut v: Vec<PathBuf> = p.selected().filter(|e| e.dir == want_dir).map(|e| e.path.clone()).collect();
            // Klasör ve kayıt yeri tektir; dosya açmada çoklu seçim olabilir.
            if kind != PickKind::Open {
                v.truncate(1);
            }
            if !v.is_empty() {
                return self.pick_paths(v);
            }
            if want_dir {
                return self.pick_dir();
            }
        }
        self.open_current(self.side);
    }

    /// Seçici kipin süzgecini listelere uygular.
    fn apply_pick_rule(&mut self) {
        let rule = self.pick.map(|_| (self.pick_info.kind, self.pick_info.exts.clone(), self.pick_all));
        *PICK_RULE.lock().unwrap_or_else(|e| e.into_inner()) = rule;
        for p in &mut self.panels {
            p.refilter_keep(show_hidden());
        }
    }

    fn unpack(&mut self, side: usize, file: PathBuf) {
        if let Some(root) = arc::unpacked(&file) {
            return self.finished(Report::default(), After::Enter { side, archive: file, root });
        }
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.start(t!(format!("“{name}” açılıyor"), format!("Opening “{name}”")), move |prog| match arc::unpack(&file, prog) {
            Ok((root, rep)) => (rep, After::Enter { side, archive: file, root }),
            Err(rep) => (rep, After::Refresh),
        });
    }

    /// Dosyayı açar; arşivden gelen çalıştırılabilir dosyada önce sorar.
    fn run_open(&mut self, side: usize, e: Entry) {
        let p = &self.panels[side];
        // Komut satırından verilen arşiv: içine girilir.
        if !matches!(p.loc, Loc::Zip(..)) && arc::kind(&e.path).is_some() {
            return self.open_entry(side, e);
        }
        let from_archive = p.unpacked.is_some() || matches!(p.loc, Loc::Zip(..));
        if from_archive && arc::risky(&e.name) {
            let head = if arc::deceptive(&e.name) {
                t!(format!("DİKKAT: “{}” gerçek türünü gizliyor; bu bir program.", e.name), format!("WARNING: “{}” hides its real type; it is a program.", e.name))
            } else {
                t!(format!("“{}” arşivden gelen bir program ya da betik. Kaynağına güveniyor musunuz?", e.name), format!("“{}” is a program or script from an archive. Do you trust its source?", e.name))
            };
            let rows = vec![Row::Header(head), item(0, t!("Açma", "Don't open"), '\u{E711}'), item(1, t!("Yine de aç", "Open anyway"), '\u{E7BA}')];
            if glassmenu::run_popup(self.hwnd, rows, None, cursor()) != Some(1) {
                return;
            }
        }
        if let Loc::Zip(f, _) = &p.loc {
            let (f, inner) = (f.clone(), e.path.to_string_lossy().into_owned());
            self.start(t!(format!("“{}” açılıyor", e.name), format!("Opening “{}”", e.name)), move |prog| match arc::zip_take(&f, &inner, prog) {
                Ok(p) => (Report::default(), After::Launch(p)),
                Err(err) => {
                    let mut r = Report::default();
                    r.failed.push(err);
                    (r, After::Launch(PathBuf::new()))
                }
            });
        } else {
            fsx::open(&e.path);
        }
    }

    fn extract_here(&mut self, side: usize, file: PathBuf, other: bool) {
        let base = if other { self.panels[1 - side].writable_dir().map(Path::to_path_buf) } else { file.parent().map(Path::to_path_buf) };
        let Some(base) = base else {
            self.say(vec![t!("Hedef klasöre yazılamaz.", "Can't write to the target folder.").into()], true);
            return;
        };
        let stem = file.file_stem().map(|s| s.to_string_lossy().trim_end_matches(".tar").to_string()).unwrap_or_else(|| "arsiv".into());
        let dest = fsx::unique(&base.join(stem));
        self.start(t!("Çıkarılıyor", "Extracting").into(), move |prog| {
            let mut rep = arc::extract_all(&file, &dest, prog);
            if dest.exists() {
                rep.made = vec![dest];
            }
            (rep, After::Refresh)
        });
    }

    fn compress(&mut self, side: usize, ext: &str) {
        let p = &self.panels[side];
        let Some(dir) = p.writable_dir().map(Path::to_path_buf) else { return };
        let paths: Vec<PathBuf> = p.picked().into_iter().map(|e| e.path).collect();
        let Some(first) = paths.first() else { return };
        let stem = if paths.len() == 1 { first.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() } else { dir.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "arsiv".into()) };
        let out = fsx::unique(&dir.join(format!("{stem}.{ext}")));
        let zip = ext == "zip";
        self.start(t!("Sıkıştırılıyor", "Compressing").into(), move |prog| (if zip { arc::create_zip(&out, &paths, prog) } else { arc::create_with_tar(&out, &paths, prog) }, After::Refresh));
    }

    // ------------------------------------------------------------- menüler

    fn run_menu(&mut self, side: usize, row: Option<usize>) {
        if matches!(self.panels[side].loc, Loc::Trash) {
            return self.trash_menu(side, row);
        }
        let p = &self.panels[side];
        let ro = p.read_only();
        let zip = matches!(p.loc, Loc::Zip(..));
        let picked = p.picked();
        let other_ok = self.target_of(1 - side, None).is_some();
        let mut rows = Vec::new();
        let one = picked.first().filter(|_| row.is_some()).cloned();
        if let Some(e) = &one {
            rows.push(item(1, t!("Aç", "Open"), '\u{E8E5}'));
            let akind = if zip { None } else { arc::kind(&e.path) };
            if akind.is_some() {
                rows.push(item(2, t!("Buraya çıkar", "Extract here"), '\u{E7B8}'));
                if self.panels[1 - side].writable_dir().is_some() {
                    rows.push(item(3, t!("Karşı panele çıkar", "Extract to other panel"), '\u{E7B8}'));
                }
            }
            rows.push(Row::Sep);
            if other_ok && !matches!(p.loc, Loc::Drives) {
                rows.push(item(4, t!("Karşı panele kopyala   F5", "Copy to other panel   F5"), '\u{E8C8}'));
                if !ro && !zip {
                    rows.push(item(5, t!("Karşı panele taşı   F6", "Move to other panel   F6"), '\u{E8DE}'));
                }
            }
            if !ro && !zip {
                rows.push(item(6, t!("Zip olarak sıkıştır", "Compress to zip"), '\u{E7B8}'));
                rows.push(item(7, t!("7z olarak sıkıştır", "Compress to 7z"), '\u{E7B8}'));
                rows.push(item(8, t!("Yeniden adlandır   F2", "Rename   F2"), '\u{E8AC}'));
            }
            if !zip {
                rows.push(item(9, t!("Yolu kopyala", "Copy path"), '\u{E71B}'));
                rows.push(item(10, t!("Gezgin'de göster", "Show in Explorer"), '\u{EC50}'));
                if e.dir && p.unpacked.is_none() && !matches!(p.loc, Loc::Drives) {
                    if self.pinned(&e.path) {
                        rows.push(item(14, t!("Hızlı erişimden kaldır", "Unpin from Quick access"), '\u{E77A}'));
                    } else {
                        rows.push(item(13, t!("Hızlı erişime sabitle", "Pin to Quick access"), '\u{E718}'));
                    }
                }
                if e.dir {
                    rows.push(item(15, if self.split { t!("Karşı panelde aç", "Open in other panel") } else { t!("Yan yana aç   Alt+sürükle", "Open side by side   Alt+drag") }, '\u{E8A0}'));
                }
            }
            if !ro && !zip {
                rows.push(Row::Sep);
                rows.push(item(11, t!("Sil   Del", "Delete   Del"), '\u{E74D}'));
            }
            if !zip {
                rows.push(item(12, t!("Özellikler", "Properties"), '\u{E946}'));
            }
        } else {
            if p.writable_dir().is_some() {
                rows.push(item(20, t!("Yeni klasör   F7", "New folder   F7"), '\u{E8F4}'));
            }
            if self.clip.is_some() && self.target_of(side, None).is_some() {
                rows.push(item(23, t!("Yapıştır   Ctrl+V", "Paste   Ctrl+V"), '\u{E77F}'));
            }
            rows.push(item(21, t!("Yenile   Ctrl+R", "Refresh   Ctrl+R"), '\u{E72C}'));
            if p.loc.dir().is_some() {
                rows.push(item(22, t!("Gezgin'de aç", "Open in Explorer"), '\u{EC50}'));
                if p.unpacked.is_none() {
                    let here = p.loc.dir().is_some_and(|d| self.pinned(d));
                    rows.push(if here { item(25, t!("Bu klasörü hızlı erişimden kaldır", "Unpin this folder"), '\u{E77A}') } else { item(24, t!("Bu klasörü hızlı erişime sabitle", "Pin this folder to Quick access"), '\u{E718}') });
                }
                rows.push(item(9, t!("Yolu kopyala", "Copy path"), '\u{E71B}'));
            }
        }
        while matches!(rows.last(), Some(Row::Sep)) {
            rows.pop();
        }
        let Some(id) = glassmenu::run_popup(self.hwnd, rows, None, cursor()) else { return };
        let path_of = |e: &Entry| e.path.clone();
        match id {
            1 => {
                if let Some(e) = one {
                    self.open_entry(side, e);
                }
            }
            2 | 3 => {
                if let Some(e) = one {
                    self.extract_here(side, e.path, id == 3);
                }
            }
            4 | 5 => {
                self.side = side;
                self.transfer_to_other(id == 5);
            }
            6 => self.compress(side, "zip"),
            7 => self.compress(side, "7z"),
            8 => self.rename(),
            9 => {
                let text = if one.is_some() { picked.iter().map(path_of).map(|p| p.display().to_string()).collect::<Vec<_>>().join("\r\n") } else { self.panels[side].loc.dir().map(|d| d.display().to_string()).unwrap_or_default() };
                carlui_ui::textarea::set_clipboard(&text);
            }
            10 => {
                if let Some(e) = one {
                    fsx::reveal(&e.path);
                }
            }
            11 => self.delete(view::shift()),
            12 => {
                if let Some(e) = one {
                    fsx::properties(&e.path);
                }
            }
            20 => self.new_dir(),
            21 => self.refresh(side),
            13 | 14 => {
                if let Some(e) = one {
                    self.pin(e.path, id == 13);
                }
            }
            15 => {
                if let Some(e) = one {
                    let loc = match &self.panels[side].loc {
                        Loc::Zip(f, _) => Loc::Zip(f.clone(), e.path.to_string_lossy().into_owned()),
                        _ => Loc::Dir(e.path),
                    };
                    self.open_beside(side, loc);
                }
            }
            24 | 25 => {
                if let Some(d) = self.panels[side].loc.dir().map(Path::to_path_buf) {
                    self.pin(d, id == 24);
                }
            }
            22 => {
                if let Some(d) = self.panels[side].loc.dir() {
                    fsx::explore(d);
                }
            }
            23 => self.paste(),
            _ => {}
        }
    }

    // --------------------------------------------------------- pencereler

    fn rename(&mut self) {
        let p = &self.panels[self.side];
        if p.read_only() && !matches!(p.loc, Loc::Search(..)) || matches!(p.loc, Loc::Zip(..)) {
            return;
        }
        let Some(e) = p.current().cloned() else { return };
        self.modal = Some(Modal { kind: ModalKind::Rename, side: self.side, field: Field::rename(&e.name, e.dir), old: Some(e.path), error: None });
        self.focus = Focus::Modal;
    }

    fn new_dir(&mut self) {
        if self.panels[self.side].writable_dir().is_none() {
            return;
        }
        self.modal = Some(Modal { kind: ModalKind::NewDir, side: self.side, field: Field::default(), old: None, error: None });
        self.focus = Focus::Modal;
    }

    fn modal_ok(&mut self) {
        let Some(m) = self.modal.as_ref() else { return };
        let (kind, side, old) = (m.kind, m.side, m.old.clone());
        let mut name = m.field.text.trim().to_string();
        // Boş bırakılan yeni klasör: "Yeni klasör", varsa "Yeni klasör (2)".
        if kind == ModalKind::NewDir && name.is_empty() {
            if let Some(d) = self.panels[side].writable_dir() {
                name = fsx::unique(&d.join(t!("Yeni klasör", "New folder"))).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            }
        }
        let res = if fsx::bad_name(&name) || !arc::safe(&name) {
            Err(t!("Bu ad kullanılamaz.", "This name can't be used.").to_string())
        } else {
            match kind {
                ModalKind::Rename => match old.clone() {
                    None => return,
                    Some(old) => {
                        let new = old.with_file_name(&name);
                        if new == old {
                            Ok(old)
                        } else if new.exists() && !new.to_string_lossy().eq_ignore_ascii_case(&old.to_string_lossy()) {
                            Err(t!("Bu adda bir öğe zaten var.", "An item with this name already exists.").to_string())
                        } else {
                            std::fs::rename(&old, &new).map(|_| new).map_err(|e| e.to_string())
                        }
                    }
                },
                ModalKind::NewDir => {
                    let Some(d) = self.panels[side].writable_dir() else { return };
                    let new = d.join(&name);
                    if new.exists() {
                        Err(t!("Bu adda bir öğe zaten var.", "An item with this name already exists.").to_string())
                    } else {
                        std::fs::create_dir(&new).map(|_| new).map_err(|e| e.to_string())
                    }
                }
            }
        };
        match res {
            Ok(p) => {
                self.modal = None;
                self.focus = Focus::Panel;
                for s in 0..2 {
                    if self.panels[s].loc.dir() == p.parent() {
                        self.panels[s].keep = vec![name.clone()];
                        self.load(s);
                    }
                }
                // Arama sonucundaki öğe yerinde güncellenir.
                if let (Loc::Search(..), Some(old)) = (&self.panels[side].loc, old) {
                    let hidden = show_hidden();
                    let panel = &mut self.panels[side];
                    if let Some(e) = panel.all.iter_mut().find(|e| e.path == old) {
                        e.path = p;
                        e.name = name;
                    }
                    panel.refilter_keep(hidden);
                }
            }
            Err(e) => {
                if let Some(m) = self.modal.as_mut() {
                    m.error = Some(e);
                }
            }
        }
    }

    fn refresh(&mut self, side: usize) {
        self.panels[side].zip = None;
        self.load(side);
    }

    fn copy_clip(&mut self, cut: bool) {
        let p = &self.panels[self.side];
        let items = p.picked();
        if items.is_empty() || matches!(p.loc, Loc::Drives | Loc::Trash) {
            return;
        }
        let n = items.len();
        self.clip = Some(Clip { items, src: p.loc.clone(), ro: p.unpacked.is_some(), cut });
        self.say(vec![if cut { t!(format!("{n} öğe kesildi; yapıştırmak için Ctrl+V"), format!("{n} items cut; Ctrl+V to paste")) } else { t!(format!("{n} öğe kopyalandı; yapıştırmak için Ctrl+V"), format!("{n} items copied; Ctrl+V to paste")) }], false);
    }

    fn paste(&mut self) {
        let Some(to) = self.target_of(self.side, None) else { return };
        let Some(c) = self.clip.take() else { return };
        let (items, src, ro, cut) = (c.items.clone(), c.src.clone(), c.ro, c.cut);
        if !cut {
            self.clip = Some(c);
        }
        self.later(Op::Transfer { items, src, ro, to, mv: cut });
    }

    fn run_search(&mut self) {
        let q = self.search.text.trim().to_string();
        if q.is_empty() {
            return;
        }
        // Yol yazıldıysa oraya git.
        let as_path = PathBuf::from(q.trim_matches('"'));
        if as_path.is_absolute() && as_path.exists() {
            let loc = if as_path.is_dir() { Loc::Dir(as_path) } else { Loc::Dir(as_path.parent().map(Path::to_path_buf).unwrap_or(as_path)) };
            self.navigate(self.side, loc);
            self.search.text.clear();
            self.focus = Focus::Panel;
            return;
        }
        let side = self.side;
        let here = self.panels[side].loc.dir().map(Path::to_path_buf).filter(|_| self.panels[side].unpacked.is_none());
        let (roots, place) = match (self.scope, here) {
            (0, Some(d)) => {
                let name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| d.display().to_string());
                (vec![d], name)
            }
            _ => (search::everywhere(), t!("her yerde", "everywhere").to_string()),
        };
        self.roots[side] = roots;
        self.navigate(side, Loc::Search(q, place));
        self.focus = Focus::Panel;
    }

    fn panel_at(&self, at: (f32, f32)) -> Option<usize> {
        (0..1 + self.split as usize).find(|&s| self.geo[s].card.contains(at))
    }

    fn row_at(&self, side: usize, at: (f32, f32)) -> Option<usize> {
        let g = self.geo[side];
        if !g.list.contains(at) || g.row_h <= 0.0 {
            return None;
        }
        let pos = self.panels[side].scroll + ((at.1 - g.list.y) / g.row_h) as usize;
        (pos < self.panels[side].view.len()).then_some(pos)
    }

    /// Sürükleme şu an bırakılsa nereye gider (çizim de kullanır).
    pub fn drop_target(&self) -> Option<(usize, Option<usize>)> {
        if let Some(h) = &self.ext_hl {
            return match h {
                Hl::Panel(s, r) => Some((*s, *r)),
                Hl::Side(_) => None,
            };
        }
        let d = self.drag.as_ref().filter(|d| d.moved)?;
        let side = self.panel_at(self.drag_at)?;
        let row = self.row_at(side, self.drag_at).filter(|&r| {
            let p = &self.panels[side];
            let i = p.view[r];
            p.all[i].dir && !(side == d.side && p.is_selected(i))
        });
        if side == d.side && row.is_none() {
            return None;
        }
        self.target_of(side, row).map(|_| (side, row))
    }

    /// Dışarıdan sürüklenenler `at`'ta bırakılsa: vurgulanacak yer ve hedef.
    /// Sol menüde klasör; panelde imlecin altındaki klasör satırı, yoksa
    /// panelin kendisi. Zaten orada duranlar ya da klasörü kendi içine
    /// bırakmak hedef sayılmaz.
    fn ext_pick(&self, paths: &[PathBuf], at: (f32, f32)) -> Option<(Hl, Target)> {
        let here = |d: &Path| paths.iter().all(|p| p.parent().is_some_and(|q| fsx::same(q, d)));
        let inside = |d: &Path| paths.iter().any(|p| fsx::same(p, d) || fsx::inside(d, p));
        if self.side_rect.contains(at) {
            let (_, dir) = self.side_hits.iter().find(|(r, _)| r.contains(at))?;
            return (!here(dir) && !inside(dir)).then(|| (Hl::Side(dir.clone()), Target::Dir(dir.clone())));
        }
        let side = self.panel_at(at)?;
        let p = &self.panels[side];
        let row = self.row_at(side, at).filter(|&r| {
            let e = &p.all[p.view[r]];
            e.dir && !inside(&e.path)
        });
        let to = self.target_of(side, row)?;
        if let Target::Dir(d) = &to {
            if here(d) || inside(d) {
                return None;
            }
        }
        Some((Hl::Panel(side, row), to))
    }

    pub fn dragging(&self) -> Option<usize> {
        self.drag.as_ref().filter(|d| d.moved).map(|_| self.panels[self.drag.as_ref().unwrap().side].picked().len())
    }

    /// Sürükleme şu an sol menüdeki bir klasörün (Masaüstü, İndirilenler,
    /// sabitlenen, sürücü) üstünde bırakılsa gideceği yer.
    pub fn side_target(&self) -> Option<PathBuf> {
        if let Some(h) = &self.ext_hl {
            return match h {
                Hl::Side(d) => Some(d.clone()),
                Hl::Panel(..) => None,
            };
        }
        let d = self.drag.as_ref().filter(|d| d.moved)?;
        if !self.side_rect.contains(self.drag_at) {
            return None;
        }
        let (_, dir) = self.side_hits.iter().find(|(r, _)| r.contains(self.drag_at))?;
        let src = &self.panels[d.side];
        // Zaten orada duranlar ya da klasörü kendi içine bırakmak: yok sayılır.
        if src.unpacked.is_none() && src.loc.dir().is_some_and(|s| fsx::same(s, dir)) {
            return None;
        }
        if !matches!(src.loc, Loc::Zip(..)) && src.selected().any(|e| fsx::same(&e.path, dir) || (e.dir && dir.starts_with(&e.path))) {
            return None;
        }
        Some(dir.clone())
    }

    /// Seçilenleri pencerenin dışına (masaüstü, Gezgin, başka uygulama)
    /// Windows'un kendi sürükle-bırakıyla taşır. Gezgin gibi: aynı sürücüde
    /// taşır, başka sürücüye kopyalar; Ctrl kopyalar, Shift taşır.
    fn drag_out(&mut self, hwnd: HWND) {
        let Some(d) = self.drag.as_ref() else { return };
        let src = &self.panels[d.side];
        if matches!(src.loc, Loc::Drives | Loc::Trash) {
            return;
        }
        let mut ro = src.read_only() && !matches!(src.loc, Loc::Search(..));
        let mut paths: Vec<PathBuf> = src.selected().map(|e| e.path.clone()).collect();
        // Zip içindekiler diskte yok: önce arka planda geçici klasöre çıkarılır,
        // bitince (`After::Staged`) sürükleme buradan sürer.
        if let Loc::Zip(f, base) = &src.loc {
            let picks: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
            let stamp = dir_stamp(f);
            match self.staged.as_ref().filter(|s| s.zip == *f && s.stamp == stamp && s.picks == picks && s.made.iter().all(|m| m.exists())) {
                Some(s) => paths = s.made.clone(),
                None => {
                    // Fare her kıpırdadığında buraya gelinir; iş bir kez başlar.
                    if self.job.is_none() && !picks.is_empty() {
                        let (zip, base) = (f.clone(), base.clone());
                        self.drop_desktop = false;
                        self.start(t!("Çıkarılıyor", "Extracting").into(), move |prog| {
                            let rep = arc::zip_extract(&zip, &picks, &base, &arc::drag_stage(), Clash::Overwrite, prog);
                            let made = rep.made.clone();
                            (rep, After::Staged(Staged { zip, stamp, picks, made }))
                        });
                    }
                    return;
                }
            }
            ro = true;
        }
        self.drag = None;
        if paths.is_empty() {
            return;
        }
        unsafe {
            let _ = ReleaseCapture();
            let pidls: Vec<*mut ITEMIDLIST> = paths.iter().map(|p| ILCreateFromPathW(&HSTRING::from(p.as_os_str()))).filter(|p| !p.is_null()).collect();
            let list: Vec<*const ITEMIDLIST> = pidls.iter().map(|&p| p as *const _).collect();
            let res = SHCreateShellItemArrayFromIDLists(&list).and_then(|arr| arr.BindToHandler::<_, IDataObject>(None, &BHID_DataObject)).and_then(|data| {
                let allow = if ro { DROPEFFECT_COPY } else { DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK };
                SHDoDragDrop(hwnd, &data, None::<&IDropSource>, allow)
            });
            for p in pidls {
                ILFree(Some(p));
            }
            if let Err(e) = res {
                warn!("files: dışarı sürükleme: {e}");
            }
        }
        // Taşındıysa kaynakta artık yok; panelleri tazele.
        for side in 0..1 + self.split as usize {
            if matches!(self.panels[side].loc, Loc::Dir(_) | Loc::Search(..)) {
                self.refresh(side);
            }
        }
    }

    fn outside(&self, at: (f32, f32)) -> bool {
        at.0 < 0.0 || at.1 < 0.0 || at.0 >= self.win_w || at.1 >= self.win_h
    }

    /// Alt ile sürüklenen klasör: yan panelde açılacak yer.
    pub fn drag_folder(&self) -> Option<Loc> {
        let d = self.drag.as_ref().filter(|d| d.moved)?;
        let p = &self.panels[d.side];
        let under = p.view.get(d.pos).map(|&i| &p.all[i]).filter(|e| e.dir);
        let e = under.cloned().or_else(|| p.picked().into_iter().find(|e| e.dir))?;
        Some(match &p.loc {
            Loc::Zip(f, _) => Loc::Zip(f.clone(), e.path.to_string_lossy().into_owned()),
            _ => Loc::Dir(e.path),
        })
    }

    fn set_split(&mut self, on: bool) {
        if on == self.split {
            return;
        }
        if !on && self.side == 1 {
            // Kapanırken etkin panel tek panel olarak kalsın.
            self.swap();
        }
        self.split = on;
        if !on {
            self.side = 0;
            self.geo[1] = Geo::default();
        }
        self.save();
    }

    /// Klasörü karşı panelde açar (gerekirse bölerek).
    fn open_beside(&mut self, side: usize, loc: Loc) {
        self.set_split(true);
        let other = 1 - side;
        self.navigate(other, loc);
        self.side = other;
        self.focus = Focus::Panel;
    }

    /// Alt ile dışarıdan bırakılanlar yan yana açılır: klasör içine girilir,
    /// arşiv (zip, rar, 7z…) açılır, dosyanın klasörü açılır. İki öğe
    /// bırakılırsa biri sola, biri sağa; tek öğe imlecin altındaki panele
    /// (tek paneldeyken yeni açılan sağ panele).
    fn open_dropped_beside(&mut self, paths: Vec<PathBuf>, at: (f32, f32)) {
        let was_split = self.split;
        self.set_split(true);
        let sides: Vec<usize> = if paths.len() >= 2 {
            vec![0, 1]
        } else if !was_split {
            vec![1]
        } else {
            vec![match self.ext_pick(&paths, at) {
                Some((Hl::Panel(s, _), _)) => s,
                _ => self.side,
            }]
        };
        for (&side, p) in sides.iter().zip(paths) {
            if p.is_dir() {
                self.navigate(side, Loc::Dir(p));
            } else {
                match arc::kind(&p) {
                    Some(arc::Kind::Zip) => self.navigate(side, Loc::Zip(p, String::new())),
                    Some(arc::Kind::Other) => self.unpack(side, p),
                    None => match p.parent() {
                        Some(d) => self.navigate(side, Loc::Dir(d.to_path_buf())),
                        None => continue,
                    },
                }
            }
            self.side = side;
        }
        self.focus = Focus::Panel;
    }

    pub fn pinned(&self, p: &Path) -> bool {
        self.pins.iter().any(|q| fsx::same(q, p))
    }

    /// Sabitle / kaldır: sol menü hemen değişir, dock'un Hızlı Erişim'i de
    /// (kısayol eklenir ya da silinir) arkada güncellenir.
    fn pin(&mut self, p: PathBuf, on: bool) {
        self.pins.retain(|q| !fsx::same(q, &p));
        if on {
            self.pins.push(p.clone());
        }
        self.save();
        work(&self.mail, move |m| {
            use carlui_core::quick_access as qa;
            if on {
                if !qa::contains(&p) {
                    qa::add(&p.display().to_string());
                }
            } else {
                qa::remove(&p);
            }
            m.send(Msg::Pins(qa::folders()));
        });
    }

    /// Dock'ta eklenen / çıkarılan klasörler sol menüye de yansısın.
    fn scan_pins(&mut self) {
        // İlk kez: eski (yalnızca Dosyalar'da duran) sabitlemeler Hızlı Erişim'e taşınır.
        let old = if self.pins_linked { Vec::new() } else { self.pins.clone() };
        if !self.pins_linked {
            self.pins_linked = true;
            self.save();
        }
        work(&self.mail, move |m| {
            use carlui_core::quick_access as qa;
            for p in old.iter().filter(|p| p.is_dir()) {
                if !qa::contains(p) {
                    qa::add(&p.display().to_string());
                }
            }
            m.send(Msg::Pins(qa::folders()));
        });
    }

    fn scan_drives(&self) {
        work(&self.mail, |m| m.send(Msg::Drives(fsx::drives())));
    }

    // ------------------------------------------------------------ adres

    /// Bir yerin kopyalanabilir / yazılabilir yolu (Bu bilgisayar, arama ve
    /// çöp kutusunun yolu yok).
    fn loc_path(&self, side: usize, loc: &Loc) -> Option<PathBuf> {
        match loc {
            Loc::Dir(d) => {
                // Açılmış arşivin geçici klasörü yerine arşivin kendi yolu.
                if let Some(u) = self.panels[side].unpacked.as_ref() {
                    if let Ok(rel) = d.strip_prefix(&u.root) {
                        return Some(u.archive.join(rel));
                    }
                }
                Some(d.clone())
            }
            Loc::Zip(f, inner) => Some(if inner.is_empty() { f.clone() } else { f.join(inner.replace('/', "\\")) }),
            _ => None,
        }
    }

    fn copy_text(&mut self, text: String) {
        carlui_ui::textarea::set_clipboard(&text);
        self.say(vec![t!("Kopyalandı", "Copied").into(), text], false);
    }

    /// Adres çubuğunu yazı kipine alır; yol tümüyle seçili gelir.
    fn edit_address(&mut self, side: usize) {
        self.side = side;
        let loc = self.panels[side].loc.clone();
        let text = self.loc_path(side, &loc).map(|p| p.display().to_string()).unwrap_or_default();
        let mut field = Field::new(&text);
        field.key(0x41, true);
        self.addr = Some(Addr { field, side, sugg: Vec::new(), pick: None, bad: false });
        self.focus = Focus::Address;
    }

    /// Yazılanın son parçasıyla başlayan alt klasörleri bulur.
    fn suggest(&mut self) {
        let Some(a) = self.addr.as_mut() else { return };
        a.bad = false;
        a.pick = None;
        a.sugg.clear();
        let full = expand(&a.field.text);
        let s = full.to_string_lossy().into_owned();
        let Some(cut) = s.rfind('\\') else { return };
        let (dir, prefix) = (PathBuf::from(&s[..=cut]), s[cut + 1..].to_lowercase());
        let Ok(rd) = std::fs::read_dir(&dir) else { return };
        let hidden = show_hidden();
        let mut v: Vec<PathBuf> = rd
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter(|e| {
                let n = e.file_name().to_string_lossy().to_lowercase();
                n.starts_with(&prefix) && (hidden || !prefix.is_empty() || !n.starts_with('.')) && n != prefix
            })
            .map(|e| e.path())
            .collect();
        v.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
        v.truncate(8);
        a.sugg = v;
    }

    /// Öneriyi kutuya yazar (Tab): sonuna `\` eklenir, alt klasörleri gelir.
    fn complete(&mut self) {
        let Some(a) = self.addr.as_mut() else { return };
        let Some(p) = a.sugg.get(a.pick.unwrap_or(0)) else { return };
        a.field.text = format!("{}\\", p.display());
        self.suggest();
    }

    /// Enter: yazılan yere (ya da seçili öneriye) git.
    fn address_go(&mut self) {
        let Some(a) = self.addr.as_ref() else { return };
        let side = a.side;
        let raw = a.field.text.trim().to_string();
        let target = match a.pick.and_then(|i| a.sugg.get(i)) {
            Some(p) => p.clone(),
            None => expand(&raw),
        };
        let lower = raw.to_lowercase();
        let loc = if raw.is_empty() || lower == "this pc" || lower == "bu bilgisayar" {
            Some((Loc::Drives, None))
        } else if target.is_dir() {
            Some((Loc::Dir(target), None))
        } else if target.is_file() {
            // Dosya yazıldıysa bulunduğu klasör açılır, dosya seçili gelir.
            let name = target.file_name().map(|n| n.to_string_lossy().into_owned());
            target.parent().map(|d| (Loc::Dir(d.to_path_buf()), name))
        } else {
            None
        };
        let Some((loc, keep)) = loc else {
            if let Some(a) = self.addr.as_mut() {
                a.bad = true;
            }
            self.say(vec![t!(format!("“{raw}” bulunamadı."), format!("Can't find “{raw}”."))], true);
            return;
        };
        self.addr = None;
        self.focus = Focus::Panel;
        self.side = side;
        self.navigate(side, loc);
        if let Some(k) = keep {
            self.panels[side].keep = vec![k];
        }
    }

    /// Adres çubuğunda sağ tık; `crumb` = üstüne tıklanan yol parçası.
    fn address_menu(&mut self, side: usize, crumb: Option<Loc>) {
        self.side = side;
        let here = self.panels[side].loc.clone();
        let cur = self.loc_path(side, &here);
        let part = crumb.as_ref().and_then(|l| self.loc_path(side, l)).filter(|p| cur.as_ref().is_none_or(|c| !fsx::same(c, p)));
        let mut rows = Vec::new();
        if cur.is_some() {
            rows.push(item(1, t!("Adresi kopyala", "Copy address"), '\u{E8C8}'));
            rows.push(item(2, t!("Adresi metin olarak kopyala (tırnaklı)", "Copy address as text (quoted)"), '\u{E8C8}'));
        }
        if let Some(p) = &part {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string());
            rows.push(item(3, &t!(format!("“{name}” konumunu kopyala"), format!("Copy “{name}” location")), '\u{E8C8}'));
        }
        rows.push(Row::Sep);
        rows.push(item(4, t!("Adresi düzenle   Ctrl+L", "Edit address   Ctrl+L"), '\u{E70F}'));
        let open = part.clone().or(cur.clone()).filter(|p| p.is_dir());
        if open.is_some() {
            rows.push(item(5, t!("Gezgin'de aç", "Open in Explorer"), '\u{EC50}'));
        }
        let Some(id) = glassmenu::run_popup(self.hwnd, rows, None, cursor()) else { return };
        match id {
            1 => self.copy_text(cur.map(|p| p.display().to_string()).unwrap_or_default()),
            2 => self.copy_text(cur.map(|p| format!("\"{}\"", p.display())).unwrap_or_default()),
            3 => self.copy_text(part.map(|p| p.display().to_string()).unwrap_or_default()),
            4 => self.edit_address(side),
            5 => {
                if let Some(d) = open {
                    fsx::explore(&d);
                }
            }
            _ => {}
        }
    }

    /// Sol menüde sağ tık.
    fn nav_menu(&mut self, loc: Loc) {
        let dir = loc.dir().map(Path::to_path_buf);
        let mut rows = vec![item(1, t!("Aç", "Open"), '\u{E8E5}')];
        if self.split {
            rows.push(item(2, t!("Karşı panelde aç", "Open in other panel"), '\u{E8A0}'));
        } else {
            rows.push(item(2, t!("Yan yana aç", "Open side by side"), '\u{E8A0}'));
        }
        if let Some(d) = &dir {
            rows.push(Row::Sep);
            if self.pinned(d) {
                rows.push(item(3, t!("Hızlı erişimden kaldır", "Unpin from Quick access"), '\u{E77A}'));
            } else {
                rows.push(item(4, t!("Hızlı erişime sabitle", "Pin to Quick access"), '\u{E718}'));
            }
            rows.push(item(5, t!("Gezgin'de aç", "Open in Explorer"), '\u{EC50}'));
        }
        let Some(id) = glassmenu::run_popup(self.hwnd, rows, None, cursor()) else { return };
        match id {
            1 => self.click(A::Nav(loc), &mut Ctx { hwnd: self.hwnd, close: false }),
            2 => {
                let s = self.side;
                self.open_beside(s, loc);
            }
            3 | 4 => {
                if let Some(d) = dir {
                    self.pin(d, id == 4);
                }
            }
            5 => {
                if let Some(d) = dir {
                    fsx::explore(&d);
                }
            }
            _ => {}
        }
    }

    fn swap(&mut self) {
        self.panels.swap(0, 1);
        self.roots.swap(0, 1);
        self.stops.swap(0, 1);
        for s in 0..2 {
            // Bekleyen yanıtlar yanlış panele düşmesin.
            if self.panels[s].loading {
                self.load(s);
            }
        }
        self.side = 1 - self.side;
    }

    fn save(&self) {
        let path = |s: usize| match &self.panels[s].loc {
            Loc::Dir(d) if self.panels[s].unpacked.is_none() => Some(d.clone()),
            Loc::Zip(f, _) => f.parent().map(Path::to_path_buf),
            _ => None,
        };
        let s = Saved { left: path(0), right: path(1), hidden: show_hidden(), sort: [self.panels[0].sort, self.panels[1].sort], split: self.split, pins: self.pins.clone(), preview: self.preview, side_w: Some(self.side_w), pins_linked: self.pins_linked };
        if let Ok(j) = serde_json::to_string_pretty(&s) {
            let _ = std::fs::write(saved_file(), j);
        }
    }

    /// Klasör dışarıdan değiştiyse (yerel diskte) yeniden okunur.
    fn watch(&mut self) {
        if self.job.is_some() || self.drag.is_some() {
            return;
        }
        for side in 0..2 {
            let p = &self.panels[side];
            if p.loading || p.unpacked.is_some() {
                continue;
            }
            if let Some(d) = p.loc.dir() {
                if fixed(d) {
                    let s = dir_stamp(d);
                    if s != 0 && s != p.stamp {
                        self.load(side);
                    }
                }
            }
        }
    }
}

impl Ui {
    /// Başlığı seçili öğeye ya da bulunulan klasöre uydurur (yalnız değişince).
    fn sync_caption(&mut self) {
        let t = self.panels[self.side].caption();
        if t != self.shown && !self.hwnd.is_invalid() {
            unsafe {
                let _ = SetWindowTextW(self.hwnd, &HSTRING::from(t.as_str()));
            }
            self.shown = t;
        }
    }
}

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
    fn panel_key(&mut self, vk: u16) -> bool {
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

pub fn run(args: Vec<PathBuf>, pick: Option<isize>) -> Result<()> {
    let saved: Saved = std::fs::read(saved_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    HIDDEN.store(saved.hidden, Ordering::Relaxed);
    let start = |arg: Option<&PathBuf>, last: Option<PathBuf>, fallback: PathBuf| -> Loc {
        let pick = arg.cloned().or(last).filter(|p| p.is_dir()).unwrap_or(fallback);
        Loc::Dir(pick)
    };
    let places = fsx::places();
    let downloads = places.get(1).map(|p| p.2.clone()).unwrap_or_else(fsx::home);
    // "shell:RecycleBinFolder" ya da kutunun CLSID'i: soldaki panel kutuya açılır.
    let trash = args.first().is_some_and(|a| {
        let s = a.to_string_lossy().to_ascii_lowercase();
        s == "shell:recyclebinfolder" || s.contains("645ff040-5081-101b-9f08-00aa002f954e")
    });
    // Seçici kip: kutunun türü, süzgeci ve gösterdiği klasör (oradan başlanır).
    let pick_info = pick.map(|d| carlui_core::filedlg::info(HWND(d as _))).unwrap_or_default();
    if pick.is_some() {
        info!("seçici: {:?}, süzgeç “{}” {:?}, klasör {:?}", pick_info.kind, pick_info.filter, pick_info.exts, pick_info.dir);
        *PICK_RULE.lock().unwrap_or_else(|e| e.into_inner()) = Some((pick_info.kind, pick_info.exts.clone(), false));
    }
    let first = pick_info.dir.clone().or_else(|| args.first().cloned());
    let mut left = Panel::new(if trash { Loc::Trash } else { start(first.as_ref(), saved.left, fsx::home()) });
    let mut right = Panel::new(start(args.get(1), saved.right, downloads));
    left.sort = saved.sort[0];
    right.sort = saved.sort[1];
    // Tek argüman bir arşiv dosyasıysa: soldaki panel onun içine açılır.
    let archive = args.first().filter(|p| p.is_file()).cloned();
    if let Some(a) = &archive {
        if let Some(d) = a.parent() {
            left = Panel::new(Loc::Dir(d.to_path_buf()));
            left.keep = vec![a.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()];
        }
    }
    let ui = Ui {
        panels: [left, right],
        side: 0,
        split: saved.split || args.len() >= 2,
        preview: saved.preview,
        pins: saved.pins.clone(),
        pins_linked: saved.pins_linked,
        drives: Vec::new(),
        side_rect: R::default(),
        side_hits: Vec::new(),
        win_h: 0.0,
        side_scroll: 0.0,
        side_w: saved.side_w.unwrap_or(draw::SIDE_W),
        side_drag: None,
        win_w: 1240.0,
        focus: Focus::Panel,
        search: Field::default(),
        scope: 0,
        roots: [Vec::new(), Vec::new()],
        stops: [Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false))],
        job: None,
        pending: None,
        modal: None,
        toast: None,
        drag: None,
        staged: None,
        drop_desktop: false,
        band: None,
        ext_hl: None,
        drag_at: (0.0, 0.0),
        last_click: None,
        geo: [Geo::default(); 2],
        places,
        known: Vec::new(),
        clip: None,
        mail: Mail { queue: Arc::new(Mutex::new(Vec::new())), hwnd: 0 },
        icons: Icons::new()?,
        hover_thumb: None,
        hover_since: None,
        pick,
        pick_info,
        pick_all: false,
        shown: String::new(),
        hwnd: HWND::default(),
        ticks: 0,
        addr: None,
        addr_rect: R::default(),
    };
    let mut ui = ui;
    if let Some(a) = archive {
        ui.pending = Some(Op::Open { side: 0, entry: Entry { name: a.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), path: a, ..Default::default() } });
    }
    // Seçici, kutunun bulunduğu yerin ortasında açılır.
    let at = pick.and_then(|d| unsafe {
        let d = HWND(d as _);
        let mut r = RECT::default();
        GetWindowRect(d, &mut r).ok()?;
        let k = GetDpiForWindow(d).max(96) as f32 / 96.0;
        Some(((r.left + r.right) / 2 - (620.0 * k) as i32, (r.top + r.bottom) / 2 - (380.0 * k) as i32))
    });
    let ui = view::run(ui, Opts { title: t!("Carl Dosyalar", "Carl Files").into(), w: 1240.0, h: 760.0, resizable: true, timer_ms: 500, class: "CarlFiles.Window", at, ..Default::default() })?;
    if let Some(d) = pick {
        carlui_core::filedlg::finish(HWND(d as _), ui.pick.is_none());
    }
    for s in &ui.stops {
        s.store(true, Ordering::Relaxed);
    }
    Ok(())
}
