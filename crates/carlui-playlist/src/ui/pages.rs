//! Ekranların çizimi. Durum değiştirmez (kaydırma sınırı dışında).

use super::{brand, Act, App, Panel, Screen, Side};
use crate::{
    model::{ListRef, Service},
    services, sync,
    transfer::{Mark, Phase, Target},
};
use carlui_ui::{
    paint::{wrap, Align, Painter, GREEN, ORANGE, R, RED, TEXT},
    tween,
};
use std::sync::atomic::Ordering;
use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE;

type P<'a, 'b> = &'a mut Painter<'b, Act>;

const PAD: f32 = 20.0;
const HEAD: f32 = 58.0;
const ROW: f32 = 40.0;
/// Servis kartının yüksekliği.
const CARD: f32 = 132.0;
const BACK: char = '\u{E72B}';
const SYNC: char = '\u{E895}';
const GEAR: char = '\u{E713}';

pub fn paint(app: &mut App, p: P, w: f32, h: f32) {
    p.hit(R::new(0.0, 0.0, w, h), Act::Nothing);
    header(app, p, w);
    let foot = message(app, p, w, h);
    let body = R::new(PAD, HEAD, w - 2.0 * PAD, (h - HEAD - PAD - foot).max(40.0));
    match app.screen {
        Screen::Main => main(app, p, body),
        Screen::Sync => pairs(app, p, body),
        Screen::Setup(s) => setup(app, p, body, s),
    }
}

fn title(app: &App) -> (String, String) {
    match app.screen {
        Screen::Main => (t!("Playlist Aktarıcı", "Playlist Converter").into(), t!("Listeni başka servise aktar ya da iki listeyi eşit tut", "Move a playlist to another service or keep two in sync").into()),
        Screen::Sync => (t!("Eşitleme", "Sync").into(), t!("Bir listeye eklenen şarkı ötekine de eklenir. Silinenler taşınmaz.", "Songs added to one playlist are added to the other. Removals aren't copied.").into()),
        Screen::Setup(s) => (t!(format!("{} hesabı", s.name()), format!("{} account", s.name())), String::new()),
    }
}

fn header(app: &App, p: P, w: f32) {
    let (title, sub) = title(app);
    let mut x = PAD;
    if app.screen != Screen::Main {
        let b = R::new(PAD - 6.0, 13.0, 32.0, 32.0);
        icon_button(p, b, BACK, Act::Back);
        x += 34.0;
    }
    let mut right = w - PAD;
    if app.screen == Screen::Main && !app.running() {
        let label = t!("Eşitleme", "Sync");
        let bw = p.fonts.width(label, 13.0, false) + 46.0;
        p.button(R::new(right - bw, 13.0, bw, 32.0), Some(SYNC), label, Act::SyncScreen, true, false);
        right -= bw + 10.0;
    }
    p.text(&title, R::new(x, 9.0, right - x, 22.0), 16.0, true, TEXT, 0.95, Align::Left);
    p.text(&sub, R::new(x, 30.0, right - x, 18.0), 12.0, false, TEXT, 0.6, Align::Left);
}

fn icon_button(p: P, r: R, g: char, act: Act) {
    let k = tween::to(tween::at("ib", r.x, r.y), if p.hover(r) { 1.0 } else { 0.0 }, 20.0);
    if k > 0.0 {
        p.row(r, k);
    }
    p.glyph(g, r, 13.0, TEXT, 0.7 + 0.25 * k);
    p.hit(r, act);
}

/// Alttaki ileti; kapladığı yüksekliği döner.
fn message(app: &App, p: P, w: f32, h: f32) -> f32 {
    let Some((text, bad)) = &app.message else { return 0.0 };
    let lines = wrap(text, w - 2.0 * PAD - 26.0, |s| p.fonts.width(s, 12.5, false));
    let n = lines.len().min(4) as f32;
    let top = h - PAD + 6.0 - n * 18.0;
    p.glyph(if *bad { '\u{E7BA}' } else { '\u{E946}' }, R::new(PAD, top, 18.0, 18.0), 13.0, if *bad { ORANGE } else { TEXT }, 0.9);
    for (i, l) in lines.iter().take(4).enumerate() {
        p.text(l, R::new(PAD + 26.0, top + i as f32 * 18.0, w - 2.0 * PAD - 26.0, 18.0), 12.5, false, TEXT, 0.85, Align::Left);
    }
    n * 18.0 + 6.0
}

fn main(app: &mut App, p: P, b: R) {
    const MID: f32 = 36.0;
    let w = (b.w - MID) / 2.0;
    end(app, p, R::new(b.x, b.y, w, CARD), Side::From);
    p.glyph('\u{E72A}', R::new(b.x + w, b.y, MID, CARD), 14.0, TEXT, 0.6);
    end(app, p, R::new(b.x + w + MID, b.y, w, CARD), Side::To);
    let y = b.y + CARD + 14.0;
    let area = R::new(b.x, y, b.w, (b.bottom() - y).max(40.0));
    match app.panel {
        Panel::Pick(side) => pick(app, p, area, side),
        Panel::Ready => ready(app, p, area),
        Panel::Run => run(app, p, area),
    }
}

