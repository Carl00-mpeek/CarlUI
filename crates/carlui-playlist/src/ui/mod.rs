//! Pencere: kaynak, hedef ve aktarım tek ekrandadır (üstte iki kart, altta o
//! anki adım); eşitleme listesi ve hesap bağlama ayrı ekranlardır. Ağ işleri
//! ayrı iş parçacığında yürür ve sonucu gelen kutusuna bırakır; çizim
//! `pages.rs`'tedir.

mod brand;
mod pages;

use crate::{
    accounts, apple,
    field::Field,
    google, itunes,
    model::{List, ListRef, Service},
    net::Stop,
    services::{self, Link},
    sync::{self, Pair},
    transfer::{self, Outcome, Progress, Target},
};
use carlui_ui::{
    paint::Painter,
    view::{self, Ctx, Opts, View, WM_APP_TICK},
};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicIsize, AtomicU64, AtomicUsize, Ordering},
        Arc, Mutex,
    },
};
use windows::{
    core::{w, Result, HSTRING, PCWSTR},
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::Com::*,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};

pub const CLASS: &str = "CarlPlaylist";
const VK_TAB: u16 = 0x09;
const VK_RETURN: u16 = 0x0D;
const VK_ESCAPE: u16 = 0x1B;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    From,
    To,
}

/// Kartların altındaki alan.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Panel {
    /// O tarafın listesi seçiliyor.
    Pick(Side),
    /// Özet ve başlatma düğmesi.
    Ready,
    /// Süren ya da biten aktarım.
    Run,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Screen {
    Main,
    Sync,
    Setup(Service),
}

#[derive(Clone, Debug, PartialEq)]
enum Act {
    Nothing,
    Back,
    /// Aynı servislerle yeni aktarım.
    Again,
    Service(Side, Service),
    /// Liste kutusu: o tarafın listelerini açar.
    Open(Side),
    /// Hedefte yeni liste açılsın.
    NewList,
    Reload,
    Keep(bool),
    Go,
    Resume,
    Setup(Service),
    OpenLink,
    Pick(usize),
    PickFile,
    Stop,
    Row(usize),
    OpenUrl(String),
    OpenPath(PathBuf),
    ShowPath(PathBuf),
    SyncThis,
    SyncScreen,
    NewPair,
    PairOn(usize),
    PairDelete(usize),
    SyncNow,
    Focus(usize),
    PickKey,
    CopyRedirect,
    Connect,
    Disconnect,
}

enum Msg {
    Lists(Service, std::result::Result<Vec<ListRef>, Stop>),
    Loaded(ListRef, std::result::Result<List, Stop>),
    Done(std::result::Result<Outcome, Stop>),
    Connected(std::result::Result<(), Stop>),
    File(PathBuf),
    /// Eşitleme bitti; `false`: başka bir eşitleme zaten sürüyordu.
    Synced(bool),
}

/// İş parçacıklarının pencereyle ortak alanı.
#[derive(Default)]
struct Shared {
    hwnd: AtomicIsize,
    inbox: Mutex<Vec<(u64, Msg)>>,
    /// Bekleyen uyandırma var mı (her şarkıda ayrı mesaj birikmesin).
    poked: AtomicBool,
    progress: Mutex<Progress>,
    /// Okunan şarkı sayısı.
    read: AtomicUsize,
    /// Geçerli işin numarası; eskisinin sonucu atılır.
    gen: AtomicU64,
}

