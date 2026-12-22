//! Bu modül "birden çok monitörü, düğmeleriyle uğraşmadan ayarla" sorununu
//! çözüyor: her ekranın parlaklığı ve monitörün DDC/CI ile desteklediğini
//! bildirdiği ek ayarlar (karşıtlık, keskinlik, ses, renk modu).
//!
//! Değerler ayar dosyasında değil monitörün kendisinde durur. Okumak yavaştır
//! (yetenek listesi saniyeyi bulur): arka planda okunur, önce parlaklıklar
//! sonra ekler görünür. Yalnızca bu sayfa açılınca okunur; arama dizini için
//! sayfa görünmeden çizilirken monitörlere dokunulmaz.

use crate::{
    ui::{Flow, LeadRow, P},
    Act, App,
};
use carlui_core::displays::{self, Display, Feature, Level};
use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};
use windows::Win32::{Foundation::HWND, Graphics::Gdi::InvalidateRect};

#[derive(Default)]
struct State {
    /// Henüz okunmadıysa None.
    list: Option<Vec<Display>>,
    /// Ekran kimliği → ek ayarlar (okunduysa).
    extras: Option<HashMap<String, Vec<Feature>>>,
    busy: bool,
    /// Okuma sürerken yeniden istendi: Some(ekler de okunsun mu).
    again: Option<bool>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut s: MutexGuard<Option<State>> = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(s.get_or_insert_with(State::default))
}

/// Ekranları arka planda okur; `full` ise ek ayarları da. Pencere her adımda
/// yeniden çizilir. Okuma sürüyorsa bitince bir kez daha okunur.
pub fn load(hwnd: HWND, full: bool) {
    let start = with(|s| {
        if s.busy {
            s.again = Some(full || s.again == Some(true));
            return false;
        }
        s.busy = true;
        true
    });
    if !start {
        return;
    }
    let h = hwnd.0 as isize;
    let r = std::thread::Builder::new().name("displays".into()).spawn(move || {
        let mut full = full;
        loop {
            read(h, full);
            match with(|s| {
                s.busy = s.again.is_some();
                s.again.take()
            }) {
                Some(f) => full = f,
                None => break,
            }
        }
        redraw(h);
    });
    if r.is_err() {
        with(|s| s.busy = false);
    }
}

fn redraw(h: isize) {
    unsafe {
        let _ = InvalidateRect(HWND(h as _), None, false);
    }
}

fn read(h: isize, full: bool) {
    // Bekleyen yazma varken okunan değer eskidir.
    displays::finish(Duration::from_secs(2));
    let before = displays::writes();
    let list = displays::list();
    let ids: Vec<String> = list.iter().map(|d| d.id.clone()).collect();
    with(|s| {
        let same = s.list.as_ref().is_some_and(|l| l.iter().map(|d| &d.id).eq(ids.iter()));
        // Okurken kaydırıcı oynatıldıysa ekrandaki değer daha yenidir.
        if !same || displays::writes() == before {
            s.list = Some(list);
        }
    });
    redraw(h);
    if !full {
        return;
    }
    // Ekranlar ayrı hatlarda: ekler aynı anda okunur.
    let before = displays::writes();
    let found: HashMap<String, Vec<Feature>> = std::thread::scope(|t| {
        let jobs: Vec<_> = ids.iter().map(|id| (id, t.spawn(|| displays::features(id)))).collect();
        jobs.into_iter().map(|(id, j)| (id.clone(), j.join().unwrap_or_default())).collect()
    });
    with(|s| {
        let old = s.extras.take().unwrap_or_default();
        let fresh = displays::writes() == before;
        s.extras = Some(
            found
                .into_iter()
                .map(|(id, v)| match old.get(&id) {
                    // Hat meşgulse liste boş dönebilir; bilineni silme.
                    Some(o) if !o.is_empty() && (!fresh || v.is_empty()) => (id, o.clone()),
                    _ => (id, v),
                })
                .collect(),
        );
    });
}