/// "Nereden" ya da "Nereye" kartı: servis simgeleri ve liste kutusu.
fn end(app: &App, p: P, r: R, side: Side) {
    p.card(r);
    let locked = app.running();
    let chosen = app.side(side);
    let x = r.x + 12.0;
    let w = r.w - 24.0;
    // Kaynakta seçilen servis hedefte çıkmaz.
    let all: Vec<Service> = Service::ALL.into_iter().filter(|s| side == Side::From || app.from != Some(*s)).collect();
    let cell = |i: usize| R::new(x + i as f32 * 46.0, r.y + 36.0, 40.0, 40.0);
    let over = all.iter().enumerate().find(|(i, _)| !locked && p.hover(cell(*i))).map(|(_, s)| *s);
    let label = if side == Side::From { t!("Nereden", "From") } else { t!("Nereye", "To") };
    p.text(label, R::new(x, r.y + 8.0, w / 2.0, 22.0), 13.0, true, TEXT, 0.9, Align::Left);
    if let Some(s) = over.or(chosen) {
        p.text(s.name(), R::new(x + w / 2.0, r.y + 8.0, w / 2.0, 22.0), 12.5, false, TEXT, 0.7, Align::Right);
    }
    for (i, s) in all.into_iter().enumerate() {
        let c = cell(i);
        let on = chosen == Some(s);
        let k = tween::to(tween::key(("svc", side == Side::From, s)), if on { 1.0 } else if over == Some(s) { 0.5 } else { 0.0 }, 20.0);
        if k > 0.0 {
            p.round(c, 6.0, p.accent, 0.26 * k);
        }
        if on {
            p.outline(c, 6.0, p.accent, 0.8);
        }
        brand::draw(p, s, c.inset(8.0));
        if !locked {
            p.hit(c, Act::Service(side, s));
        }
    }
    let (text, n, can) = match (side, chosen) {
        (_, None) => (t!("Önce servis seç", "Pick a service first").into(), String::new(), false),
        (Side::From, _) => match &app.source {
            Some((l, _)) => (l.name.clone(), count(l), true),
            None => (t!("Liste seç", "Choose a playlist").into(), String::new(), true),
        },
        (Side::To, Some(s)) if app.is_connected(s) => match &app.to_list {
            Some(l) => (l.name.clone(), count(l), true),
            None => (t!("Yeni liste", "New playlist").into(), String::new(), true),
        },
        (Side::To, Some(s)) => (
            match s {
                Service::Spotify => t!("Hesap bağlı değil", "No account connected"),
                Service::YouTube => t!("Hesapsız geçici liste", "Temporary list, no account"),
                Service::Itunes => t!("İçe aktarma dosyası", "Import file"),
                _ => t!("Şarkı bağlantıları sayfası", "Page of song links"),
            }
            .into(),
            String::new(),
            false,
        ),
    };
    let bx = R::new(x, r.y + 86.0, w, 34.0);
    let live = can && !locked && !(side == Side::To && app.busy);
    p.round(bx, 6.0, 0xFFFFFF, if live && p.hover(bx) { 0.1 } else { 0.05 });
    let open = app.panel == Panel::Pick(side) && can;
    p.outline(bx, 6.0, if open { p.accent } else { 0xFFFFFF }, if open { 0.8 } else { 0.1 });
    let nw = if n.is_empty() { 0.0 } else { p.fonts.width(&n, 12.0, false) + 6.0 };
    let tail = if can { 28.0 } else { 10.0 };
    p.text(&text, R::new(bx.x + 10.0, bx.y, bx.w - 10.0 - tail - nw, bx.h), 13.0, false, TEXT, if can { 0.92 } else { 0.6 }, Align::Left);
    p.text(&n, R::new(bx.right() - tail - nw, bx.y, nw, bx.h), 12.0, false, TEXT, 0.55, Align::Right);
    if can {
        p.glyph('\u{E70D}', R::new(bx.right() - 26.0, bx.y, 20.0, bx.h), 10.0, TEXT, 0.6);
    }
    if live {
        p.hit(bx, Act::Open(side));
    }
}

/// Alt alta yazılar; altındaki y'yi döner.
fn notes(p: P, b: R, mut y: f32, list: &[String]) -> f32 {
    for n in list {
        for l in wrap(n, b.w, |s| p.fonts.width(s, 12.5, false)) {
            p.text(&l, R::new(b.x, y, b.w, 18.0), 12.5, false, TEXT, 0.65, Align::Left);
            y += 18.0;
        }
        y += 4.0;
    }
    y
}

/// Vurgu renginde dolu ana düğme.
fn primary(p: P, r: R, label: &str, act: Act) {
    let k = tween::to(tween::key("primary"), if p.hover(r) { 1.0 } else { 0.0 }, 20.0);
    p.round(r, 6.0, p.accent, 0.86 + 0.14 * k);
    p.text(label, r, 14.0, true, 0x000000, 0.9, Align::Center);
    p.hit(r, act);
}