impl Shared {
    fn poke(&self) {
        let h = self.hwnd.load(Ordering::Relaxed);
        if h != 0 && !self.poked.swap(true, Ordering::AcqRel) {
            unsafe {
                let _ = PostMessageW(HWND(h as _), WM_APP_TICK, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn send(&self, gen: u64, m: Msg) {
        self.inbox.lock().unwrap_or_else(|e| e.into_inner()).push((gen, m));
        self.poke();
    }
}

struct App {
    shared: Arc<Shared>,
    cancel: Arc<AtomicBool>,
    screen: Screen,
    back: Vec<Screen>,
    panel: Panel,
    busy: bool,
    /// Alt satırdaki ileti; `true` = hata.
    message: Option<(String, bool)>,
    /// Okunmuş listeler, servis sırasıyla.
    lists: [Option<Vec<ListRef>>; 5],
    from: Option<Service>,
    to: Option<Service>,
    /// Hedefteki var olan liste; yoksa yeni liste açılır.
    to_list: Option<ListRef>,
    /// "Eşitli tut" seçili mi?
    keep: bool,
    /// Yeni listenin adı.
    name: Field,
    link: Field,
    source: Option<(ListRef, List)>,
    target: Option<Target>,
    outcome: Option<Outcome>,
    /// Bu aktarımın eşlemesi (açıldıysa).
    synced: Option<Pair>,
    pairs: Vec<Pair>,
    /// Hesap ekranının kutuları.
    fields: [Field; 2],
    focus: usize,
    /// Seçilen .p8 anahtarının içeriği.
    key: Option<String>,
    copied: bool,
    connected: [bool; 5],
    scroll: f32,
    /// Son çizimdeki en çok kaydırma.
    scroll_max: f32,
}

pub fn open_url(url: &str) {
    unsafe {
        ShellExecuteW(HWND::default(), w!("open"), &HSTRING::from(url), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// Dosyayı Gezgin'de seçili gösterir.
fn show_file(path: &Path) {
    let arg = format!("/select,\"{}\"", path.display());
    unsafe {
        ShellExecuteW(HWND::default(), w!("open"), w!("explorer.exe"), &HSTRING::from(arg), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// Dosya seçtirir; kendi iş parçacığında çağrılır (pencere donmasın).
fn pick_file(owner: isize, name: &str, spec: &str) -> Option<PathBuf> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let _ = dlg.SetOptions(FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_FILEMUSTEXIST);
        let (name, spec) = (HSTRING::from(name), HSTRING::from(spec));
        let _ = dlg.SetFileTypes(&[Common::COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(spec.as_ptr()) }]);
        dlg.Show(HWND(owner as _)).ok()?;
        let p = dlg.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

impl App {
    fn new() -> Self {
        let mut a = App {
            shared: Arc::default(),
            cancel: Arc::default(),
            screen: Screen::Main,
            back: Vec::new(),
            panel: Panel::Pick(Side::From),
            busy: false,
            message: None,
            lists: Default::default(),
            from: None,
            to: None,
            to_list: None,
            keep: false,
            name: Field::default(),
            link: Field::default(),
            source: None,
            target: None,
            outcome: None,
            synced: None,
            pairs: sync::load(),
            fields: Default::default(),
            focus: 0,
            key: None,
            copied: false,
            connected: [false; 5],
            scroll: 0.0,
            scroll_max: 0.0,
        };
        a.check_accounts();
        a
    }

    fn check_accounts(&mut self) {
        self.connected = Service::ALL.map(services::connected);
    }

    fn is_connected(&self, s: Service) -> bool {
        self.connected[s as usize]
    }

    /// Süren işi durdurur ve yeni iş için numara açar.
    fn fresh(&mut self) -> (u64, Arc<Shared>, Arc<AtomicBool>) {
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::default();
        self.busy = false;
        (self.shared.gen.fetch_add(1, Ordering::Relaxed) + 1, self.shared.clone(), self.cancel.clone())
    }

    fn work(&mut self, f: impl FnOnce(&Shared, &AtomicBool) -> Option<Msg> + Send + 'static) {
        let (gen, shared, cancel) = self.fresh();
        self.busy = true;
        self.message = None;
        self.shared.read.store(0, Ordering::Relaxed);
        std::thread::spawn(move || {
            if let Some(m) = f(&shared, &cancel) {
                shared.send(gen, m);
            }
        });
    }

    fn enter(&mut self, s: Screen) {
        self.fresh();
        self.screen = s;
        self.message = None;
        self.scroll = 0.0;
        self.fields = Default::default();
        self.focus = 0;
        self.key = None;
        self.copied = false;
        match s {
            Screen::Main => {
                if let Panel::Pick(side) = self.panel {
                    self.load_lists(side);
                }
            }
            Screen::Sync => self.pairs = sync::load(),
            Screen::Setup(Service::Spotify) => self.fields[0] = Field::new(&carlui_spotify::client_id()),
            Screen::Setup(Service::YouTube) => self.fields[0] = Field::new(&accounts::load().google.client_id),
            Screen::Setup(Service::Apple) => {
                let a = accounts::load().apple;
                self.fields = [Field::new(&a.team), Field::new(&a.key_id)];
            }
            _ => {}
        }
    }

    fn go(&mut self, s: Screen) {
        self.back.push(self.screen);
        self.enter(s);
    }

    fn go_back(&mut self) {
        let s = self.back.pop().unwrap_or(Screen::Main);
        self.enter(s);
    }

    /// Aktarım sürüyor: kartlar ve öteki ekranlar kilitli.
    fn running(&self) -> bool {
        self.panel == Panel::Run && self.busy
    }

    /// Yeni aktarım; servis seçimleri kalır.
    fn again(&mut self, keep: bool) {
        self.back.clear();
        self.source = None;
        self.to_list = None;
        self.outcome = None;
        self.synced = None;
        self.keep = keep;
        self.link = Field::default();
        self.panel = Panel::Pick(Side::From);
        self.enter(Screen::Main);
    }

    fn side(&self, side: Side) -> Option<Service> {
        match side {
            Side::From => self.from,
            Side::To => self.to,
        }
    }

    /// Bir taraftaki seçilebilir listeler; `None`: henüz okunmadı.
    fn shown(&self, side: Side) -> Option<Vec<&ListRef>> {
        let l = self.lists[self.side(side)? as usize].as_ref()?;
        Some(l.iter().filter(|l| side == Side::From || services::writable(l)).collect())
    }

    /// Hedefte hesaba yazılıyor mu? Var olan liste seçmek ve eşitlemek bunu ister.
    fn writes_account(&self) -> bool {
        self.to.is_some_and(|s| self.is_connected(s))
    }

    fn keeping(&self) -> bool {
        self.keep && self.writes_account()
    }

    fn set_from(&mut self, s: Service) {
        if self.from != Some(s) {
            self.from = Some(s);
            self.source = None;
        }
        if self.to == Some(s) {
            self.to = None;
            self.to_list = None;
        }
    }

    fn pick_service(&mut self, side: Side, s: Service) {
        match side {
            Side::From => {
                self.set_from(s);
                self.open(Side::From);
            }
            Side::To => {
                if self.to != Some(s) {
                    self.to = Some(s);
                    self.to_list = None;
                }
                if self.panel == Panel::Pick(Side::To) {
                    self.fresh();
                }
                // Kaynak okunuyorsa sürsün; bitince özet kendiliğinden gelir.
                if self.source.is_some() || self.panel == Panel::Pick(Side::To) {
                    self.settle();
                }
            }
        }
    }

    fn open(&mut self, side: Side) {
        self.fresh();
        self.panel = Panel::Pick(side);
        self.scroll = 0.0;
        self.message = None;
        self.load_lists(side);
    }

    /// Seçim bitti: kaynak hazırsa özet, değilse kaynak seçimi.
    fn settle(&mut self) {
        if self.source.is_some() {
            self.panel = Panel::Ready;
            self.scroll = 0.0;
            self.message = None;
        } else {
            self.open(Side::From);
        }
    }

    /// Listeler daha önce okunduysa yeniden okumaz.
    fn load_lists(&mut self, side: Side) {
        let Some(s) = self.side(side) else { return };
        if self.lists[s as usize].is_some() {
            return;
        }
        if s == Service::Itunes {
            if let Some(f) = itunes::default_file(&services::music_dir()) {
                self.work(move |_, _| Some(Msg::Lists(s, itunes::lists(&f))));
            }
        } else if self.is_connected(s) {
            self.work(move |_, _| Some(Msg::Lists(s, services::my_lists(s))));
        }
    }

    fn open_link(&mut self) {
        let text = self.link.text.trim().to_string();
        if text.is_empty() || self.busy {
            return;
        }
        self.work(move |sh, cancel| {
            Some(match services::open_link(&text) {
                Ok(Link::List(l)) => load(sh, cancel, l),
                Ok(Link::Deezer(user)) => Msg::Lists(Service::Deezer, crate::deezer::lists(&user)),
                Err(e) => Msg::Lists(Service::Deezer, Err(e)),
            })
        });
    }

    fn choose(&mut self, i: usize) {
        let Panel::Pick(side) = self.panel else { return };
        if self.busy {
            return;
        }
        let Some(l) = self.shown(side).and_then(|v| v.get(i).map(|l| (*l).clone())) else { return };
        match side {
            Side::From => self.work(move |sh, cancel| Some(load(sh, cancel, l))),
            Side::To => {
                self.to_list = Some(l);
                self.settle();
            }
        }
    }

    /// Kaynak liste okundu.
    fn loaded(&mut self, l: ListRef, list: List) {
        if list.tracks.is_empty() {
            self.message = Some((t!("Bu listede şarkı yok.", "This playlist has no songs.").into(), true));
            return;
        }
        // Yapıştırılan bağlantı başka servisin olabilir.
        self.set_from(l.service);
        self.name = Field::new(&list.name);
        self.link = Field::default();
        self.source = Some((l, list));
        self.settle();
    }

    fn start(&mut self, target: Target) {
        let Some((src, list)) = &self.source else { return };
        let list = list.clone();
        let name = match self.name.text.trim() {
            "" => list.name.clone(),
            n => n.to_string(),
        };
        info!("aktarım başladı: {} → {target:?}, {} şarkı", src.service.name(), list.tracks.len());
        self.target = Some(target.clone());
        self.outcome = None;
        self.synced = None;
        self.panel = Panel::Run;
        self.scroll = 0.0;
        *self.shared.progress.lock().unwrap_or_else(|e| e.into_inner()) = Progress::default();
        self.work(move |sh, cancel| Some(Msg::Done(transfer::run(&list, &name, &target, &sh.progress, cancel, &|| sh.poke()))));
    }

    /// Ana düğme: seçilenlerle aktarır ya da eksik olanı ister.
    fn start_chosen(&mut self) {
        let (Some(s), Some(_), false) = (self.to, &self.source, self.busy) else { return };
        match s {
            s if self.is_connected(s) => self.start(match self.to_list.clone() {
                Some(l) => Target::Into(l),
                None => Target::Account(s),
            }),
            Service::Spotify => self.go(Screen::Setup(s)),
            Service::YouTube => self.start(Target::Quick),
            Service::Apple | Service::Deezer => self.start(Target::Links(s)),
            Service::Itunes => match itunes::default_file(&services::music_dir()) {
                Some(f) => self.start(Target::Itunes(f)),
                None => self.ask_file(),
            },
        }
    }

    /// Yarım kalan aktarımın kalanını aynı listeye ekler.
    fn resume(&mut self) {
        if self.busy {
            return;
        }
        let Some((_, list)) = &self.source else { return };
        let list = list.clone();
        let Some(out) = self.outcome.take() else { return };
        self.work(move |sh, cancel| Some(Msg::Done(Ok(transfer::resume(&list, out, &sh.progress, cancel, &|| sh.poke())))));
    }

    /// iTunes kitaplık dosyasını seçtirir.
    fn ask_file(&mut self) {
        self.pick("iTunes XML", "*.xml");
    }

    /// Seçim sürerken pencere kullanılabilir kalır; vazgeçilirse bir şey olmaz.
    fn pick(&mut self, name: &'static str, spec: &'static str) {
        let owner = self.shared.hwnd.load(Ordering::Relaxed);
        self.work(move |_, _| pick_file(owner, name, spec).map(Msg::File));
        self.busy = false;
    }

    fn sync_now(&mut self, only: Option<Pair>) {
        if self.busy {
            return;
        }
        self.work(move |sh, cancel| Some(Msg::Synced(sync::run(only.as_ref(), cancel, &|| sh.poke()))));
    }

    /// Aktarılan listeyi kaynağıyla eşitler ya da eşitlemeyi kapatır.
    fn sync_this(&mut self) {
        match self.synced.take() {
            Some(p) => {
                sync::remove(&p);
            }
            None => self.save_pair(),
        }
    }

    /// Bu aktarımın eşlemesini kaydeder; aktarılmış şarkılar işlenmiş sayılır.
    fn save_pair(&mut self) {
        let (Some((src, _)), Some(out)) = (&self.source, &self.outcome) else { return };
        let Some(dst) = out.list.clone() else { return };
        let mut p = Pair::new(src.clone(), dst);
        p.seen_a = out.seen_a.iter().cloned().collect();
        p.seen_b = out.seen_b.iter().cloned().collect();
        if sync::put(p.clone()) {
            self.synced = Some(p);
        } else {
            self.message = Some((t!("Eşleme kaydedilemedi.", "Couldn't save the sync pair.").into(), true));
        }
    }

    fn connect(&mut self) {
        let Screen::Setup(s) = self.screen else { return };
        if self.busy {
            return;
        }
        let [a, b] = [0, 1].map(|i| self.fields[i].text.trim().to_string());
        let key = self.key.clone();
        self.work(move |_, cancel| {
            Some(Msg::Connected(match s {
                Service::Spotify if !carlui_spotify::valid_client_id(&a) => Err(Stop::Msg(t!("Client ID 32 karakterlik bir kod olmalı.", "The Client ID must be a 32-character code.").into())),
                Service::Spotify => carlui_spotify::connect(&a, open_url, cancel).map_err(|e| Stop::Msg(e.text())),
                Service::YouTube => google::connect(&a, &b, open_url, cancel),
                Service::Apple => apple::connect(&a, &b, key.as_deref(), open_url, cancel),
                _ => Ok(()),
            }))
        });
    }

    fn receive(&mut self, m: Msg) {
        self.busy = false;
        match m {
            Msg::Lists(s, Ok(l)) => {
                if self.panel == Panel::Pick(Side::From) {
                    self.set_from(s);
                }
                self.lists[s as usize] = Some(l);
                self.scroll = 0.0;
            }
            Msg::Loaded(l, Ok(list)) => self.loaded(l, list),
            Msg::Lists(_, Err(e)) | Msg::Loaded(_, Err(e)) => self.fail(e),
            Msg::Done(Ok(o)) => {
                info!("aktarım bitti: {} şarkı, bekleyen {}{}", o.added, o.pending, o.note.as_ref().map(|n| format!(", {n}")).unwrap_or_default());
                if let Some(l) = &o.list {
                    // Yeni liste ve şarkı sayısı görünsün.
                    self.lists[l.service as usize] = None;
                }
                let stopped = self.cancel.load(Ordering::Relaxed);
                self.outcome = Some(o);
                self.scroll = 0.0;
                if self.synced.is_some() || (self.keeping() && !stopped) {
                    self.save_pair();
                }
            }
            Msg::Done(Err(e)) => self.fail(e),
            Msg::Connected(r) => {
                self.accounts_changed();
                match r {
                    Ok(()) if matches!(self.screen, Screen::Setup(_)) => self.go_back(),
                    Ok(()) => {}
                    Err(e) => self.fail(e),
                }
            }
            Msg::File(f) => match self.screen {
                Screen::Main if self.panel == Panel::Ready => self.start(Target::Itunes(f)),
                Screen::Main => self.work(move |_, _| Some(Msg::Lists(Service::Itunes, itunes::lists(&f)))),
                Screen::Setup(_) => match std::fs::read_to_string(&f) {
                    Ok(s) if s.contains("PRIVATE KEY") => self.key = Some(s),
                    _ => self.message = Some((t!("Bu dosya bir .p8 anahtarı değil.", "This file isn't a .p8 key.").into(), true)),
                },
                _ => {}
            },
            Msg::Synced(ran) => {
                self.pairs = sync::load();
                if !ran {
                    self.message = Some((t!("Arka planda bir eşitleme zaten sürüyor.", "A sync is already running in the background.").into(), false));
                }
            }
        }
    }

    fn fail(&mut self, e: Stop) {
        if e != Stop::Cancelled {
            warn!("playlist: {}", e.text());
        }
        self.message = Some((e.text(), true));
    }

    fn accounts_changed(&mut self) {
        self.check_accounts();
        if let Screen::Setup(s) = self.screen {
            self.lists[s as usize] = None;
            if self.to == Some(s) {
                self.to_list = None;
            }
        }
    }

    /// Yeni liste adı soruluyor mu?
    fn asks_name(&self) -> bool {
        self.panel == Panel::Ready && self.to_list.is_none() && self.to.is_some_and(|s| if self.is_connected(s) { true } else { !matches!(s, Service::Spotify | Service::YouTube) })
    }

    /// Yazının gittiği kutu.
    fn field(&mut self) -> Option<&mut Field> {
        match self.screen {
            Screen::Setup(Service::Spotify) => Some(&mut self.fields[0]),
            Screen::Setup(_) => Some(&mut self.fields[self.focus.min(1)]),
            Screen::Main if self.panel == Panel::Pick(Side::From) && self.from != Some(Service::Itunes) => Some(&mut self.link),
            Screen::Main if self.asks_name() => Some(&mut self.name),
            _ => None,
        }
    }
}

fn load(sh: &Shared, cancel: &AtomicBool, mut l: ListRef) -> Msg {
    let r = services::read(&l, &mut |n| {
        sh.read.store(n, Ordering::Relaxed);
        sh.poke();
        !cancel.load(Ordering::Relaxed)
    });
    if let Ok(list) = &r {
        if l.name.is_empty() {
            l.name = list.name.clone();
        }
        l.count = Some(list.tracks.len() as u32);
    }
    Msg::Loaded(l, r)
}

impl View for App {
    type A = Act;

    fn paint(&mut self, p: &mut Painter<Act>, w: f32, h: f32) {
        pages::paint(self, p, w, h);
    }

    fn click(&mut self, a: Act, _ctx: &mut Ctx) {
        match a {
            Act::Nothing => {}
            Act::Back => self.go_back(),
            Act::Again => self.again(false),
            Act::Service(side, s) => self.pick_service(side, s),
            Act::Open(side) => self.open(side),
            Act::NewList => {
                self.to_list = None;
                self.fresh();
                self.settle();
            }
            Act::Reload => {
                if let Panel::Pick(side) = self.panel {
                    if let Some(s) = self.side(side) {
                        self.lists[s as usize] = None;
                        self.open(side);
                    }
                }
            }
            Act::Keep(on) => self.keep = on,
            Act::Go => self.start_chosen(),
            Act::Resume => self.resume(),
            Act::Setup(s) => self.go(Screen::Setup(s)),
            Act::OpenLink => self.open_link(),
            Act::Pick(i) => self.choose(i),
            Act::PickFile => self.ask_file(),
            Act::Stop => {
                self.cancel.store(true, Ordering::Relaxed);
            }
            Act::Row(i) => {
                let link = self.shared.progress.lock().unwrap_or_else(|e| e.into_inner()).rows.get(i).and_then(|r| r.hit.as_ref().map(|h| h.link.clone()));
                if let Some(l) = link.filter(|l| l.starts_with("https://")) {
                    open_url(&l);
                }
            }
            Act::OpenUrl(u) => open_url(&u),
            Act::OpenPath(f) => open_url(&f.to_string_lossy()),
            Act::ShowPath(f) => show_file(&f),
            Act::SyncThis => self.sync_this(),
            Act::SyncScreen => self.go(Screen::Sync),
            Act::NewPair => self.again(true),
            Act::PairOn(i) => {
                if let Some(p) = self.pairs.get_mut(i) {
                    p.on = !p.on;
                    sync::set_on(p, p.on);
                }
            }
            Act::PairDelete(i) => {
                if i < self.pairs.len() {
                    sync::remove(&self.pairs.remove(i));
                }
            }
            Act::SyncNow => self.sync_now(None),
            Act::Focus(i) => self.focus = i,
            Act::PickKey => self.pick("Apple .p8", "*.p8"),
            Act::CopyRedirect => self.copied = carlui_ui::textarea::set_clipboard(carlui_spotify::REDIRECT),
            Act::Connect => self.connect(),
            Act::Disconnect => {
                match self.screen {
                    Screen::Setup(Service::YouTube) => google::disconnect(),
                    Screen::Setup(Service::Apple) => apple::disconnect(),
                    _ => {}
                }
                self.accounts_changed();
            }
        }
    }

    fn key(&mut self, vk: u16, _ctx: &mut Ctx) -> bool {
        match vk {
            VK_ESCAPE if self.screen != Screen::Main => self.go_back(),
            VK_ESCAPE if matches!(self.panel, Panel::Pick(_)) && self.source.is_some() => {
                self.fresh();
                self.settle();
            }
            VK_TAB if matches!(self.screen, Screen::Setup(s) if s != Service::Spotify) => self.focus = 1 - self.focus.min(1),
            VK_RETURN => match (self.screen, self.panel) {
                (Screen::Setup(_), _) => self.connect(),
                (Screen::Main, Panel::Pick(Side::From)) => self.open_link(),
                (Screen::Main, Panel::Ready) => self.start_chosen(),
                _ => return false,
            },
            _ => return self.field().is_some_and(|f| f.key(vk, view::ctrl())),
        }
        true
    }

    fn char(&mut self, c: char, _ctx: &mut Ctx) {
        if let Some(f) = self.field() {
            f.char(c);
        }
    }

    fn wheel(&mut self, delta: f32, _at: (f32, f32), _ctx: &mut Ctx) {
        self.scroll = (self.scroll - delta * 90.0).clamp(0.0, self.scroll_max);
    }

    fn side_button(&mut self, forward: bool, _at: (f32, f32), _ctx: &mut Ctx) -> bool {
        if !forward && self.screen != Screen::Main {
            self.go_back();
            return true;
        }
        false
    }

    fn tick(&mut self, _ctx: &mut Ctx) {
        self.shared.poked.store(false, Ordering::Release);
        let got = std::mem::take(&mut *self.shared.inbox.lock().unwrap_or_else(|e| e.into_inner()));
        for (gen, m) in got {
            if gen == self.shared.gen.load(Ordering::Relaxed) {
                self.receive(m);
            }
        }
    }

    fn opened(&mut self, hwnd: HWND) {
        self.shared.hwnd.store(hwnd.0 as isize, Ordering::Relaxed);
    }

    fn closing(&mut self) -> bool {
        self.cancel.store(true, Ordering::Relaxed);
        true
    }
}

pub fn run(at: Option<(i32, i32)>) -> Result<()> {
    view::run(App::new(), Opts { title: t!("Playlist Aktarıcı", "Playlist Converter").into(), w: 660.0, h: 640.0, at, resizable: true, class: CLASS, ..Default::default() })?;
    Ok(())
}
