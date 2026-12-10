//! İndirmeden önce dosyayı tanır: `Range: bytes=0-0` ile tek bayt istenir.
//! 206 + `Content-Range: bytes 0-0/TOPLAM` gelirse sunucu parça veriyordur;
//! 200 gelirse tek bağlantıyla inilir. Gövde okunmaz, bağlantı hemen kapanır
//! (dosya yerine sayfa gelmedikçe, bkz. `page`).

use crate::{
    http::{self, Fail},
    page,
};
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

/// Dosyayı tanır. Dosya yerine sayfa gelirse (Drive'ın "Yine de indir"
/// onayı) sayfadaki indirme formu izlenir; izlenemezse `page::message` hatası.
pub fn probe(url: &str, headers: &str) -> Result<Info, Fail> {
    let mut url = url.to_string();
    for _ in 0..3 {
        let c = http::get_with(&url, headers, "Range: bytes=0-0")?;
        let disposition = c.header(WINHTTP_QUERY_CONTENT_DISPOSITION);
        if !page::is_page(c.header(WINHTTP_QUERY_CONTENT_TYPE).as_deref(), disposition.as_deref(), &c.url) {
            return Ok(info(&c, disposition));
        }
        let (at, hdrs) = (c.url.clone(), c.headers.clone());
        drop(c);
        let html = body(&http::get(&at, &hdrs)?);
        // Form aynı yere dönüyorsa sunucu onayı kabul etmiyor (ör. oturum yok): boşuna dönme.
        match page::next(&html, &at).filter(|n| *n != url && *n != at) {
            Some(n) => {
                info!("dosya yerine onay sayfası geldi; sayfadaki indirme adresi izleniyor");
                url = n;
            }
            None => break,
        }
    }
    Err(Fail::Net(page::message()))
}

/// Sayfanın ilk 1 MB'ı (onay formu başta olur).
fn body(c: &http::Conn) -> String {
    let (mut out, mut buf) = (Vec::new(), [0u8; 16 * 1024]);
    while out.len() < 1 << 20 {
        match c.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => out.extend_from_slice(&buf[..n]),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn info(c: &http::Conn, disposition: Option<String>) -> Info {
    let name = disposition.and_then(|h| crate::names::from_disposition(&h));
    let validator = c.validator();
    let (total, ranges) = if c.status == 206 {
        match c.header(WINHTTP_QUERY_CONTENT_RANGE).as_deref().and_then(content_range_total) {
            Some(t) => (t, t > 0),
            None => (0, false),
        }
    } else {
        (c.length(), false)
    };
    Info { name, total, ranges, validator, url: c.url.clone(), headers: c.headers.clone() }
}