fn ready(app: &mut App, p: P, b: R) {
    app.scroll_max = 0.0;
    let Some((src, list)) = &app.source else { return };
    let Some(s) = app.to else {
        center(p, b, t!("Şimdi yukarıdan nereye aktarılacağını seç.", "Now pick where it should go above."));
        return;
    };
    let mut y = b.y;
    if app.asks_name() {
        p.text(t!("Yeni listenin adı", "New playlist name"), R::new(b.x, y, 140.0, 34.0), 13.0, false, TEXT, 0.8, Align::Left);
        app.name.paint(p, R::new(b.x + 146.0, y, b.w - 146.0, 34.0), true, &list.name, Act::Nothing);
        y += 46.0;
    }
    let account = app.writes_account();
    if account {
        p.segments(R::new(b.x, y, b.w, 34.0), &[(t!("Bir kez aktar", "Transfer once"), Act::Keep(false)), (t!("Eşitli tut", "Keep in sync"), Act::Keep(true))], app.keep as usize);
        y += 46.0;
    }
    let n = list.tracks.len();
    let mut hints: Vec<String> = list.note.iter().cloned().collect();
    if !account {
        hints.push(
            match s {
                Service::Spotify => t!("Spotify'a aktarmak için hesabını bir kez bağlaman gerekiyor.", "Connect your account once to transfer to Spotify."),
                Service::YouTube => t!("Hesap bağlı olmadığı için geçici YouTube bağlantısı hazırlanır (bağlantı başına en çok 50 şarkı).", "No account is connected, so you get temporary YouTube links (up to 50 songs each)."),
                Service::Itunes => t!("iTunes'ta açacağın bir içe aktarma dosyası hazırlanır; yalnız kitaplığındaki şarkılar gelir.", "You get an import file for iTunes; only songs in your library come across."),
                _ => t!("Listeye yazılamıyor; şarkıların bağlantılarından bir sayfa hazırlanır.", "Playlists can't be written here; you get a page of song links."),
            }
            .into(),
        );
    }
    if account && app.to_list.is_some() {
        hints.push(t!("Listede zaten olan şarkılar yeniden eklenmez.", "Songs already in the playlist aren't added again.").into());
    }
    if app.keeping() {
        hints.push(if services::writable(src) {
            t!("Sonra birine eklediğin şarkı ötekine de eklenir. Silinenler taşınmaz. CarlUI çalışırken saatte bir yapılır.", "Songs you later add to one are added to the other. Removals aren't copied. Runs hourly while CarlUI is running.").into()
        } else {
            t!(format!("Kaynağa sonradan eklenen şarkılar {} listene de gelir; kaynağa yazılamaz. CarlUI çalışırken saatte bir yapılır.", s.name()), format!("Songs later added to the source also reach your {} playlist; the source can't be edited. Runs hourly while CarlUI is running.", s.name()))
        });
    }
    if account && s == Service::YouTube && n > 190 {
        hints.push(t!("Google günde yaklaşık 200 şarkı eklemeye izin verir; kalanı sonra sürer.", "Google allows about 200 added songs a day; the rest continues later.").into());
    }
    y = notes(p, b, y, &hints) + 8.0;
    let label = match s {
        Service::Spotify if !account => t!("Spotify'ı bağla", "Connect Spotify").to_string(),
        _ if app.keeping() => t!(format!("{n} şarkıyı aktar ve eşitli tut"), format!("Transfer {n} songs and keep in sync")),
        _ => t!(format!("{n} şarkıyı aktar"), format!("Transfer {n} songs")),
    };
    primary(p, R::new(b.x, y, b.w, 40.0), &label, Act::Go);
    if !account && matches!(s, Service::YouTube | Service::Apple) {
        let label = t!(format!("{} hesabını bağla", s.name()), format!("Connect {} account", s.name()));
        let w = p.fonts.width(&label, 13.0, false) + 50.0;
        p.button(R::new(b.x + (b.w - w) / 2.0, y + 50.0, w, 32.0), Some(GEAR), &label, Act::Setup(s), true, false);
    }
}

