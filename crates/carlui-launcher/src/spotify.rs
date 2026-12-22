//! Bu modül "Spotify'da şu şarkıyı çal" sorununu hesap bağlamadan çözüyor. Uygulama
//! kuruluysa arama adresiyle sonuçlar açılır, sonra ekran erişilebilirliğiyle
//! sonucun çal düğmesine basılır; düğme bulunamazsa sonuçlar ekranda kalır.
//! Uygulama yoksa tarayıcıda arama açılır, tarayıcıda otomatik çalma yoktur.
//! Spotify'ın resmi çalma arayüzü Premium ve kullanıcı girişi ister.
//!
//! Hesap bağlıysa ("sp <şarkı>", "sp @<liste>", sesli "Spotify'da … çal") önce
//! Web API denenir (`carlui_spotify`): pencere öne gelmeden çalar. Hesap bağlı
//! değilse ya da API başka bir nedenle başarısızsa yukarıdaki yol kullanılır.
//! Cihaz yoksa ya da sonuç bulunamadıysa yalnızca adada bildirim çıkar.
//!
//! Soloist kuruluysa ilk "sp" onu açar ve ses ondan çalar; "sp kapat" /
//! "sp close" kapatır, "sp aç" / "sp open" açar.

use crate::{
    actions, fuzzy,
    index::{self, App},
    search::{enc, norm, score, Act, Ctx, Icon, Item},
};
use carlui_spotify::{Error as SpErr, Playlist};
use std::time::{Duration, Instant};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::Com::*,
        UI::Accessibility::*,
    },
};

/// Sonuçların gelmesi için en uzun bekleme.
const WAIT_MAX: Duration = Duration::from_secs(8);
const WAIT_STEP: Duration = Duration::from_millis(600);
const PLAY_WORDS: &[&str] = &["play", "cal", "oynat"];

fn quoted(q: &str) -> String {
    enc(q).replace('+', "%20")
}

pub fn web_url(q: &str) -> String {
    format!("https://open.spotify.com/search/{}", quoted(q))
}

/// Bu sonuç düğmesi aranan şarkının çal düğmesi mi? Alt çubuktaki "Çal"
/// düğmesinin adında şarkı geçmez; ona basmak başka bir şeyi sürdürürdü.
fn pick(names: &[String], q: &str) -> Option<usize> {
    let q = norm(q);
    let words: Vec<&str> = q.split_whitespace().filter(|w| w.chars().count() >= 3).collect();
    names.iter().position(|n| {
        let n = norm(n);
        let mut parts = n.split(|c: char| !c.is_alphanumeric());
        parts.any(|p| PLAY_WORDS.iter().any(|w| p.starts_with(w))) && words.iter().any(|w| n.contains(w))
    })
}

fn press_result(hwnd: isize, q: &str) -> Result<bool> {
    unsafe {
        let ua: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let buttons = ua.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ButtonControlTypeId.0))?;
        let list = ua.ElementFromHandle(HWND(hwnd as _))?.FindAll(TreeScope_Descendants, &buttons)?;
        let names: Vec<String> = (0..list.Length()?).map(|i| list.GetElement(i).and_then(|e| e.CurrentName()).map(|n| n.to_string()).unwrap_or_default()).collect();
        let Some(i) = pick(&names, q) else { return Ok(false) };
        list.GetElement(i as i32)?.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?.Invoke()?;
        Ok(true)
    }
}

/// `app` Spotify masaüstü uygulamasıdır; `None` ise tarayıcıda aranır.
pub fn play(q: &str, app: Option<&App>) {
    let Some(app) = app else {
        actions::run(&Act::Open(web_url(q)));
        return;
    };
    actions::run(&Act::Open(format!("spotify:search:{}", quoted(q))));
    let t0 = Instant::now();
    while t0.elapsed() < WAIT_MAX {
        std::thread::sleep(WAIT_STEP);
        let run = index::running();
        let Some(w) = index::window_of(app, &run) else { continue };
        if press_result(w.hwnd, q).unwrap_or(false) {
            return;
        }
    }
    carlui_core::info!("asistan: Spotify çal düğmesi bulunamadı, sonuçlar açık kaldı");
}

const GLYPH: char = '\u{E8D6}';
const MAX_LISTS: usize = 8;

