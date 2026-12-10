//! Liste ve geçmiş: `downloads.json` (İndirmeler uygulaması okur).

use super::*;
use carlui_dl::store::{self, Item, State};

static HISTORY: Mutex<Vec<Item>> = Mutex::new(Vec::new());
/// Son yazılan metin: değişmediyse diske dokunulmaz.
static LAST: Mutex<String> = Mutex::new(String::new());

fn state(j: &Job) -> State {
    match j.state.load(Ordering::Relaxed) {
        DONE => State::Done,
        FAILED => State::Failed,
        CANCELLED => State::Cancelled,
        PAUSED => State::Paused,
        _ if j.cancelling() => State::Cancelled,
        _ if j.paused() => State::Paused,
        _ => State::Running,
    }
}

pub(super) fn item(j: &Job) -> Item {
    let path = j.path.lock().ok().and_then(|p| p.clone()).or_else(|| j.target());
    Item {
        id: j.id,
        name: j.name(),
        url: j.url.clone(),
        path: path.map(|p| p.display().to_string()).unwrap_or_default(),
        total: j.total(),
        got: j.got(),
        speed: if j.paused() { 0.0 } else { j.ctl.speed() },
        conns: j.ctl.conns.load(Ordering::Relaxed),
        state: state(j),
        added: j.added,
        error: j.error.lock().map(|e| e.clone()).unwrap_or_default(),
    }
}

/// Açılışta: geçmişi okur, kimlik sayacını sürdürür. Yarıda kalanlar
/// (CarlUI kapanırken sürenler dahil) duraklatılmış olarak döner.
pub(super) fn load() -> Vec<Item> {
    let mut items = store::load();
    let next = items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
    NEXT_ID.fetch_max(next, Ordering::Relaxed);
    for i in items.iter_mut().filter(|i| i.state.live()) {
        i.state = State::Paused;
        i.speed = 0.0;
        i.conns = 0;
    }
    let live = items.iter().filter(|i| i.state.live()).cloned().collect();
    if let Ok(mut h) = HISTORY.lock() {
        *h = items;
    }
    live
}

pub(super) fn upsert(it: Item) {
    if let Ok(mut h) = HISTORY.lock() {
        match h.iter_mut().find(|x| x.id == it.id) {
            Some(x) => *x = it,
            None => h.push(it),
        }
    }
}

pub(super) fn get(id: u64) -> Option<Item> {
    HISTORY.lock().ok()?.iter().find(|x| x.id == id).cloned()
}

/// Kaydı siler; döner: silinen kayıt.
pub(super) fn remove(id: u64) -> Option<Item> {
    let mut h = HISTORY.lock().ok()?;
    let i = h.iter().position(|x| x.id == id)?;
    Some(h.remove(i))
}

/// Bitmiş kayıtları siler; döner: silinenler.
pub(super) fn clear() -> Vec<Item> {
    let Ok(mut h) = HISTORY.lock() else { return Vec::new() };
    let (live, gone): (Vec<_>, Vec<_>) = h.drain(..).partition(|x| x.state.live());
    *h = live;
    gone
}

/// Süren işleri kayda işler ve (değiştiyse) diske yazar.
pub(super) fn save() {
    for j in jobs().into_iter().filter(|j| !j.pending.load(Ordering::Relaxed)) {
        upsert(item(&j));
    }
    let items = match HISTORY.lock() {
        Ok(mut h) => {
            *h = store::trim(&h);
            h.clone()
        }
        Err(_) => return,
    };
    let text = serde_json::to_string(&items).unwrap_or_default();
    if let Ok(mut last) = LAST.lock() {
        if *last == text {
            return;
        }
        *last = text;
    }
    store::save(&items);
}

/// Bitmemiş bir kaydın yarım dosyası ve yan dosyası (kendi dosyalarımız).
pub(super) fn drop_part(it: &Item) {
    if it.state == State::Done || it.path.is_empty() {
        return;
    }
    let part = carlui_dl::names::part_of(std::path::Path::new(&it.path));
    let _ = std::fs::remove_file(&part);
    carlui_dl::side::remove(&part);
}
