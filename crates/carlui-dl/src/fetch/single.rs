//! Tek bağlantı: sunucu parça vermiyor ya da boyut bilinmiyor. Kaldığı yerden
//! sürdürülemez; her deneme (ve duraklatmadan sonra sürdürme) baştan iner.

use super::{nap, Ctl, End, BUF, RETRIES};
use crate::{http, probe::Info};
use std::{
    io::Write,
    path::Path,
    sync::atomic::Ordering,
    time::Instant,
};

pub(super) fn run(info: &Info, part: &Path, ctl: &Ctl) -> End {
    let mut tries = 0;
    loop {
        match once(info, part, ctl) {
            Err(Retry(e)) if tries < RETRIES && !ctl.stopped() => {
                tries += 1;
                carlui_core::warn!("indirme koptu ({e}); baştan, {tries}. deneme");
                nap(ctl, 1u64 << (tries - 1).min(3));
            }
            Err(Retry(e)) => return finish(part, ctl, End::Failed(e)),
            Ok(end) => return finish(part, ctl, end),
        }
    }
}

struct Retry(String);

fn finish(part: &Path, ctl: &Ctl, end: End) -> End {
    ctl.speed.store(0f64.to_bits(), Ordering::Relaxed);
    ctl.conns.store(0, Ordering::Relaxed);
    if matches!(end, End::Cancelled | End::Failed(_)) {
        // Sürdürülemeyen yarım dosya tutulmaz (yalnızca kendi yarım dosyamız).
        let _ = std::fs::remove_file(part);
    }
    end
}

fn once(info: &Info, part: &Path, ctl: &Ctl) -> Result<End, Retry> {
    ctl.got.store(0, Ordering::Relaxed);
    let c = match http::get(&info.url, &info.headers) {
        Ok(c) => c,
        Err(f @ http::Fail::Status(s)) if s < 500 && !f.busy() => return Ok(End::Failed(f.text())),
        Err(f) => return Err(Retry(f.text())),
    };
    let total = match c.length() {
        0 => info.total,
        n => n,
    };
    ctl.total.store(total, Ordering::Relaxed);
    let mut file = match std::fs::File::create(part) {
        Ok(f) => f,
        Err(e) => return Ok(End::Failed(format!("{}: {e}", t!("dosya açılamadı", "could not open the file")))),
    };
    ctl.conns.store(1, Ordering::Relaxed);
    let mut buf = vec![0u8; BUF];
    let (mut mark, mut mark_got, mut speed) = (Instant::now(), 0u64, 0.0f64);
    let mut got = 0u64;
    loop {
        if ctl.cancel.load(Ordering::Relaxed) {
            return Ok(End::Cancelled);
        }
        if ctl.pause.load(Ordering::Relaxed) {
            return Ok(End::Paused);
        }
        let n = c.read(&mut buf).map_err(Retry)?;
        if n == 0 {
            break;
        }
        if let Err(e) = file.write_all(&buf[..n]) {
            return Ok(End::Failed(format!("{}: {e}", t!("yazılamadı", "write failed"))));
        }
        got += n as u64;
        ctl.got.store(got, Ordering::Relaxed);
        let el = mark.elapsed().as_secs_f64();
        if el >= 1.0 {
            let now = (got - mark_got) as f64 / el;
            speed = if speed == 0.0 { now } else { speed * 0.6 + now * 0.4 };
            ctl.speed.store(speed.to_bits(), Ordering::Relaxed);
            (mark, mark_got) = (Instant::now(), got);
        }
    }
    if total > 0 && got < total {
        return Err(Retry(t!("eksik indi", "incomplete download").into()));
    }
    ctl.total.store(got, Ordering::Relaxed);
    let _ = file.sync_all();
    Ok(End::Done)
}