/// Spotify'da çalınacak şey.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sp {
    /// Aranıp ilk sonucu çalınacak şarkı.
    Track(String),
    /// Çalma listesi: `uri` biliniyorsa doğrudan, yoksa `query` adla eşleştirilir.
    List { query: String, uri: Option<String> },
    /// Soloist'i aç ("sp aç") ya da kapat ("sp kapat").
    Soloist(bool),
    /// Ses düzeyi ("sp ses 40", 0–100).
    Volume(u8),
    /// "sp stop" duraklatır (`false`), "sp start" kaldığı yerden sürdürür (`true`).
    Transport(bool),
    /// "sp ileri" sonraki (`true`), "sp geri" önceki (`false`) şarkıya geçer.
    Skip(bool),
}

impl Sp {
    fn query(&self) -> &str {
        match self {
            Sp::Track(q) | Sp::List { query: q, .. } => q,
            Sp::Soloist(_) | Sp::Volume(_) | Sp::Transport(_) | Sp::Skip(_) => "",
        }
    }
}

/// Adı aramaya en iyi uyan liste: önce arama puanı, sonra okunuş benzerliği.
fn best_list<'a>(lists: &'a [Playlist], q: &str) -> Option<&'a Playlist> {
    let nq = norm(q.trim());
    if nq.is_empty() {
        return None;
    }
    let by_score = lists.iter().map(|l| (score(&norm(&l.name), &nq), l)).filter(|(s, _)| *s > 0).max_by_key(|(s, _)| *s);
    if let Some((_, l)) = by_score {
        return Some(l);
    }
    // Okunuşu çok kısalan ("zzzz" → "s") arama her adın başına uyardı.
    if fuzzy::phon(&nq).chars().count() < 3 {
        return None;
    }
    let min = fuzzy::threshold(&nq);
    lists.iter().map(|l| (fuzzy::sim(&nq, &norm(&l.name)), l)).filter(|(s, _)| *s >= min).max_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, l)| l)
}

fn find_list(q: &str) -> std::result::Result<String, SpErr> {
    let lists = carlui_spotify::playlists(false)?;
    if let Some(l) = best_list(&lists, q) {
        return Ok(l.uri.clone());
    }
    // Liste yeni eklenmiş olabilir: bir kez taze çekip yeniden dene.
    let lists = carlui_spotify::playlists(true)?;
    best_list(&lists, q).map(|l| l.uri.clone()).ok_or(SpErr::NotFound)
}

fn via_api(sp: &Sp) -> std::result::Result<(), SpErr> {
    match sp {
        Sp::Track(q) => carlui_spotify::play_track(q).map(|t| carlui_core::info!("Spotify: çalıyor: {} — {}", t.name, t.artist)),
        Sp::List { uri: Some(uri), .. } => carlui_spotify::play_list(uri),
        Sp::List { query, uri: None } => carlui_spotify::play_list(&find_list(query)?),
        Sp::Volume(v) => carlui_spotify::set_volume(*v),
        Sp::Transport(true) => carlui_spotify::resume(),
        Sp::Transport(false) => carlui_spotify::pause().and_then(|on| if on { Ok(()) } else { Err(SpErr::NothingPlaying) }),
        Sp::Skip(next) => carlui_spotify::control(if *next { carlui_spotify::Control::Next } else { carlui_spotify::Control::Prev }),
        Sp::Soloist(_) => Ok(()),
    }
}

/// "sp aç" / "sp kapat"; dönen metin bildirimdir.
fn soloist(open: bool) -> String {
    use carlui_spotify::soloist;
    if !open {
        return if soloist::stop() { t!("Soloist kapatıldı.", "Soloist closed.") } else { t!("Soloist zaten kapalı.", "Soloist is already closed.") }.into();
    }
    match soloist::start() {
        Ok(true) => t!("Soloist açıldı.", "Soloist started.").into(),
        Ok(false) => t!("Soloist zaten açık.", "Soloist is already running.").into(),
        Err(e) => e.text(),
    }
}

/// Komut sözcükleri: önce arayüz dilindeki (öneri bu olur), sonra öteki dildeki.
fn words(open: bool) -> [&'static str; 2] {
    match (open, carlui_core::lang::is_tr()) {
        (true, true) => ["aç", "open"],
        (true, false) => ["open", "aç"],
        (false, true) => ["kapat", "close"],
        (false, false) => ["close", "kapat"],
    }
}

