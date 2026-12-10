//! Tek bağlantı: tablodan parça alır, `Range` ile ister, yanıtı doğrular,
//! baytları dosyadaki yerine yazar. Parça bitince yenisini (ya da başka
//! bağlantının yarısını) alır.
//!
//! Güvenlik: her yanıtta 206, `Content-Range` başlangıcı ve toplamı, ETag
//! denetlenir. Uymazsa hiçbir bayt yazılmaz; indirme ya tek bağlantıya düşer
//! ya da baştan başlar. Sunucu 429/503 ile "yavaşla" derse bu bağlantı
//! parçasını bırakıp kapanır (bağlantı sayısı kendiliğinden azalır).

use super::{nap, Ctl, Stop, BUF, RETRIES};
use crate::{
    http::{self, Fail},
    probe::{content_range_start, content_range_total, Info},
    segments::Table,
};
use std::{
    os::windows::fs::FileExt,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    },
};
use windows::Win32::Networking::WinHttp::WINHTTP_QUERY_CONTENT_RANGE;

pub(super) struct Job<'a> {
    pub info: &'a Info,
    pub file: &'a std::fs::File,
    pub table: &'a Mutex<Table>,
    pub stop: &'a Mutex<Option<Stop>>,
    pub alive: &'a AtomicUsize,
    pub ctl: &'a Ctl,
}

/// Bir akışın neden bittiği.
enum Cut {
    /// Yeniden denenebilir ağ hatası.
    Net(String),
    /// Sunucu çok bağlantıdan şikâyetçi.
    Busy,
    /// Tüm indirme durmalı.
    Stop(Stop),
    /// Kullanıcı durdurdu ya da başka bağlantı indirmeyi durdurdu.
    Halt,
    /// İstenenden fazla bağlantı var: bu kapansın.
    Shed,
}

/// Bağlantı sayacı: akış açıkken artı bir.
struct Open<'a>(&'a Ctl);

impl<'a> Open<'a> {
    fn new(ctl: &'a Ctl) -> Self {
        ctl.conns.fetch_add(1, Ordering::Relaxed);
        Open(ctl)
    }
}

