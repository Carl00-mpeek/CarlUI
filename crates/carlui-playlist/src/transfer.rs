//! Aktarım: her şarkının hedefteki karşılığı bulunur, sonra hedefe yazılır.
//! Arama birkaç iş parçacığında yürür; ilerleme `Progress` üstünden izlenir.

use crate::{
    export, itunes,
    matching::{best, SURE},
    model::{List, ListRef, Service, Track},
    net::{msg, Stop},
    services, youtube,
};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Mutex,
    },
};

/// Art arda bu kadar arama hata verirse iş durur (ağ kesik ya da servis kapalı).
const MAX_FAILS: usize = 6;

/// Bulunanlar nereye yazılır?
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// Bağlı hesapta yeni liste.
    Account(Service),
    /// Hesaptaki var olan liste; içindeki şarkılar yeniden eklenmez.
    Into(ListRef),
    /// YouTube'un hesapsız geçici listeleri.
    Quick,
    /// Bağlantıların HTML sayfası.
    Links(Service),
    /// iTunes için içe aktarma dosyası; kitaplığın XML'i.
    Itunes(PathBuf),
}

impl Target {
    pub fn service(&self) -> Service {
        match self {
            Target::Account(s) | Target::Links(s) => *s,
            Target::Into(l) => l.service,
            Target::Quick => Service::YouTube,
            Target::Itunes(_) => Service::Itunes,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mark {
    #[default]
    Wait,
    Sure,
    /// Bulundu ama emin değil: kullanıcı bakmalı.
    Maybe,
    /// Hedef listede zaten var.
    There,
    Missing,
    Failed,
}

#[derive(Clone, Debug, Default)]
pub struct Row {
    pub want: String,
    pub hit: Option<Track>,
    pub mark: Mark,
}

#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub added: usize,
    pub list: Option<ListRef>,
    pub links: Vec<String>,
    pub file: Option<PathBuf>,
    /// Bulunduğu hâlde yazılamayan (kota bitti ya da durduruldu).
    pub pending: usize,
    pub note: Option<String>,
    /// Eşitleme bu aktarımdan sürerse işlenmiş sayılacak şarkılar.
    pub seen_a: Vec<String>,
    pub seen_b: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    Matching,
    Adding,
}

#[derive(Default)]
pub struct Progress {
    pub phase: Phase,
    pub done: usize,
    pub rows: Vec<Row>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn workers(s: Service) -> usize {
    match s {
        Service::Deezer => 4,
        Service::Spotify => 2,
        // YouTube sık istekte aramayı engeller.
        _ => 1,
    }
}

/// `p` her adımda güncellenir, ardından `on` çağrılır.
pub fn run(list: &List, name: &str, target: &Target, p: &Mutex<Progress>, cancel: &AtomicBool, on: &(dyn Fn() + Sync)) -> Result<Outcome, Stop> {
    *lock(p) = Progress { rows: list.tracks.iter().map(|t| Row { want: t.label(), ..Default::default() }).collect(), ..Default::default() };
    let service = target.service();
    let lib = match target {
        Target::Itunes(f) => Some(itunes::load(f)?),
        _ => None,
    };
    let library = lib.as_ref().map(itunes::library).unwrap_or_default();
    let there = match target {
        Target::Into(l) => services::read(l, &mut |_| !cancel.load(Ordering::Relaxed))?.tracks,
        _ => Vec::new(),
    };
    match_all(&list.tracks, service, &library, &there, p, cancel, on)?;

    let rows = {
        let mut g = lock(p);
        g.phase = Phase::Adding;
        g.done = 0;
        g.rows.clone()
    };
    on();
    let hits = to_add(&rows);
    let already = rows.iter().any(|r| r.mark == Mark::There);
    let missing: Vec<String> = rows.iter().filter(|r| r.mark == Mark::Missing).map(|r| r.want.clone()).collect();
    if hits.is_empty() && !already {
        return msg(t!("Hiçbir şarkı hedefte bulunamadı.", "None of the songs were found on the target."));
    }
    let ids: Vec<String> = hits.iter().map(|(_, h)| h.id.clone()).collect();
    let mut out = Outcome { added: ids.len(), ..Default::default() };
    match target {
        Target::Quick => out.links = youtube::quick_links(&ids),
        Target::Links(s) => {
            let t: Vec<Track> = hits.into_iter().map(|(_, h)| h).collect();
            out.file = Some(export::save(name, "html", &export::html(name, *s, &t, &missing))?);
        }
        Target::Itunes(_) => {
            let Some(lib) = &lib else { return msg("iTunes") };
            out.file = Some(export::save(name, "xml", &itunes::playlist_xml(lib, name, &ids))?);
        }
        Target::Account(_) | Target::Into(_) => {
            let l = match target {
                Target::Into(l) => l.clone(),
                _ => services::create(service, name)?,
            };
            // Bulunamayanlar da işlenmiştir: eşitleme onları her seferinde yeniden aramasın.
            for (r, t) in rows.iter().zip(&list.tracks) {
                if matches!(r.mark, Mark::Missing | Mark::There) {
                    out.seen_a.push(t.key());
                    out.seen_b.extend(r.hit.as_ref().map(Track::key));
                }
            }
            out.added = 0;
            out.pending = hits.len();
            out.list = Some(l);
            fill(list, &hits, &mut out, p, cancel, on);
        }
    }
    Ok(out)
}

/// Yarım kalan aktarımı aynı listede, yeniden aramadan sürdürür.
pub fn resume(list: &List, mut out: Outcome, p: &Mutex<Progress>, cancel: &AtomicBool, on: &(dyn Fn() + Sync)) -> Outcome {
    let hits = to_add(&lock(p).rows);
    out.note = None;
    fill(list, &hits, &mut out, p, cancel, on);
    out
}

/// Hedefe eklenecek satırlar (sıra numarası ve bulunan şarkı).
fn to_add(rows: &[Row]) -> Vec<(usize, Track)> {
    rows.iter().enumerate().filter(|(_, r)| r.mark != Mark::There).filter_map(|(i, r)| r.hit.clone().map(|h| (i, h))).collect()
}

/// `hits`in son `out.pending` tanesini `out.list`'e ekler; durursa nedeni `out.note`'tadır.
fn fill(list: &List, hits: &[(usize, Track)], out: &mut Outcome, p: &Mutex<Progress>, cancel: &AtomicBool, on: &(dyn Fn() + Sync)) {
    let Some(l) = out.list.clone() else { return };
    fill_with(list, hits, out, p, cancel, on, services::batch(l.service), &|ids| services::add(&l, ids));
}

#[allow(clippy::too_many_arguments)]
fn fill_with(list: &List, hits: &[(usize, Track)], out: &mut Outcome, p: &Mutex<Progress>, cancel: &AtomicBool, on: &(dyn Fn() + Sync), batch: usize, add: &dyn Fn(&[String]) -> Result<usize, Stop>) {
    let mut sent = hits.len().saturating_sub(out.pending);
    let before = out.added;
    let show = |n: usize| {
        lock(p).done = n;
        on();
    };
    show(sent);
    for part in hits[sent..].chunks(batch) {
        let ids: Vec<String> = part.iter().map(|(_, h)| h.id.clone()).collect();
        let r = if cancel.load(Ordering::Relaxed) { Err(Stop::Cancelled) } else { add(&ids) };
        match r {
            Ok(n) => out.added += n,
            Err(e) => {
                out.note = Some(e.text());
                break;
            }
        }
        sent += part.len();
        out.seen_a.extend(part.iter().map(|(i, _)| list.tracks[*i].key()));
        out.seen_b.extend(part.iter().map(|(_, h)| h.key()));
        show(sent);
    }
    out.pending = hits.len() - sent;
    if let Some(l) = &mut out.list {
        l.count = Some(l.count.unwrap_or(0) + (out.added - before) as u32);
    }
}
#[allow(clippy::too_many_arguments)]
fn match_all(tracks: &[Track], service: Service, library: &[Track], there: &[Track], p: &Mutex<Progress>, cancel: &AtomicBool, on: &(dyn Fn() + Sync)) -> Result<(), Stop> {
    let next = AtomicUsize::new(0);
    let fails = AtomicUsize::new(0);
    let fatal: Mutex<Option<Stop>> = Mutex::new(None);
    std::thread::scope(|s| {
        for _ in 0..workers(service).min(tracks.len().max(1)) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= tracks.len() || lock(&fatal).is_some() {
                    return;
                }
                if cancel.load(Ordering::Relaxed) {
                    lock(&fatal).get_or_insert(Stop::Cancelled);
                    return;
                }
                let in_list = best(&tracks[i], there).filter(|(_, s)| *s >= SURE);
                let found = match in_list {
                    Some(h) => Ok(Some(h)),
                    None => services::find(service, &tracks[i], library),
                };
                let (hit, mark) = match found {
                    Ok(r) => {
                        fails.store(0, Ordering::Relaxed);
                        match r {
                            Some((t, _)) if there.iter().any(|x| x.key() == t.key()) => (Some(t), Mark::There),
                            Some((t, s)) => (Some(t), if s >= SURE { Mark::Sure } else { Mark::Maybe }),
                            None => (None, Mark::Missing),
                        }
                    }
                    Err(Stop::Msg(m)) if fails.fetch_add(1, Ordering::Relaxed) + 1 < MAX_FAILS => {
                        warn!("arama: {m}");
                        (None, Mark::Failed)
                    }
                    Err(e) => {
                        lock(&fatal).get_or_insert(e);
                        return;
                    }
                };
                {
                    let mut g = lock(p);
                    g.done += 1;
                    if let Some(r) = g.rows.get_mut(i) {
                        r.hit = hit;
                        r.mark = mark;
                    }
                }
                on();
            });
        }
    });
    let stop = lock(&fatal).take();
    stop.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ağsız uçtan uca: kitaplık dosyasından iTunes hedefi.
    #[test]
    fn itunes_hedefi_kitaplikta_olani_yazar() {
        let lib = r#"<plist version="1.0"><dict><key>Tracks</key><dict>
<key>1</key><dict><key>Track ID</key><integer>1</integer><key>Name</key><string>One</string><key>Artist</key><string>Metallica</string><key>Total Time</key><integer>446000</integer></dict>
</dict></dict></plist>"#;
        let f = std::env::temp_dir().join(format!("carlui-plist-{}.xml", std::process::id()));
        std::fs::write(&f, lib).unwrap();
        let t = |title: &str, artist: &str| Track { title: title.into(), artists: vec![artist.into()], ..Default::default() };
        let tracks = vec![t("One", "Metallica"), t("Dudu", "Tarkan")];
        let library = itunes::library(&itunes::load(&f).unwrap());
        let p = Mutex::new(Progress { rows: vec![Row::default(), Row::default()], ..Default::default() });
        match_all(&tracks, Service::Itunes, &library, &[], &p, &AtomicBool::new(false), &|| {}).unwrap();
        let g = lock(&p);
        assert_eq!((g.done, g.rows[0].mark, g.rows[1].mark), (2, Mark::Sure, Mark::Missing));
        drop(g);
        // Hedef listede olan şarkı aranmaz ve eklenmez.
        match_all(&tracks[..1], Service::Itunes, &[], &tracks[..1], &p, &AtomicBool::new(false), &|| {}).unwrap();
        assert_eq!(lock(&p).rows[0].mark, Mark::There);
        assert!(to_add(&lock(&p).rows).is_empty());
        assert_eq!(match_all(&tracks, Service::Itunes, &library, &[], &p, &AtomicBool::new(true), &|| {}), Err(Stop::Cancelled));
        let _ = std::fs::remove_file(f);
    }