/// `rest` bir Soloist komutu mu? `(aç mı, tam mı)`. Tam değilse arayüz
/// dilindeki sözcüğün en az iki harflik başıdır (Tab ile tamamlanır).
fn command(rest: &str) -> Option<(bool, bool)> {
    let r = norm(rest.trim());
    if r.is_empty() {
        return None;
    }
    for open in [true, false] {
        if words(open).iter().any(|w| norm(w) == r) {
            return Some((open, true));
        }
    }
    [true, false].into_iter().find(|&open| r.chars().count() >= 2 && norm(words(open)[0]).starts_with(&r)).map(|open| (open, false))
}

/// "sp stop" / "sp start" ve eşanlamlıları (tam sözcük): `Some(sürdür mü)`.
fn transport(rest: &str) -> Option<bool> {
    match norm(rest.trim()).as_str() {
        "stop" | "pause" | "dur" | "durdur" | "duraklat" => Some(false),
        "start" | "resume" | "devam" | "surdur" | "sürdür" => Some(true),
        _ => None,
    }
}

fn transport_item(prefix: &str, rest: &str, resume: bool) -> Item {
    let (title, sub) = if resume {
        (t!("Spotify: kaldığı yerden sürdür", "Spotify: resume"), t!("Duraklatılan şarkı aynı yerden devam eder", "The paused song continues where it stopped"))
    } else {
        (t!("Spotify: duraklat", "Spotify: pause"), t!("\"sp start\" kaldığı yerden sürdürür", "\"sp start\" resumes where it left off"))
    };
    let mut it = Item::new(title, sub, Icon::Glyph(if resume { '\u{E768}' } else { '\u{E769}' }), Act::Spotify(Sp::Transport(resume)), "Spotify");
    it.complete = format!("{prefix}{}", rest.trim());
    it
}

/// "sp ileri" / "sp geri" ve eşanlamlıları (tam sözcük): `Some(sonraki mi)`.
fn skip(rest: &str) -> Option<bool> {
    let r = norm(rest.trim());
    let any = |l: &[&str]| l.iter().any(|w| norm(w) == r);
    if any(&["ileri", "sonraki", "next", "skip"]) {
        Some(true)
    } else if any(&["geri", "önceki", "onceki", "previous", "prev", "back"]) {
        Some(false)
    } else {
        None
    }
}

fn skip_item(prefix: &str, rest: &str, next: bool) -> Item {
    let (title, glyph) = if next {
        (t!("Spotify: sonraki şarkı", "Spotify: next song"), '\u{E893}')
    } else {
        (t!("Spotify: önceki şarkı", "Spotify: previous song"), '\u{E892}')
    };
    let mut it = Item::new(title, t!("Enter ile geç", "Enter to skip"), Icon::Glyph(glyph), Act::Spotify(Sp::Skip(next)), "Spotify");
    it.complete = format!("{prefix}{}", rest.trim());
    it
}

const VOLUME_WORDS:&[&str] = &["ses", "volume", "vol"];

fn volume_word() -> &'static str {
    if carlui_core::lang::is_tr() { "ses" } else { "volume" }
}

/// "ses 40" / "volume %40": `Some(Some(40))`; sayı yoksa ya da 0–100 dışındaysa
/// `Some(None)` (ipucu gösterilir); ses komutu değilse `None`.
fn volume(rest: &str) -> Option<Option<u8>> {
    let r = norm(rest.trim());
    let mut parts = r.split_whitespace();
    let w = parts.next()?;
    if !VOLUME_WORDS.contains(&w) {
        return None;
    }
    let n = parts.collect::<String>();
    let n = n.trim_matches('%');
    // "sp ses ver" bir şarkı aramasıdır.
    if !n.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(n.parse::<u8>().ok().filter(|v| *v <= 100))
}

fn command_item(prefix: &str, open: bool) -> Item {
    let (title, sub) = if open {
        (t!("Soloist'i aç", "Start Soloist"), t!("Arka plan oynatıcısı · ilk sp de açar", "Background player · the first sp starts it too"))
    } else {
        (t!("Soloist'i kapat", "Close Soloist"), t!("Arka plan oynatıcısını kapatır", "Stops the background player"))
    };
    let mut it = Item::new(title, sub, Icon::Glyph(GLYPH), Act::Spotify(Sp::Soloist(open)), "Spotify");
    it.complete = format!("{prefix}{}", words(open)[0]);
    it
}

