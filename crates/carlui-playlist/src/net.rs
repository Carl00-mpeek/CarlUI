//! JSON istekleri: hız sınırında ve geçici sunucu hatasında beklenip yeniden
//! denenir. Hepsi engelleyicidir, arka plan iş parçacığından çağrılır.

use carlui_dl::http::{self, Fail};
use serde_json::Value;
use std::time::Duration;

/// Hata ve hız sınırında denemeler arası bekleme (saniye).
const WAITS: [u64; 3] = [2, 6, 20];

/// İşin neden durduğu.
#[derive(Clone, Debug, PartialEq)]
pub enum Stop {
    Msg(String),
    /// Servisin günlük kotası bitti: kalan iş yarın sürer.
    Quota,
    /// YouTube aramayı bir süre engelledi (çok sık istek).
    Blocked,
    /// Hesap bağlı değil ya da bağlantı geçersiz.
    Account(String),
    Cancelled,
}

impl Stop {
    pub fn text(&self) -> String {
        match self {
            Stop::Msg(m) | Stop::Account(m) => m.clone(),
            Stop::Quota => t!("YouTube'un günlük sınırı doldu; kalanı yarın sürer.", "YouTube's daily limit is used up; the rest continues tomorrow.").into(),
            Stop::Blocked => t!(
                "YouTube çok sık istek geldiği için aramayı geçici olarak durdurdu. Bulunan şarkılar saklandı; yaklaşık bir saat sonra yeniden denersen kaldığı yerden sürer.",
                "YouTube paused searching because of too many requests. The songs found so far are saved; try again in about an hour to continue where it left off."
            )
            .into(),
            Stop::Cancelled => t!("Durduruldu.", "Stopped.").into(),
        }
    }
}

pub fn msg<T>(m: impl Into<String>) -> Result<T, Stop> {
    Err(Stop::Msg(m.into()))
}

/// Durum kodu ve JSON gövde (gövde JSON değilse `Null`).
pub fn send(method: &str, url: &str, headers: &str, body: &[u8]) -> Result<(u32, Value), Stop> {
    let mut i = 0;
    loop {
        let r = http::request(method, url, headers, body);
        let wait = match &r {
            Ok(r) if r.status == 429 || r.status == 503 => Some(r.retry_after.unwrap_or(0).min(60)),
            Ok(r) if r.status >= 500 => Some(0),
            // Yazan istek belki ulaştı: ağ hatasında yalnızca okuma yinelenir.
            Err(_) if method == "GET" => Some(0),
            _ => None,
        };
        match wait {
            // 5xx dönen yazma isteği de iki kez ekleyebilir.
            Some(w) if i < WAITS.len() && (method == "GET" || w > 0 || r.as_ref().is_ok_and(|r| r.status == 429)) => {
                std::thread::sleep(Duration::from_secs(WAITS[i].max(w)));
                i += 1;
            }
            _ => {
                let r = r.map_err(|f| Stop::Msg(f.text()))?;
                return Ok((r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null)));
            }
        }
    }
}

/// GET; 2xx değilse hata.
pub fn get(url: &str, headers: &str) -> Result<Value, Stop> {
    let (status, v) = send("GET", url, headers, &[])?;
    if (200..300).contains(&status) {
        Ok(v)
    } else {
        msg(Fail::Status(status).text())
    }
}

/// Web sayfasının metni (yönlendirmeler izlenir) ve son adresi; en çok 6 MB.
pub fn page(url: &str) -> Result<(String, String), Stop> {
    let c = http::get(url, "Accept: text/html\r\nAccept-Language: en").map_err(|f| Stop::Msg(f.text()))?;
    let mut out = Vec::new();
    let mut buf = vec![0u8; 32 * 1024];
    while out.len() < 6 * 1024 * 1024 {
        match c.read(&mut buf).map_err(Stop::Msg)? {
            0 => break,
            n => out.extend_from_slice(&buf[..n]),
        }
    }
    Ok((String::from_utf8_lossy(&out).into_owned(), c.url.clone()))
}

/// Sayfadaki `id`'li JSON betiği.
pub fn script(html: &str, id: &str) -> Option<Value> {
    let at = html.find(&format!("id=\"{id}\""))?;
    let from = at + html[at..].find('>')? + 1;
    let to = from + html[from..].find("</script>")?;
    serde_json::from_str(html[from..to].trim()).ok()
}

pub fn str_at(v: &Value, pointer: &str) -> String {
    match v.pointer(pointer) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

pub fn list_at<'a>(v: &'a Value, pointer: &str) -> &'a [Value] {
    v.pointer(pointer).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

pub fn num_at(v: &Value, pointer: &str) -> u64 {
    v.pointer(pointer).and_then(|n| n.as_u64().or_else(|| n.as_f64().map(|f| f as u64))).unwrap_or(0)
}

/// "3:55" ya da "1:02:03" → saniye.
pub fn clock(s: &str) -> u32 {
    let parts: Option<Vec<u32>> = s.trim().split(':').map(|p| p.parse().ok()).collect();
    match parts {
        Some(p) if (2..=3).contains(&p.len()) => p.iter().fold(0, |a, b| a.saturating_mul(60).saturating_add(*b)),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sure_ve_betik() {
        assert_eq!((clock("3:55"), clock("1:02:03"), clock("Album"), clock("7")), (235, 3723, 0, 0));
        let v = script("<p><script id=\"x\" type=\"application/json\">{\"a\":[1]}</script>", "x").unwrap();
        assert_eq!(num_at(&v, "/a/0"), 1);
        assert!(script("<p>", "x").is_none());
    }
}
