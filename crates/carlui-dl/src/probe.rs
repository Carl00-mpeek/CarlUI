//! İndirmeden önce dosyayı tanır: `Range: bytes=0-0` ile tek bayt istenir.
//! 206 + `Content-Range: bytes 0-0/TOPLAM` gelirse sunucu parça veriyordur;
//! 200 gelirse tek bağlantıyla inilir. Gövde okunmaz, bağlantı hemen kapanır.

use crate::http::{self, Fail};
use windows::Win32::Networking::WinHttp::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    /// Sunucunun önerdiği ad (`Content-Disposition`).
    pub name: Option<String>,
    /// Toplam bayt; 0 = bilinmiyor.
    pub total: u64,
    /// Sunucu parça (Range) veriyor mu?
    pub ranges: bool,
    /// ETag ya da Last-Modified: dosya değişirse yarım parçalar atılır.
    pub validator: String,
    /// Yönlendirmelerden sonraki adres ve başlıklar (çerezler ayıklanmış olabilir).
    pub url: String,
    pub headers: String,
}

/// `bytes 0-0/1234` → 1234. `*` ya da bozuksa `None`.
pub fn content_range_total(v: &str) -> Option<u64> {
    v.trim().rsplit_once('/')?.1.trim().parse().ok()
}

/// `bytes 500-999/1234` → başlangıç 500.
pub fn content_range_start(v: &str) -> Option<u64> {
    let v = v.trim();
    let v = v.strip_prefix("bytes").unwrap_or(v).trim_start();
    v.split('-').next()?.trim().parse().ok()
}

pub fn probe(url: &str, headers: &str) -> Result<Info, Fail> {
    let c = http::get_with(url, headers, "Range: bytes=0-0")?;
    let name = c.header(WINHTTP_QUERY_CONTENT_DISPOSITION).and_then(|h| crate::names::from_disposition(&h));
    let validator = c.validator();
    let (total, ranges) = if c.status == 206 {
        match c.header(WINHTTP_QUERY_CONTENT_RANGE).as_deref().and_then(content_range_total) {
            Some(t) => (t, t > 0),
            None => (0, false),
        }
    } else {
        (c.length(), false)
    };
    Ok(Info { name, total, ranges, validator, url: c.url.clone(), headers: c.headers.clone() })
}