/// Bildirim mi (yalnızca söylenir), yedek yol mu?
fn note_only(e: &SpErr) -> bool {
    matches!(e, SpErr::NoDevice | SpErr::NotFound)
}

/// Adada kısa bir bildirim gösterir.
pub fn note(body: &str) {
    let data = serde_json::json!({ "app": "Spotify", "title": "Spotify", "body": body });
    carlui_core::bus::BusClient::send_once(&carlui_core::bus::Event::Custom { name: "island-note".into(), data });
}

/// Çalar (engelleyici; yedek yol COM ister, STA iş parçacığından çağır). Hesap
/// bağlı değilse ya da API başarısızsa ekran erişilebilirliği yoluna düşer.
/// Dönen metin kullanıcıya söylenecek bildirimdir.
pub fn run(sp: &Sp) -> Option<String> {
    if let Sp::Soloist(open) = sp {
        return Some(soloist(*open));
    }
    let e = match via_api(sp) {
        Ok(()) => {
            return match sp {
                Sp::Volume(v) => Some(t!(format!("Spotify sesi %{v}"), format!("Spotify volume {v}%"))),
                _ => None,
            }
        }
        Err(e) => e,
    };
    // Ses düzeyinin yedek yolu yok; Soloist kuruluyken hesap bağlı değilse
    // masaüstü uygulamasını açmak yerine ne yapılacağı söylenir.
    let solo = carlui_spotify::soloist::enabled();
    if e == SpErr::NotConnected && (solo || matches!(sp, Sp::Volume(_) | Sp::Transport(_) | Sp::Skip(_))) {
        carlui_core::info!("Spotify: hesap bağlı değil");
        return Some(t!(
            "Spotify hesabı bağlı değil. Ayarlar › Arama ve pano › Spotify › Hesap'tan bağla.",
            "No Spotify account is connected. Connect it in Settings › Search and clipboard › Spotify › Account."
        ).into());
    }
    if let Sp::Volume(_) | Sp::Transport(_) | Sp::Skip(_) = sp {
        carlui_core::info!("Spotify ses/duraklat/geç: {e:?}");
        return Some(e.text());
    }
    // Soloist hataları ya da cihaz yokken masaüstü uygulamasını açmak RAM tasarrufunu bozar.
    if note_only(&e) || matches!(e, SpErr::Soloist(_) | SpErr::SoloistExpired | SpErr::NotPaired) {
        carlui_core::info!("Spotify: {e:?}");
        return Some(e.text());
    }
    if e != SpErr::NotConnected {
        carlui_core::warn!("Spotify API başarısız, eski yola dönülüyor: {e:?}");
    }
    let apps = index::cached();
    play(sp.query().trim_start_matches('@'), crate::voice::best_app("spotify", &apps).map(|(_, a)| a));
    None
}

/// `run`'u arka planda çalıştırır; bildirim varsa adaya gönderir.
pub fn spawn(sp: Sp) {
    std::thread::spawn(move || unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        if let Some(text) = run(&sp) {
            note(&text);
        }
        if com {
            CoUninitialize();
        }
    });
}

fn state_hint() -> &'static str {
    if carlui_spotify::connected() && carlui_spotify::soloist::enabled() {
        t!("Soloist ile arka planda çalar (Premium)", "Plays in the background via Soloist (Premium)")
    } else if carlui_spotify::connected() {
        t!("Arka planda çalar (Premium)", "Plays in the background (Premium)")
    } else if carlui_spotify::soloist::enabled() {
        t!("Hesap bağlı değil · Soloist için Ayarlar'dan bağla", "No account connected · connect it in Settings for Soloist")
    } else {
        t!("Hesap bağlı değil · Spotify'da aranır", "No account connected · searches in Spotify")
    }
}