    /// Kota ortada biter; devam edince yalnız kalanlar, birer kez eklenir.
    #[test]
    fn kalandan_surer() {
        let t = |i: usize| Track { id: format!("k{i}"), title: format!("S{i}"), ..Default::default() };
        let list = List { tracks: (0..5).map(t).collect(), ..Default::default() };
        let hits: Vec<(usize, Track)> = (0..5).map(|i| (i, Track { id: format!("h{i}"), ..Default::default() })).collect();
        let l = ListRef { service: Service::YouTube, id: "L".into(), name: String::new(), count: Some(0), own: true };
        let mut out = Outcome { list: Some(l), pending: 5, ..Default::default() };
        let (p, no) = (Mutex::new(Progress::default()), AtomicBool::new(false));
        let got = Mutex::new(Vec::new());
        let room = AtomicUsize::new(2);
        let add = |ids: &[String]| {
            if lock(&got).len() >= room.load(Ordering::Relaxed) {
                return Err(Stop::Quota);
            }
            lock(&got).extend_from_slice(ids);
            Ok(ids.len())
        };
        fill_with(&list, &hits, &mut out, &p, &no, &|| {}, 1, &add);
        assert_eq!((out.added, out.pending, out.note.is_some()), (2, 3, true));
        room.store(9, Ordering::Relaxed);
        out.note = None;
        fill_with(&list, &hits, &mut out, &p, &no, &|| {}, 1, &add);
        assert_eq!((out.added, out.pending, out.seen_a.len(), lock(&p).done), (5, 0, 5, 5));
        assert_eq!(out.list.unwrap().count, Some(5));
        assert_eq!(*lock(&got), ["h0", "h1", "h2", "h3", "h4"]);
    }
}