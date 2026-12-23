//! Pencere: iki panel, üstte arama, altta işlev tuşları ya da ilerleme.
//! Disk okuması, arama, kopyalama ve arşiv işleri arka planda yürür;
//! sonuçlar kuyruğa düşer ve `WM_APP_TICK` ile pencereye bildirilir.
//! Aynı anda tek aktarım işi çalışır (ilerleme çubuğu ve İptal onundur).
//!
//! Dosyalar:
//! - `nav`: Panelde gezinme: klasör yükleme, ileri/geri/yukarı ve arka plandan gelen sonuçların panele işlenmesi
//! - `jobs`: Arka plan dosya işleri: kopyalama, taşıma, silme ve çöp kutusu
//! - `open`: Öğe açma, dosya seçici kipi ve arşiv çıkarma / oluşturma
//! - `edits`: Zip içinden açılan dosyalar: kaydedilince arşive geri yazma
//! - `menus`: Sağ tık menüleri: öğe, adres çubuğu ve kenar çubuğu
//! - `modal`: Ad değiştirme / yeni klasör pencereleri, pano (kes, kopyala, yapıştır) ve arama
//! - `drag`: Sürükle-bırak: imlecin altındaki hedef, dışarı sürükleme ve yan panelde açma
//! - `pins`: Kenar çubuğu: sabitlenen klasörler ve sürücüler
//! - `address`: Adres çubuğu: düzenleme, öneriler ve yazılan yola gitme
//! - `view_impl`: Pencere olayları (`View`): tıklama, sürükleme, klavye, zamanlayıcı ve bırakma

mod draw;
mod icons;
pub use icons::is_image;
mod panel;
mod address;
mod drag;
mod edits;
mod jobs;
mod menus;
mod modal;
mod nav;
mod open;
mod pins;
mod tree;
mod view_impl;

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
    /// Zip'ten çıkarılan tek dosyayı aç ve değişirse arşive yaz.
    Launch { zip: PathBuf, inner: String, temp: PathBuf, notepad: bool },
    /// Değişen dosya arşive yazıldı (`stamp`: yazılan hâli).
    Saved { temp: PathBuf, stamp: edits::Stamp },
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
    /// Sol menüde açık klasörün yolu ve alt klasörleri.
    side_tree: tree::Tree,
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
    /// Zip içinden açılmış, izlenen dosyalar.
    edits: Vec<edits::Edit>,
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
        side_tree: tree::Tree::default(),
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
        edits: Vec::new(),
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
    edits::linger(ui.edits);
    Ok(())
}