/// Soloist kurulu ama hesap bağlı değil: çalma/ses satırları yerine Ayarlar'daki
/// Hesap bölümüne götüren satır gösterilir (sessizce çalmamak yerine).
fn connect_item(prefix: &str, rest: &str) -> Item {
    let exe = carlui_core::paths::sibling_exe("carlui-settings.exe").to_string_lossy().into_owned();
    let mut it = Item::new(
        t!("Spotify hesabı bağlı değil", "No Spotify account connected"),
        t!("Çalmak için önce bağla · Enter: Ayarlar › Arama ve pano › Spotify › Hesap", "Connect it to play · Enter: Settings › Search and clipboard › Spotify › Account"),
        Icon::Glyph(GLYPH),
        Act::Run { exe, args: format!("--jump search \"{}\"", t!("Hesap", "Account")) },
        "Spotify",
    );
    it.complete = format!("{prefix}{rest}");
    it
}

/// "sp" kısayolunun sonuçları. `prefix` Tab tamamlaması ("sp "), `rest` kalanı.
pub(crate) fn items(prefix: &str, rest: &str, cx: &Ctx) -> Vec<Item> {
    let g = Icon::Glyph(GLYPH);
    let rest = rest.trim();
    let no_account = carlui_spotify::soloist::enabled() && !carlui_spotify::connected();
    if rest.is_empty() {
        // Soloist kuruluyken masaüstü uygulaması hiç açılmaz.
        if no_account {
            let mut out = vec![connect_item(prefix, rest)];
            if !prefix.is_empty() {
                out.push(command_item(prefix, !carlui_spotify::soloist::running()));
            }
            return out;
        }
        if carlui_spotify::soloist::enabled() {
            let running = carlui_spotify::soloist::running();
            let mut out = vec![Item::new("Spotify", t!("Soloist · sp <şarkı> · sp @<liste> · sp ses <0–100>", "Soloist · sp <song> · sp @<playlist> · sp volume <0–100>"), g, Act::Spotify(Sp::Soloist(true)), "Kısayol")];
            if !prefix.is_empty() && running {
                out.push(command_item(prefix, false));
            }
            return out;
        }
        let act = match crate::voice::best_app("spotify", cx.apps) {
            Some((_, a)) => crate::search::app_item(a, cx.run).act,
            None => Act::Open("https://open.spotify.com".into()),
        };
        let mut out = vec![Item::new("Spotify", t!("sp <şarkı> · sp @<liste>", "sp <song> · sp @<playlist>"), g, act, "Kısayol")];
        if !prefix.is_empty() && carlui_spotify::soloist::enabled() {
            out.push(command_item(prefix, !carlui_spotify::soloist::running()));
        }
        return out;
    }
    if let Some(resume) = transport(rest) {
        return vec![if carlui_spotify::connected() { transport_item(prefix, rest, resume) } else { connect_item(prefix, rest) }];
    }
    if let Some(next) = skip(rest) {
        return vec![if carlui_spotify::connected() { skip_item(prefix, rest, next) } else { connect_item(prefix, rest) }];
    }
    if let Some(v) = volume(rest) {
        if v.is_some() && !carlui_spotify::connected() {
            return vec![connect_item(prefix, rest)];
        }
        let mut it = match v {
            Some(v) => Item::new(t!(format!("Spotify sesi: %{v}"), format!("Spotify volume: {v}%")), t!("Enter ile ayarla", "Enter to set"), g, Act::Spotify(Sp::Volume(v)), "Spotify"),
            None => {
                // Örnek yerine şu anki ses düzeyi; bilinmiyorsa örnek kalır.
                let now = if carlui_spotify::connected() {
                    let wake = cx.wake.clone();
                    carlui_spotify::prefetch_volume(move || wake());
                    carlui_spotify::volume_cached().flatten()
                } else {
                    None
                };
                let hint = match now {
                    Some(p) => t!(format!("Şu an %{p}"), format!("Now {p}%")),
                    None => t!("ör. sp ses 40", "e.g. sp volume 40").to_string(),
                };
                Item::new(t!("Spotify sesi: 0–100 arası bir sayı yaz", "Spotify volume: type a number 0–100"), hint, g, Act::Pending, "Spotify")
            }
        };
        it.complete = format!("{prefix}{} ", volume_word());
        return vec![it];
    }
    let Some(list) = rest.strip_prefix('@') else {
        let track = if no_account { connect_item(prefix, rest) } else { Item::new(t!(format!("Spotify'da çal: {rest}"), format!("Play on Spotify: {rest}")), state_hint(), g, Act::Spotify(Sp::Track(rest.into())), "Spotify") };
        return match command(rest).filter(|_| carlui_spotify::soloist::enabled()) {
            Some((open, true)) => vec![command_item(prefix, open)],
            Some((open, false)) => vec![command_item(prefix, open), track],
            None => vec![track],
        };
    };
    let q = list.trim();
    let mut out = Vec::new();
    let mut failed = None;
    if carlui_spotify::connected() {
        let wake = cx.wake.clone();
        carlui_spotify::prefetch(move || wake());
        match carlui_spotify::playlists_cached() {
            Some(lists) => {
                let nq = norm(q);
                let mut ranked: Vec<(i32, &Playlist)> = lists.iter().map(|l| (if nq.is_empty() { 1 } else { score(&norm(&l.name), &nq) }, l)).filter(|(s, _)| *s > 0).collect();
                ranked.sort_by_key(|r| std::cmp::Reverse(r.0));
                for (_, l) in ranked.into_iter().take(MAX_LISTS) {
                    let mut it = Item::new(l.name.clone(), t!("Çalma listesi · Enter ile çal", "Playlist · Enter to play"), g.clone(), Act::Spotify(Sp::List { query: l.name.clone(), uri: Some(l.uri.clone()) }), "Spotify");
                    it.complete = format!("{prefix}@{}", l.name);
                    out.push(it);
                }
            }
            None if carlui_spotify::loading() => out.push(Item::new(t!("Çalma listeleri alınıyor…", "Fetching playlists…"), "Spotify", g.clone(), Act::Pending, "Spotify")),
            None => failed = carlui_spotify::playlists_error(),
        }
    }
    if !q.is_empty() && out.is_empty() && no_account {
        out.push(connect_item(prefix, rest));
    } else if !q.is_empty() && out.is_empty() {
        out.push(Item::new(t!(format!("Spotify listesi çal: {q}"), format!("Play Spotify playlist: {q}")), state_hint(), g, Act::Spotify(Sp::List { query: q.into(), uri: None }), "Spotify"));
    }
    if let Some(e) = failed {
        out.push(error_item(&e));
    }
    out
}