/// Süren okumanın bitmesini bekler (sayfanın resmini çıkaran geliştirme aracı için).
pub fn wait(limit: Duration) {
    let end = Instant::now() + limit;
    while with(|s| s.busy) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Renk modu seçildi. Mod, monitörün karşıtlığını ve parlaklığını da
/// değiştirebilir: değerler ardından yeniden okunur.
pub fn set_mode(hwnd: HWND, id: &str, mode: u8) {
    store(id, displays::PRESET, mode as u32);
    displays::set(id, displays::PRESET, Level::Raw(mode as u32));
    load(hwnd, true);
}

/// Sayfanın gösterdiği ek ayar değerini değiştirir.
fn store(id: &str, code: u8, v: u32) {
    with(|s| {
        if let Some(x) = s.extras.as_mut().and_then(|e| e.get_mut(id)).and_then(|l| l.iter_mut().find(|x| x.code == code)) {
            x.cur = v;
        }
    });
}

fn percent(v: f32) -> String {
    let n = (v * 100.0).round() as i32;
    if carlui_core::lang::is_tr() {
        format!("%{n}")
    } else {
        format!("{n}%")
    }
}

/// VESA renk modu (0x14) değerinin adı.
fn mode_name(v: u8) -> String {
    match v {
        0x01 => "sRGB".into(),
        0x02 => t!("Doğal", "Native").into(),
        0x03 => "4000 K".into(),
        0x04 => "5000 K".into(),
        0x05 => "6500 K".into(),
        0x06 => "7500 K".into(),
        0x07 => "8200 K".into(),
        0x08 => "9300 K".into(),
        0x09 => "10000 K".into(),
        0x0A => "11500 K".into(),
        0x0B..=0x0D => format!("{} {}", t!("Özel", "Custom"), v - 0x0A),
        _ => format!("{} {v}", t!("Mod", "Mode")),
    }
}

pub fn paint(app: &App, p: &mut P, f: &mut Flow) {
    brightness(app, p, f);
    super::windows::paint(app, p, f);
}

/// Ekranların parlaklığı ve monitörlerin ek ayarları.
fn brightness(app: &App, p: &mut P, f: &mut Flow) {
    let (list, extras) = with(|s| (s.list.clone(), s.extras.clone()));
    if list.is_none() && app.page == super::Page::Display {
        load(app.hwnd, true);
    }
    f.section_info(
        p,
        t!("Parlaklık", "Brightness"),
        t!(
            "Her ekranın parlaklığı ayrı ayarlanır; aynı kaydırıcılar dock'taki ok panelinde de var. Monitör destekliyorsa karşıtlık, keskinlik, hoparlör sesi ve renk modu da altta çıkar. Değerler monitörün kendisinde saklanır.",
            "Each display's brightness is set separately; the same sliders are in the dock's arrow panel. If the monitor supports it, contrast, sharpness, speaker volume and color mode appear below. Values are stored in the monitor itself."
        ),
    );
    let Some(list) = list else {
        f.note(p, t!("Ekranlar okunuyor…", "Reading displays…"));
        return;
    };
    for (i, d) in list.iter().enumerate() {
        match d.brightness {
            Some(v) => {
                let id = d.id.clone();
                f.slider_live(p, &d.name, "", v, &percent(v), move |v| {
                    with(|s| {
                        if let Some(d) = s.list.as_mut().and_then(|l| l.get_mut(i)).filter(|d| d.id == id) {
                            d.brightness = Some(v);
                        }
                    });
                    displays::set(&id, displays::BRIGHTNESS, Level::Part(v));
                });
            }
            None => {
                f.row_sub(
                    p,
                    &d.name,
                    "",
                    t!("Bu ekran uzaktan ayarlanamıyor. Monitörün kendi menüsünde DDC/CI kapalıysa açın.", "This display can't be adjusted from the PC. If DDC/CI is off in the monitor's own menu, turn it on."),
                    None,
                    0.0,
                );
            }
        }
    }
    let Some(extras) = extras else {
        if list.iter().any(|d| d.brightness.is_some()) {
            f.note(p, t!("Monitörlerin ek ayarları okunuyor…", "Reading the monitors' extra settings…"));
        }
        return;
    };
    for d in &list {
        let Some(items) = extras.get(&d.id).filter(|v| !v.is_empty()) else { continue };
        f.section(p, &d.name);
        for x in items {
            feature(p, f, &d.id, x);
        }
    }
}

fn feature(p: &mut P, f: &mut Flow, id: &str, x: &Feature) {
    let label = match x.code {
        displays::CONTRAST => t!("Karşıtlık", "Contrast"),
        displays::SHARPNESS => t!("Keskinlik", "Sharpness"),
        displays::VOLUME => t!("Monitör hoparlörü", "Monitor speakers"),
        _ => t!("Renk modu", "Color mode"),
    };
    if x.code == displays::PRESET {
        // Dar pencereye de sığsın diye satır başına en çok dört seçenek.
        let names: Vec<(String, Act)> = x.allowed.iter().map(|&m| (mode_name(m), Act::ColorMode(id.to_string(), m))).collect();
        let items: Vec<(&str, Act)> = names.iter().map(|(n, a)| (n.as_str(), a.clone())).collect();
        let at = x.allowed.iter().position(|&m| m as u32 == x.cur);
        let rows: Vec<LeadRow> = items
            .chunks(4)
            .enumerate()
            .map(|(r, c)| LeadRow { each: 88.0, items: c, selected: at.and_then(|a| a.checked_sub(r * 4)).filter(|&a| a < c.len()).unwrap_or(usize::MAX), lead_w: &[] })
            .collect();
        f.choice_lead_rows(p, label, "", &rows, &|_, _, _, _| {});
        return;
    }
    let (max, code, id) = (x.max, x.code, id.to_string());
    // Az basamaklı ayarlarda (ör. keskinlik 0–4) yüzde yanıltıcı olur.
    let text = if max >= 50 { percent(x.cur as f32 / max as f32) } else { format!("{} / {max}", x.cur) };
    f.slider_live(p, label, "", x.cur as f32 / max as f32, &text, move |v| {
        let n = (v * max as f32).round() as u32;
        store(&id, code, n);
        displays::set(&id, code, Level::Raw(n));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_names_are_distinct() {
        let names: std::collections::HashSet<String> = (1..=0x0D).map(mode_name).collect();
        assert_eq!(names.len(), 0x0D);
    }
}