/// Kaydırılan satırlar: `n` satırdan görünenler `row` ile çizilir.
fn scroll(app: &mut App, p: P, b: R, n: usize, rh: f32, row: impl Fn(&App, P, usize, R)) {
    app.scroll_max = (n as f32 * rh - b.h).max(0.0);
    app.scroll = app.scroll.min(app.scroll_max);
    let top = tween::glide(tween::at("scroll", b.x, 0.0), app.scroll, 16.0).clamp(0.0, app.scroll_max);
    unsafe { p.rt.PushAxisAlignedClip(&b.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
    let first = (top / rh) as usize;
    let last = ((top + b.h) / rh).ceil() as usize;
    let mouse = p.mouse;
    if !b.contains(mouse) {
        p.mouse = (-1.0, -1.0);
    }
    for i in first..last.min(n) {
        let from = p.hits.len();
        row(app, p, i, R::new(b.x, b.y + i as f32 * rh - top, b.w - 8.0, rh));
        // Kırpılan satırın görünmeyen kısmı tıklanmaz.
        for (r, _) in &mut p.hits[from..] {
            let (y0, y1) = (r.y.max(b.y), r.bottom().min(b.bottom()));
            r.y = y0;
            r.h = (y1 - y0).max(0.0);
        }
    }
    p.mouse = mouse;
    unsafe { p.rt.PopAxisAlignedClip() };
    if app.scroll_max > 0.0 {
        let len = (b.h * b.h / (n as f32 * rh)).max(24.0);
        p.round(R::new(b.right() - 3.0, b.y + (b.h - len) * top / app.scroll_max, 3.0, len), 1.5, 0xFFFFFF, 0.25);
    }
}

fn center(p: P, b: R, text: &str) {
    let lines = wrap(text, b.w - 60.0, |s| p.fonts.width(s, 13.0, false));
    let y = b.y + (b.h - lines.len() as f32 * 20.0) / 2.0;
    for (i, l) in lines.iter().enumerate() {
        p.text(l, R::new(b.x, y + i as f32 * 20.0, b.w, 20.0), 13.0, false, TEXT, 0.6, Align::Center);
    }
}

fn count(l: &ListRef) -> String {
    l.count.map(|n| t!(format!("{n} şarkı"), format!("{n} songs"))).unwrap_or_default()
}

/// Bir tarafın listesini seçme alanı.
fn pick(app: &mut App, p: P, b: R, side: Side) {
    let mut y = b.y;
    let service = app.side(side);
    // Sağdaki küçük düğmeler: yenile ve hesap.
    let mut right = b.right();
    if let Some(s) = service {
        if matches!(s, Service::Spotify | Service::YouTube | Service::Apple) {
            right -= 32.0;
            icon_button(p, R::new(right, y + 1.0, 32.0, 32.0), GEAR, Act::Setup(s));
        }
        if app.is_connected(s) && !app.busy {
            right -= 34.0;
            icon_button(p, R::new(right, y + 1.0, 32.0, 32.0), '\u{E72C}', Act::Reload);
        }
    }
    match (side, service) {
        (Side::To, _) => p.text(t!("Hangi listeye eklensin?", "Which playlist should it go to?"), R::new(b.x, y, right - b.x, 34.0), 13.5, true, TEXT, 0.9, Align::Left),
        (_, Some(Service::Itunes)) => {
            let label = t!("Kitaplık dosyası seç", "Choose library file");
            p.button(R::new(b.x, y, p.fonts.width(label, 13.0, false) + 50.0, 34.0), Some('\u{E8E5}'), label, Act::PickFile, !app.busy, false);
        }
        _ => {
            let bw = 110.0;
            let ready = !app.busy && !app.link.text.trim().is_empty();
            right -= if right < b.right() { 6.0 } else { 0.0 };
            app.link.paint(p, R::new(b.x, y, right - b.x - bw - 8.0, 34.0), true, t!("Liste bağlantısını yapıştır", "Paste a playlist link"), Act::Nothing);
            p.button(R::new(right - bw, y, bw, 34.0), Some('\u{E72A}'), t!("Listeyi al", "Load"), Act::OpenLink, ready, false);
        }
    }
    y += 44.0;
    let area = R::new(b.x, y, b.w, (b.bottom() - y).max(0.0));
    if app.busy {
        let n = app.shared.read.load(Ordering::Relaxed);
        let text = if n > 0 { t!(format!("{n} şarkı okundu…"), format!("{n} songs read…")) } else { t!("Okunuyor…", "Reading…").into() };
        center(p, area, &text);
        return;
    }
    let rows: Option<Vec<ListRef>> = app.shown(side).map(|v| v.into_iter().cloned().collect());
    // Hedefte ilk satır hep "Yeni liste"dir.
    let lead = (side == Side::To) as usize;
    let n = rows.as_ref().map_or(0, Vec::len) + lead;
    if n == 0 {
        app.scroll_max = 0.0;
        if app.message.is_some() {
            return;
        }
        let Some(s) = service else {
            center(p, area, t!("Listenin olduğu servisi yukarıdan seç ya da bağlantısını yapıştır.", "Pick the service your playlist is on above, or paste its link."));
            return;
        };
        if rows.is_some() {
            center(p, area, t!("Liste bulunamadı.", "No playlists found."));
            return;
        }
        match s {
            Service::Itunes => center(p, area, t!(
                "iTunes'ta Düzen → Tercihler → Gelişmiş altında \"iTunes Library XML'ini diğer uygulamalarla paylaş\"ı aç ya da kitaplığı Dosya → Kitaplık → Kitaplığı Dışa Aktar ile kaydedip buradan seç.",
                "In iTunes, turn on Edit → Preferences → Advanced → \"Share iTunes Library XML with other applications\", or save it with File → Library → Export Library and choose it here."
            )),
            Service::Deezer => center(p, area, t!("Listenin herkese açık olması yeterli. Profil bağlantısı yapıştırırsan bütün açık listeler çıkar.", "The playlist only has to be public. Paste a profile link to see all of its public playlists.")),
            _ if app.is_connected(s) => {}
            _ => {
                center(p, area, t!("Herkese açık listeler bağlantıyla, hesap bağlamadan okunur. Kendi listelerini burada görmek için hesabını bağla.", "Public playlists can be read from a link without an account. Connect your account to see your own playlists here."));
                let label = t!("Hesap bağla", "Connect account");
                let w = p.fonts.width(label, 13.0, false) + 50.0;
                p.button(R::new(area.x + (area.w - w) / 2.0, area.y + area.h / 2.0 + 36.0, w, 34.0), Some(GEAR), label, Act::Setup(s), true, false);
            }
        }
        return;
    }
    let rows = rows.unwrap_or_default();
    scroll(app, p, area, n, ROW, |app, p, i, r| {
        let l = i.checked_sub(lead).and_then(|i| rows.get(i));
        let k = tween::to(tween::key(("pl", side == Side::From, i)), if p.hover(r) { 1.0 } else { 0.0 }, 20.0);
        if k > 0.0 {
            p.row(R::new(r.x, r.y + 1.0, r.w, r.h - 2.0), k);
        }
        let tr = R::new(r.x + 42.0, r.y, r.w - 172.0, r.h);
        let mine = match side {
            Side::From => app.source.as_ref().map(|(l, _)| l),
            Side::To => app.to_list.as_ref(),
        };
        if mine.map(|l| &l.id) == l.map(|l| &l.id) {
            p.glyph('\u{E73E}', R::new(r.right() - 26.0, r.y, 18.0, r.h), 12.0, p.accent, 1.0);
        }
        let Some(l) = l else {
            p.glyph('\u{E710}', R::new(r.x + 10.0, r.y, 22.0, r.h), 13.0, TEXT, 0.85);
            p.text(t!("Yeni liste", "New playlist"), tr, 13.5, true, TEXT, 0.92, Align::Left);
            p.hit(r, Act::NewList);
            return;
        };
        brand::draw(p, l.service, R::new(r.x + 10.0, r.y + (r.h - 22.0) / 2.0, 22.0, 22.0));
        p.text(&l.name, tr, 13.5, false, TEXT, 0.92, Align::Left);
        p.text(&count(l), R::new(r.right() - 126.0, r.y, 94.0, r.h), 12.0, false, TEXT, 0.55, Align::Right);
        p.hit(r, Act::Pick(i - lead));
    });
}

fn run(app: &mut App, p: P, b: R) {
    let shared = app.shared.clone();
    let (phase, done, n, missing, there, look, maybe) = {
        let g = shared.progress.lock().unwrap_or_else(|e| e.into_inner());
        let of = |m: Mark| g.rows.iter().filter(|r| r.mark == m).count();
        let look: Vec<usize> = g.rows.iter().enumerate().filter(|(_, r)| matches!(r.mark, Mark::Maybe | Mark::Missing | Mark::Failed)).map(|(i, _)| i).collect();
        (g.phase, g.done, g.rows.len(), of(Mark::Missing) + of(Mark::Failed), of(Mark::There), look, of(Mark::Maybe))
    };
    let all = n - missing - there;
    let mut y = b.y;
    let status = match &app.outcome {
        Some(o) => {
            let mut s = match app.target {
                Some(Target::Account(_) | Target::Into(_)) => t!(format!("{n} şarkıdan {} tanesi eklendi", o.added), format!("{} of {n} songs added", o.added)),
                _ => t!(format!("{n} şarkıdan {} tanesi bulundu", o.added), format!("{} of {n} songs found", o.added)),
            };
            if there > 0 {
                s += &t!(format!(" · {there} zaten vardı"), format!(" · {there} already there"));
            }
            if missing > 0 {
                s += &t!(format!(" · {missing} bulunamadı"), format!(" · {missing} not found"));
            }
            if o.pending > 0 {
                s += &t!(format!(" · {} kaldı", o.pending), format!(" · {} left", o.pending));
            }
            s
        }
        None if !app.busy => t!("Durdu", "Stopped").into(),
        None if phase == Phase::Matching => t!(format!("Şarkılar aranıyor · {done} / {n}"), format!("Finding songs · {done} / {n}")),
        None => t!(format!("Listeye ekleniyor · {done} / {all}"), format!("Adding to the playlist · {done} / {all}")),
    };
    p.text(&status, R::new(b.x, y, b.w - 140.0, 32.0), 13.5, true, TEXT, 0.92, Align::Left);
    if app.busy {
        p.button(R::new(b.right() - 100.0, y, 100.0, 32.0), Some('\u{E71A}'), t!("Durdur", "Stop"), Act::Stop, true, false);
        y += 40.0;
        let all = if phase == Phase::Matching { n } else { all };
        let f = tween::to(tween::key("run-bar"), done as f32 / all.max(1) as f32, 12.0);
        p.bar(R::new(b.x, y, b.w, 5.0), f, p.accent);
        y += 14.0;
    } else {
        p.button(R::new(b.right() - 130.0, y, 130.0, 32.0), Some('\u{E710}'), t!("Yeni aktarım", "New transfer"), Act::Again, true, false);
        y += 42.0;
        y = finished(app, p, R::new(b.x, y, b.w, b.bottom() - y), maybe);
    }
    // Bitince yalnız bakılması gerekenler kalır.
    let over = app.outcome.is_some();
    if over && !look.is_empty() {
        let t = t!(format!("Bakman gerekenler ({})", look.len()), format!("Worth checking ({})", look.len()));
        p.text(&t, R::new(b.x, y, b.w, 22.0), 13.0, true, TEXT, 0.85, Align::Left);
        y += 26.0;
    }
    let n = if over { look.len() } else { n };
    let area = R::new(b.x, y, b.w, (b.bottom() - y).max(0.0));
    scroll(app, p, area, n, 30.0, |app, p, i, r| {
        let i = if over { look[i] } else { i };
        let row = {
            let g = app.shared.progress.lock().unwrap_or_else(|e| e.into_inner());
            g.rows.get(i).cloned().unwrap_or_default()
        };
        let link = row.hit.as_ref().is_some_and(|h| h.link.starts_with("https://"));
        if link && p.hover(r) {
            p.row(R::new(r.x, r.y + 1.0, r.w, r.h - 2.0), 0.8);
        }
        let (g, c, a) = match row.mark {
            Mark::Wait => ('\u{E712}', TEXT, 0.3),
            Mark::Sure | Mark::There => ('\u{E73E}', GREEN, 1.0),
            Mark::Maybe => ('\u{E9CE}', ORANGE, 1.0),
            Mark::Missing => ('\u{E711}', RED, 1.0),
            Mark::Failed => ('\u{E7BA}', ORANGE, 1.0),
        };
        p.glyph(g, R::new(r.x + 6.0, r.y, 18.0, r.h), 12.0, c, a);
        let half = (r.w - 40.0) / 2.0;
        p.text(&row.want, R::new(r.x + 32.0, r.y, half - 8.0, r.h), 12.5, false, TEXT, 0.9, Align::Left);
        let hit = match (&row.hit, row.mark) {
            (Some(_), Mark::There) => t!("Listede zaten var", "Already in the playlist").into(),
            (Some(h), _) => h.label(),
            (None, Mark::Missing) => t!("Bulunamadı", "Not found").into(),
            (None, Mark::Failed) => t!("Aranamadı", "Search failed").into(),
            _ => String::new(),
        };
        p.text(&hit, R::new(r.x + 32.0 + half, r.y, half, r.h), 12.5, false, TEXT, 0.6, Align::Left);
        if link {
            p.hit(r, Act::Row(i));
        }
    });
}

/// Sonuç düğmeleri ve notlar; altındaki y'yi döner.
fn finished(app: &App, p: P, b: R, maybe: usize) -> f32 {
    let mut y = b.y;
    let Some(o) = &app.outcome else {
        primary(p, R::new(b.x, y, b.w, 40.0), t!("Tekrar dene", "Try again"), Act::Go);
        return y + 52.0;
    };
    if o.pending > 0 && o.list.is_some() {
        // Neden durduğu ve nasıl sürdürüleceği en üstte.
        if let Some(why) = &o.note {
            for l in wrap(why, b.w - 26.0, |s| p.fonts.width(s, 13.0, false)) {
                p.glyph('\u{E7BA}', R::new(b.x, y, 18.0, 20.0), 13.0, ORANGE, if y == b.y { 0.95 } else { 0.0 });
                p.text(&l, R::new(b.x + 26.0, y, b.w - 26.0, 20.0), 13.0, false, TEXT, 0.9, Align::Left);
                y += 20.0;
            }
            y += 6.0;
        }
        primary(p, R::new(b.x, y, b.w, 40.0), &t!(format!("Kalan {} şarkıyı ekle", o.pending), format!("Add the remaining {} songs", o.pending)), Act::Resume);
        y += 50.0;
    }
    let mut buttons: Vec<(char, String, Act)> = Vec::new();
    if let Some(u) = o.list.as_ref().and_then(services::web) {
        buttons.push(('\u{E8A7}', t!("Listeyi aç", "Open playlist").into(), Act::OpenUrl(u)));
    }
    for (i, l) in o.links.iter().enumerate() {
        let label = if o.links.len() == 1 { t!("YouTube'da aç", "Open on YouTube").into() } else { t!(format!("{}. bölümü aç", i + 1), format!("Open part {}", i + 1)) };
        buttons.push(('\u{E8A7}', label, Act::OpenUrl(l.clone())));
    }
    if let Some(f) = &o.file {
        if matches!(app.target, Some(Target::Links(_))) {
            buttons.push(('\u{E8A7}', t!("Sayfayı aç", "Open page").into(), Act::OpenPath(f.clone())));
        }
        buttons.push(('\u{E838}', t!("Klasörde göster", "Show in folder").into(), Act::ShowPath(f.clone())));
    }
    let mut x = b.x;
    for (g, label, act) in buttons {
        let w = p.fonts.width(&label, 13.0, false) + 46.0;
        if x > b.x && x + w > b.right() {
            x = b.x;
            y += 40.0;
        }
        p.button(R::new(x, y, w, 32.0), Some(g), &label, act, true, false);
        x += w + 8.0;
    }
    if o.list.is_some() {
        let label = t!("Eşitli tut", "Keep in sync");
        let w = p.fonts.width(label, 13.0, false) + 46.0;
        p.toggle(b.right() - w, y + 3.0, label, app.synced.is_some(), Act::SyncThis);
    }
    y += 40.0;
    let mut list: Vec<String> = Vec::new();
    list.extend(app.source.as_ref().and_then(|(_, l)| l.note.clone()));
    if o.pending == 0 {
        list.extend(o.note.clone());
    }
    if o.pending > 0 && o.list.is_some() && app.synced.is_none() {
        list.push(t!("Pencereyi kapatacaksan \"Eşitli tut\"u aç: kalan şarkılar sonraki eşitlemelerde eklenir.", "If you are closing the window, turn on \"Keep in sync\": the remaining songs are added in later syncs.").into());
    }
    if !o.links.is_empty() {
        list.push(t!("Liste geçici: YouTube'da açıp \"Kaydet\" ile hesabına ekle. Bir bağlantı en çok 50 şarkı alır.", "The list is temporary: open it on YouTube and save it to your account. One link holds up to 50 songs.").into());
    }
    if matches!(app.target, Some(Target::Itunes(_))) {
        list.push(t!("iTunes'ta Dosya → Kitaplık → Çalma Listesini İçe Aktar ile bu dosyayı seç. Yalnız kitaplığındaki şarkılar gelir.", "In iTunes choose File → Library → Import Playlist and pick this file. Only songs in your library come across.").into());
    }
    if maybe > 0 {
        list.push(t!(format!("{maybe} şarkının eşleşmesi kesin değil (turuncu); satıra basıp bak."), format!("{maybe} matches are uncertain (orange); press a row to check.")));
    }
    notes(p, b, y, &list) + 6.0
}

fn ago(t: u64) -> String {
    match sync::now().saturating_sub(t) / 60 {
        _ if t == 0 => t!("Henüz çalışmadı", "Hasn't run yet").into(),
        0 => t!("Az önce", "Just now").into(),
        m if m < 60 => t!(format!("{m} dk önce"), format!("{m} min ago")),
        m if m < 48 * 60 => t!(format!("{} sa önce", m / 60), format!("{} h ago", m / 60)),
        m => t!(format!("{} gün önce", m / 1440), format!("{} days ago", m / 1440)),
    }
}

fn pairs(app: &mut App, p: P, b: R) {
    let label = t!("Yeni eşitleme", "New sync");
    let w = p.fonts.width(label, 13.0, false) + 46.0;
    p.button(R::new(b.x, b.y, w, 32.0), Some('\u{E710}'), label, Act::NewPair, !app.busy, false);
    if !app.pairs.is_empty() {
        let label = if app.busy { t!("Eşitleniyor…", "Syncing…") } else { t!("Şimdi eşitle", "Sync now") };
        let w2 = p.fonts.width(label, 13.0, false) + 46.0;
        p.button(R::new(b.x + w + 8.0, b.y, w2, 32.0), Some(SYNC), label, Act::SyncNow, !app.busy && app.pairs.iter().any(|x| x.on), false);
    }
    let area = R::new(b.x, b.y + 44.0, b.w, b.h - 44.0);
    if app.pairs.is_empty() {
        app.scroll_max = 0.0;
        center(p, area, t!("Eşitlenen liste yok. Eşitleme CarlUI çalışırken saatte bir kendiliğinden yapılır.", "No synced playlists. Syncing runs by itself every hour while CarlUI is running."));
        return;
    }
    scroll(app, p, area, app.pairs.len(), 76.0, |app, p, i, r| {
        let x = &app.pairs[i];
        let r = R::new(r.x, r.y, r.w, 68.0);
        p.card(r);
        let a = if x.on { 1.0 } else { 0.55 };
        let half = (r.w - 14.0 - 100.0 - 34.0) / 2.0;
        for (l, lx) in [(&x.a, r.x + 14.0), (&x.b, r.x + 14.0 + half + 34.0)] {
            brand::draw(p, l.service, R::new(lx, r.y + 12.0, 22.0, 22.0));
            p.text(&l.name, R::new(lx + 30.0, r.y + 12.0, half - 34.0, 22.0), 13.5, true, TEXT, 0.92 * a, Align::Left);
        }
        // Yazılabilen tarafa doğru ok.
        let arrow = if x.two_way() { '\u{E8AB}' } else if services::writable(&x.b) { '\u{E72A}' } else { '\u{E72B}' };
        p.glyph(arrow, R::new(r.x + 14.0 + half, r.y + 12.0, 26.0, 22.0), 12.0, TEXT, 0.6 * a);
        let (mut s, bad) = match &x.error {
            Some(e) => (format!("{} · {e}", ago(x.last)), true),
            None if x.last > 0 => (t!(format!("{} · {} eklendi", ago(x.last), x.added), format!("{} · {} added", ago(x.last), x.added)), false),
            None => (ago(x.last), false),
        };
        if !x.missing.is_empty() && !bad {
            s += &t!(format!(" · {} bulunamadı", x.missing.len()), format!(" · {} not found", x.missing.len()));
        }
        p.text(&s, R::new(r.x + 14.0, r.y + 40.0, r.w - 120.0, 18.0), 12.0, false, if bad { ORANGE } else { TEXT }, if bad { 0.95 } else { 0.6 }, Align::Left);
        p.switch(r.right() - 84.0, r.y + 25.0, x.on, true, Act::PairOn(i));
        icon_button(p, R::new(r.right() - 40.0, r.y + 20.0, 28.0, 28.0), '\u{E74D}', Act::PairDelete(i));
    });
}

fn setup(app: &App, p: P, b: R, s: Service) {
    let steps: Vec<&str> = match s {
        Service::Spotify => vec![
            t!("1. developer.spotify.com/dashboard'da bir uygulama oluştur (uygulama sahibinde Premium gerekir).", "1. Create an app at developer.spotify.com/dashboard (the app owner needs Premium)."),
            t!("2. Redirect URI olarak http://127.0.0.1:43821/callback ekle, \"Web API\"yi seç.", "2. Add http://127.0.0.1:43821/callback as the Redirect URI and select \"Web API\"."),
            t!("3. Client ID'yi yapıştırıp bağlan. Ayarlar'da zaten bağladıysan yalnız Bağlan'a bas: liste yazma izni eklenir.", "3. Paste the Client ID and connect. If it is already connected in Settings, just press Connect to add playlist editing."),
        ],
        Service::YouTube => vec![
            t!("1. console.cloud.google.com'da bir proje aç, \"YouTube Data API v3\"ü etkinleştir.", "1. Create a project at console.cloud.google.com and enable \"YouTube Data API v3\"."),
            t!("2. OAuth izin ekranını kur ve \"Production\"a al; \"Testing\"de bağlantı 7 günde düşer.", "2. Set up the OAuth consent screen and publish it to \"Production\"; in \"Testing\" the connection expires after 7 days."),
            t!("3. \"Desktop app\" türünde OAuth istemcisi oluştur, kimliğini ve sırrını yapıştır. Google günde yaklaşık 200 şarkı eklemeye izin verir.", "3. Create an OAuth client of type \"Desktop app\" and paste its ID and secret. Google allows about 200 added songs per day."),
        ],
        _ => vec![
            t!("Apple Music'e yazmak ücretli Apple Developer üyeliği ve Apple Music aboneliği ister. Üyeliğin yoksa bağlamadan da aktarabilirsin: şarkı bağlantıları sayfası hazırlanır.", "Writing to Apple Music needs a paid Apple Developer membership and an Apple Music subscription. Without them you can still transfer: you get a page of song links."),
            t!("Developer hesabında MusicKit anahtarı oluştur; Team ID, Key ID ve .p8 dosyasını gir.", "Create a MusicKit key in your developer account, then enter the Team ID, Key ID and .p8 file."),
        ],
    };
    let mut y = b.y;
    for t in steps {
        for l in wrap(t, b.w, |s| p.fonts.width(s, 13.0, false)) {
            p.text(&l, R::new(b.x, y, b.w, 20.0), 13.0, false, TEXT, 0.8, Align::Left);
            y += 20.0;
        }
        y += 6.0;
    }
    y += 4.0;
    let mut x = b.x;
    let mut small = |p: P, g: char, label: &str, act: Act| {
        let w = p.fonts.width(label, 13.0, false) + 46.0;
        p.button(R::new(x, y, w, 32.0), Some(g), label, act, true, false);
        x += w + 8.0;
    };
    let site = match s {
        Service::Spotify => "https://developer.spotify.com/dashboard",
        Service::YouTube => "https://console.cloud.google.com/apis/library/youtube.googleapis.com",
        _ => "https://developer.apple.com/account/resources/authkeys/list",
    };
    small(p, '\u{E8A7}', t!("Sayfayı aç", "Open site"), Act::OpenUrl(site.into()));
    match s {
        Service::Spotify => small(p, if app.copied { '\u{E73E}' } else { '\u{E8C8}' }, if app.copied { t!("Kopyalandı", "Copied") } else { t!("Redirect URI'yi kopyala", "Copy Redirect URI") }, Act::CopyRedirect),
        Service::Apple => small(p, if app.key.is_some() { '\u{E73E}' } else { '\u{E8E5}' }, if app.key.is_some() { t!(".p8 seçildi", ".p8 selected") } else { t!(".p8 dosyası seç", "Choose .p8 file") }, Act::PickKey),
        _ => {}
    }
    y += 44.0;
    let hints: &[&str] = match s {
        Service::Spotify => &["Client ID"],
        Service::YouTube => &["Client ID", "Client secret"],
        _ => &["Team ID", "Key ID"],
    };
    let fw = (b.w - 10.0 * (hints.len() - 1) as f32) / hints.len() as f32;
    for (i, h) in hints.iter().enumerate() {
        app.fields[i].paint(p, R::new(b.x + i as f32 * (fw + 10.0), y, fw, 34.0), app.focus == i, h, Act::Focus(i));
    }
    y += 46.0;
    let label = match (app.busy, app.is_connected(s)) {
        (true, _) => t!("Tarayıcıda onay bekleniyor…", "Waiting for approval in the browser…"),
        (_, true) => t!("Yeniden bağlan", "Reconnect"),
        _ => t!("Bağlan", "Connect"),
    };
    let w = p.fonts.width(label, 13.0, false) + 46.0;
    p.button(R::new(b.x, y, w, 34.0), Some('\u{E71B}'), label, Act::Connect, !app.busy, false);
    if app.busy {
        p.button(R::new(b.x + w + 8.0, y, 100.0, 34.0), None, t!("Vazgeç", "Cancel"), Act::Stop, true, false);
    } else if app.is_connected(s) && s != Service::Spotify {
        let l = t!("Bağlantıyı kes", "Disconnect");
        p.button(R::new(b.x + w + 8.0, y, p.fonts.width(l, 13.0, false) + 30.0, 34.0), None, l, Act::Disconnect, true, true);
    }
}