/// Çalma listeleri alınamadığında nedeni gösteren satır.
fn error_item(e: &SpErr) -> Item {
    Item::new(t!("Çalma listeleri alınamadı", "Couldn't get your playlists"), format!("{} {}", e.text(), t!("Biraz sonra yeniden yaz.", "Type it again shortly.")), Icon::Glyph(GLYPH), Act::Pending, "Spotify")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn picks_the_result_not_the_player_bar() {
        assert_eq!(pick(&names(&["Çal", "Sonraki", "Kuzu Kuzu şarkısını çal"]), "tarkan kuzu kuzu"), Some(2));
        assert_eq!(pick(&names(&["Play", "Play Shape of You by Ed Sheeran"]), "shape of you"), Some(1));
        assert_eq!(pick(&names(&["Play", "Next", "Home"]), "shape of you"), None);
        assert_eq!(pick(&names(&["Shape of You", "Beğen"]), "shape of you"), None);
    }

    fn pl(name: &str) -> Playlist {
        Playlist { name: name.into(), uri: format!("spotify:playlist:{}", name.len()) }
    }

    #[test]
    fn matches_playlists() {
        let l = vec![pl("Sabah Kahvesi"), pl("Rock Klasikleri"), pl("Çalışma")];
        assert_eq!(best_list(&l, "rock").map(|p| p.name.as_str()), Some("Rock Klasikleri"));
        assert_eq!(best_list(&l, "calisma").map(|p| p.name.as_str()), Some("Çalışma"));
        assert_eq!(best_list(&l, "SABAH").map(|p| p.name.as_str()), Some("Sabah Kahvesi"));
        assert_eq!(best_list(&l, "rok klasikleri").map(|p| p.name.as_str()), Some("Rock Klasikleri"));
        assert_eq!(best_list(&l, "zzzz"), None);
        assert_eq!(best_list(&l, "  "), None);
    }

    #[test]
    fn sp_items() {
        use crate::{currency::Rates, files::Files};
        use carlui_core::config::LauncherConfig;
        use std::{collections::HashMap, sync::Arc};
        let (cfg, files, rates, usage) = (LauncherConfig::default(), Files::default(), Rates::default(), HashMap::new());
        let cx = Ctx { apps: &[], run: &[], usage: &usage, files: &files, rates: &rates, cfg: &cfg, wake: Arc::new(|| {}) };
        // Soloist bu makinede kuruluysa ikinci satır "Soloist'i aç/kapat" olur.
        let v = items("sp ", "", &cx);
        if carlui_spotify::soloist::enabled() {
            // Soloist kuruluyken masaüstü uygulaması açılmaz.
            assert!(!matches!(v[0].act, Act::Open(_) | Act::App { .. }));
        } else {
            assert_eq!(v.len(), 1);
            assert_eq!(v[0].act, Act::Open("https://open.spotify.com".into()));
        }
        let v = items("sp ", " duman bu akşam ", &cx);
        // Soloist kurulu ama hesap bağlı değilse satır Ayarlar'a götürür.
        if carlui_spotify::soloist::enabled() && !carlui_spotify::connected() {
            assert!(matches!(&v[0].act, Act::Run { args, .. } if args.starts_with("--jump search")));
        } else {
            assert_eq!(v[0].act, Act::Spotify(Sp::Track("duman bu akşam".into())));
        }
        assert_eq!(Sp::List { query: "@x".into(), uri: None }.query(), "@x");
    }

    #[test]
    fn liste_hatasi_gosterilir() {
        let it = error_item(&SpErr::Api(503, String::new()));
        assert!(it.sub.contains("503"), "{}", it.sub);
        assert_eq!(it.act, Act::Pending);
    }

    #[test]
    fn soloist_komutlari() {
        // Tam sözcük iki dilde de; yarım sözcük yalnız arayüz dilinde önerilir.
        for (w, want) in [("kapat", false), ("CLOSE", false), ("aç", true), ("ac", true), ("open", true)] {
            assert_eq!(command(w), Some((want, true)), "{w}");
        }
        assert_eq!(command("x"), None);
        assert_eq!(command("k"), None);
        assert_eq!(command("duman"), None);
        let close = words(false)[0];
        let part: String = close.chars().take(3).collect();
        assert_eq!(command(&part), Some((false, false)));
        assert_eq!(command_item("sp ", false).complete, format!("sp {close}"));
        assert_eq!(command_item("sp ", true).act, Act::Spotify(Sp::Soloist(true)));
    }

    #[test]
    fn duraklat_surdur() {
        for (w, want) in [("stop", false), ("STOP", false), ("dur", false), ("pause", false), ("start", true), ("devam", true), ("sürdür", true), ("resume", true)] {
            assert_eq!(transport(w), Some(want), "{w}");
        }
        assert_eq!(transport("stop the war"), None);
        assert_eq!(transport("duman"), None);
        assert_eq!(transport_item("sp ", "stop", false).act, Act::Spotify(Sp::Transport(false)));
    }

    #[test]
    fn ileri_geri() {
        for (w, want) in [("ileri", true), ("İleri", true), ("sonraki", true), ("next", true), ("geri", false), ("önceki", false), ("onceki", false), ("ÖNCEKİ", false), ("prev", false)] {
            assert_eq!(skip(w), Some(want), "{w}");
        }
        // Birden çok sözcük şarkı aramasıdır.
        assert_eq!(skip("geri dön"), None);
        assert_eq!(skip("back in black"), None);
        assert_eq!(skip(""), None);
        assert_eq!(skip_item("sp ", "geri", false).act, Act::Spotify(Sp::Skip(false)));
    }

    #[test]
    fn ses_komutu() {
        assert_eq!(volume("ses 40"), Some(Some(40)));
        assert_eq!(volume("Volume %75"), Some(Some(75)));
        assert_eq!(volume("vol 100%"), Some(Some(100)));
        assert_eq!(volume("ses"), Some(None));
        assert_eq!(volume("ses 150"), Some(None));
        assert_eq!(volume("sezen aksu"), None);
        assert_eq!(volume("ses ver"), None);
        assert_eq!(volume("duman"), None);
    }

    #[test]
    fn builds_addresses() {
        assert_eq!(web_url("duman bu akşam"), format!("https://open.spotify.com/search/{}", enc("duman bu akşam").replace('+', "%20")));
        assert!(!web_url("a b").contains('+'));
    }
}