impl Drop for Open<'_> {
    fn drop(&mut self) {
        self.0.conns.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Job<'_> {
    pub fn run(&self) {
        loop {
            let claimed = {
                let Ok(mut t) = self.table.lock() else { return self.leave() };
                let c = if self.halted() || self.too_many() { None } else { t.claim() };
                if c.is_none() {
                    // Tablo kilitliyken çıkılır: bırakılan parça sahipsiz kalmasın.
                    self.alive.fetch_sub(1, Ordering::Relaxed);
                    return;
                }
                c
            };
            let Some(i) = claimed else { return };
            if !self.segment(i) {
                return;
            }
        }
    }

    /// İstenenden fazla bağlantı açık (ayardan azaltıldı ya da sunucu reddetti).
    fn too_many(&self) -> bool {
        self.alive.load(Ordering::Relaxed) > self.ctl.want()
    }

    /// Sunucu fazla bağlantıyı reddetti: 8'in üstündeyse 8'e, değilse bir eksiğe in.
    fn back_off(&self) {
        let alive = self.alive.load(Ordering::Relaxed);
        let want = if alive > super::FALLBACK { super::FALLBACK } else { alive.saturating_sub(1).max(1) };
        if want < self.ctl.want() {
            info!("sunucu {alive} bağlantıyı kabul etmedi; {want} bağlantıya iniliyor");
            self.ctl.want.store(want, Ordering::Relaxed);
        }
    }

    fn leave(&self) {
        self.alive.fetch_sub(1, Ordering::Relaxed);
    }

    fn halted(&self) -> bool {
        self.ctl.stopped() || self.stop.lock().map(|s| s.is_some()).unwrap_or(true)
    }

    fn abort(&self, s: Stop) {
        if let Ok(mut g) = self.stop.lock() {
            if g.is_none() {
                *g = Some(s);
            }
        }
    }

    /// Bırakır ve çıkar (tablo kilidinde).
    fn release_and_leave(&self, i: usize) {
        if let Ok(mut t) = self.table.lock() {
            t.release(i);
            self.alive.fetch_sub(1, Ordering::Relaxed);
        } else {
            self.leave();
        }
    }

    /// Parçayı bitirir. `false` = bu bağlantı kapandı (sayaçtan düşüldü).
    fn segment(&self, i: usize) -> bool {
        let mut tries = 0u32;
        loop {
            let Some((from, end)) = self.table.lock().ok().map(|t| t.range(i)) else {
                self.leave();
                return false;
            };
            if from >= end {
                return true;
            }
            let cut = match self.stream(i, from, end) {
                Ok(()) => return true,
                Err(c) => c,
            };
            let moved = self.table.lock().map(|t| t.range(i).0 > from).unwrap_or(false);
            if moved {
                tries = 0;
            }
            match cut {
                Cut::Halt => {
                    self.release_and_leave(i);
                    return false;
                }
                Cut::Shed => {
                    // Fazla bağlantı: parça bırakılır, başka bağlantı sürdürür.
                    if let Ok(mut t) = self.table.lock() {
                        if self.alive.load(Ordering::Relaxed) > 1 {
                            t.release(i);
                            self.alive.fetch_sub(1, Ordering::Relaxed);
                            return false;
                        }
                    }
                }
                Cut::Stop(s) => {
                    self.abort(s);
                    self.release_and_leave(i);
                    return false;
                }
                Cut::Busy => {
                    // Başka bağlantı varsa bu kapanır (fazlası da kapansın diye hedef
                    // düşer); tek kaldıysa bekleyip yeniden dener.
                    if let Ok(mut t) = self.table.lock() {
                        if self.alive.load(Ordering::Relaxed) > 1 {
                            self.back_off();
                            t.release(i);
                            self.alive.fetch_sub(1, Ordering::Relaxed);
                            return false;
                        }
                    }
                    tries += 1;
                    if tries > RETRIES {
                        self.abort(Stop::Failed(t!("sunucu meşgul", "the server is busy").into()));
                        self.release_and_leave(i);
                        return false;
                    }
                    nap(self.ctl, 2u64 << tries.min(4));
                }
                Cut::Net(e) => {
                    tries += 1;
                    if tries > RETRIES {
                        self.abort(Stop::Failed(e));
                        self.release_and_leave(i);
                        return false;
                    }
                    carlui_core::warn!("indirme bağlantısı koptu ({e}); {tries}. deneme");
                    nap(self.ctl, 1u64 << (tries - 1).min(3));
                }
            }
        }
    }

    /// `[from, end)` aralığını ister ve yazar.
    fn stream(&self, i: usize, from: u64, end: u64) -> Result<(), Cut> {
        if self.halted() {
            return Err(Cut::Halt);
        }
        let info = self.info;
        let c = http::get_with(&info.url, &info.headers, &format!("Range: bytes={from}-{}", end - 1)).map_err(|f| match f {
            Fail::Status(416) => Cut::Stop(Stop::Changed),
            f if f.busy() => Cut::Busy,
            // Diğer bağlantılar kabul edildiyse 403 "çok bağlantı" demektir.
            Fail::Status(403) if self.ctl.conns.load(Ordering::Relaxed) > 0 => Cut::Busy,
            Fail::Status(s) if s >= 500 => Cut::Net(f.text()),
            Fail::Status(_) => Cut::Stop(Stop::Failed(f.text())),
            Fail::Net(e) => Cut::Net(e),
        })?;
        if c.status != 206 {
            return Err(Cut::Stop(Stop::NoRanges));
        }
        let range = c.header(WINHTTP_QUERY_CONTENT_RANGE).unwrap_or_default();
        if content_range_start(&range) != Some(from) {
            return Err(Cut::Stop(Stop::NoRanges));
        }
        if content_range_total(&range).is_some_and(|t| t != info.total) {
            return Err(Cut::Stop(Stop::Changed));
        }
        let v = c.validator();
        if !info.validator.is_empty() && !v.is_empty() && v != info.validator {
            return Err(Cut::Stop(Stop::Changed));
        }
        let _open = Open::new(self.ctl);
        let mut buf = vec![0u8; BUF];
        loop {
            if self.halted() {
                return Err(Cut::Halt);
            }
            if self.too_many() {
                return Err(Cut::Shed);
            }
            let n = c.read(&mut buf).map_err(Cut::Net)?;
            if n == 0 {
                let (pos, end) = self.table.lock().map(|t| t.range(i)).unwrap_or((0, 0));
                return if pos < end { Err(Cut::Net(t!("bağlantı erken kapandı", "connection closed early").into())) } else { Ok(()) };
            }
            let (at, k) = self.table.lock().map(|mut t| t.reserve(i, n as u64)).unwrap_or((0, 0));
            if k > 0 {
                if let Err(e) = write_at(self.file, &buf[..k as usize], at) {
                    return Err(Cut::Stop(Stop::Failed(format!("{}: {e}", t!("yazılamadı", "write failed")))));
                }
                if let Ok(mut t) = self.table.lock() {
                    t.commit(i, k);
                }
            }
            // Parçanın sonu (ya da başka bağlantı yarısını aldı): fazlası okunmaz.
            if k < n as u64 {
                return Ok(());
            }
        }
    }
}

fn write_at(f: &std::fs::File, mut buf: &[u8], mut at: u64) -> std::io::Result<()> {
    while !buf.is_empty() {
        let n = f.seek_write(buf, at)?;
        if n == 0 {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        buf = &buf[n..];
        at += n as u64;
    }
    Ok(())
}
