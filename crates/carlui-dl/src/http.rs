//! WinHTTP üstünde tek istek: indirmeler için GET (`get`), API'ler için
//! gövdeli POST/PUT (`request`, gövdesiyle birlikte her durum kodu döner).
//! GET'te yönlendirmeler elle izlenir: tarayıcıdan
//! gelen çerezler yalnızca o sunucuya aittir; başka bir sunucuya (ya da
//! https'ten http'ye) geçilirken gönderilmez. Hata, durum koduyla ağ
//! hatasını ayırır: 429/503 "yavaşla", diğerleri yeniden denenir.

use windows::{
    core::{w, PCWSTR},
    Win32::Networking::WinHttp::*,
};

/// İsteğin neden olmadığı.
#[derive(Debug, Clone, PartialEq)]
pub enum Fail {
    /// Sunucu 2xx dışında bir kod döndü.
    Status(u32),
    /// Bağlantı, ad çözme, zaman aşımı…
    Net(String),
}

impl Fail {
    pub fn text(&self) -> String {
        match self {
            Fail::Status(c) => t!(format!("sunucu {c} döndü"), format!("server returned {c}")),
            Fail::Net(s) => s.clone(),
        }
    }

    /// Sunucu çok bağlantıdan şikâyetçi: bağlantı sayısı düşürülmeli.
    pub fn busy(&self) -> bool {
        matches!(self, Fail::Status(429 | 503))
    }
}

struct H(*mut std::ffi::c_void);

// WinHTTP tutamaçları iş parçacıkları arasında taşınabilir.
unsafe impl Send for H {}

impl Drop for H {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Açık bir istek; alanlar bu sırayla kapanır (istek → bağlantı → oturum).
pub struct Conn {
    req: H,
    _con: H,
    _ses: H,
    /// Yönlendirmelerden sonraki adres ve o adrese giden başlıklar.
    pub url: String,
    pub headers: String,
    pub status: u32,
}

impl Conn {
    fn query(&self, level: u32, name: Option<&str>) -> Option<String> {
        self.query_at(level, name, &mut 0)
    }

    /// `idx`. değer; WinHTTP `idx`'i bir sonrakine ilerletir (tekrarlanan başlıklar).
    fn query_at(&self, level: u32, name: Option<&str>, idx: &mut u32) -> Option<String> {
        let mut buf = vec![0u16; 8192];
        let mut len = (buf.len() * 2) as u32;
        let n = name.map(wide);
        let np = n.as_ref().map(|v| PCWSTR(v.as_ptr())).unwrap_or(PCWSTR::null());
        unsafe { WinHttpQueryHeaders(self.req.0, level, np, Some(buf.as_mut_ptr() as _), &mut len, idx) }.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize / 2]))
    }

    /// Bütün `Set-Cookie` başlıkları.
    pub fn set_cookies(&self) -> Vec<String> {
        let (mut out, mut idx) = (Vec::new(), 0u32);
        while out.len() < 64 {
            let before = idx;
            match self.query_at(WINHTTP_QUERY_SET_COOKIE, None, &mut idx) {
                Some(v) => out.push(v),
                None => break,
            }
            if idx == before {
                break;
            }
        }
        out
    }

    pub fn header(&self, level: u32) -> Option<String> {
        self.query(level, None)
    }

    /// WinHTTP'nin sabiti olmayan başlık ("Accept-Ranges").
    pub fn custom(&self, name: &str) -> Option<String> {
        self.query(WINHTTP_QUERY_CUSTOM, Some(name))
    }

    pub fn length(&self) -> u64 {
        self.header(WINHTTP_QUERY_CONTENT_LENGTH).and_then(|s| s.trim().parse().ok()).unwrap_or(0)
    }

    /// Dosyanın sürümünü belirleyen değer: ETag, yoksa Last-Modified.
    pub fn validator(&self) -> String {
        self.header(WINHTTP_QUERY_ETAG).or_else(|| self.header(WINHTTP_QUERY_LAST_MODIFIED)).map(|s| s.trim().trim_start_matches("W/").to_string()).unwrap_or_default()
    }

    /// Gövdeden okur; 0 = bitti.
    pub fn read(&self, buf: &mut [u8]) -> Result<usize, String> {
        let mut n = 0u32;
        unsafe { WinHttpReadData(self.req.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut n) }.map_err(|e| format!("{}: {}", t!("bağlantı koptu", "connection lost"), e.message()))?;
        Ok(n as usize)
    }
}

/// Adresin parçaları (WinHTTP'ye verilecek biçimde).
#[derive(Debug, PartialEq)]
pub struct Target {
    pub secure: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

/// `http(s)://[kullanıcı@]sunucu[:port][/yol][?sorgu]`; `kullanıcı@` atılır,
/// IPv6 köşeli parantezleri çözülür.
pub fn target(url: &str) -> Result<Target, String> {
    let (secure, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(t!("yalnızca http/https adresleri", "only http/https addresses").into());
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (auth, tail) = rest.split_at(end);
    let hostport = auth.rsplit('@').next().unwrap_or(auth);
    let (host, port) = match hostport.strip_prefix('[') {
        Some(r) => {
            let (h, after) = r.split_once(']').ok_or(t!("geçersiz adres", "invalid address"))?;
            (h, after.strip_prefix(':'))
        }
        None => match hostport.rsplit_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (hostport, None),
        },
    };
    let port = match port.filter(|p| !p.is_empty()) {
        Some(p) => p.parse().map_err(|_| t!("geçersiz port", "invalid port").to_string())?,
        None if secure => 443,
        None => 80,
    };
    if host.is_empty() {
        return Err(t!("geçersiz adres", "invalid address").into());
    }
    let tail = tail.split('#').next().unwrap_or("");
    let path = if tail.starts_with('/') { tail.to_string() } else { format!("/{tail}") };
    Ok(Target { secure, host: host.to_string(), port, path })
}

/// Yönlendirme adresini (`Location`) tam adrese çevirir.
pub fn resolve(base: &str, loc: &str) -> String {
    let loc = loc.trim();
    if loc.starts_with("http://") || loc.starts_with("https://") {
        return loc.to_string();
    }
    let scheme = if base.starts_with("https://") { "https:" } else { "http:" };
    if loc.starts_with("//") {
        return format!("{scheme}{loc}");
    }
    let rest = base.split_once("://").map(|p| p.1).unwrap_or("");
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let origin = &base[..base.len() - rest.len() + end];
    if loc.starts_with('/') {
        return format!("{origin}{loc}");
    }
    let path = rest[end..].split(['?', '#']).next().unwrap_or("");
    let dir = path.rfind('/').map(|i| &path[..=i]).unwrap_or("/");
    format!("{origin}{dir}{loc}")
}

/// `Cookie` başlığı olmadan.
pub fn without_cookie(headers: &str) -> String {
    headers.split("\r\n").filter(|h| !h.to_ascii_lowercase().starts_with("cookie:")).collect::<Vec<_>>().join("\r\n")
}

/// Sunucunun verdiği çerezleri (`Set-Cookie`) `Cookie` başlığına işler: aynı
/// adlı çerez yenilenir, yenisi eklenir, `Cookie` yoksa açılır.
pub fn with_cookies(headers: &str, set: &[String]) -> String {
    let fresh: Vec<(&str, &str)> = set.iter().filter_map(|s| s.split(';').next()?.trim().split_once('=')).map(|(n, v)| (n.trim(), v.trim())).filter(|(n, _)| !n.is_empty()).collect();
    if fresh.is_empty() {
        return headers.to_string();
    }
    let mut lines: Vec<String> = headers.split("\r\n").filter(|l| !l.is_empty()).map(str::to_string).collect();
    let at = lines.iter().position(|l| l.to_ascii_lowercase().starts_with("cookie:"));
    let mut jar: Vec<(String, String)> = at
        .map(|i| lines[i][7..].split(';').filter_map(|c| c.trim().split_once('=')).map(|(n, v)| (n.trim().to_string(), v.trim().to_string())).collect())
        .unwrap_or_default();
    for (n, v) in fresh {
        match jar.iter_mut().find(|(k, _)| k == n) {
            Some(e) => e.1 = v.to_string(),
            None => jar.push((n.to_string(), v.to_string())),
        }
    }
    let line = format!("Cookie: {}", jar.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join("; "));
    match at {
        Some(i) => lines[i] = line,
        None => lines.push(line),
    }
    lines.join("\r\n")
}

/// Başlıklara bir satır ekler.
pub fn with_header(headers: &str, line: &str) -> String {
    if headers.is_empty() {
        line.to_string()
    } else {
        format!("{headers}\r\n{line}")
    }
}

/// GET; yönlendirmeler izlenir. 2xx değilse `Fail::Status`.
pub fn get(url: &str, headers: &str) -> Result<Conn, Fail> {
    get_with(url, headers, "")
}

/// `get`; `extra` her isteğe eklenir ama yönlendirmede silinmez (Range gibi).
pub fn get_with(url: &str, headers: &str, extra: &str) -> Result<Conn, Fail> {
    let mut url = url.to_string();
    let mut headers = headers.to_string();
    for _ in 0..10 {
        let all = if extra.is_empty() { headers.clone() } else { with_header(&headers, extra) };
        match once(&url, &all)? {
            Ok(mut c) => {
                c.url = url;
                c.headers = headers;
                return Ok(c);
            }
            Err(loc) => {
                let next = resolve(&url, &loc);
                let (a, b) = (target(&url).map_err(Fail::Net)?, target(&next).map_err(Fail::Net)?);
                if !a.host.eq_ignore_ascii_case(&b.host) || a.port != b.port || (a.secure && !b.secure) {
                    headers = without_cookie(&headers);
                }
                url = next;
            }
        }
    }
    Err(Fail::Net(t!("çok fazla yönlendirme", "too many redirects").into()))
}

/// Tek istek: bağlantı ya da yönlendirme adresi.
fn once(url: &str, headers: &str) -> Result<Result<Conn, String>, Fail> {
    let c = open("GET", url, headers, &[])?;
    let status = c.status;
    if matches!(status, 301 | 302 | 303 | 307 | 308) {
        if let Some(loc) = c.header(WINHTTP_QUERY_LOCATION).filter(|l| !l.trim().is_empty()) {
            return Ok(Err(loc));
        }
    }
    if !(200..300).contains(&status) {
        return Err(Fail::Status(status));
    }
    Ok(Ok(c))
}

/// Gövdesi okunmuş yanıt (`request`).
#[derive(Debug, Clone)]
pub struct Resp {
    pub status: u32,
    pub body: Vec<u8>,
    /// `Retry-After` (saniye), varsa (429'da).
    pub retry_after: Option<u64>,
}

impl Resp {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// Herhangi bir yöntemle (GET, POST, PUT…) tek istek; yönlendirme izlenmez.
/// Durum kodu ne olursa olsun gövde okunur: API'ler hatanın nedenini gövdede
/// verir. Yalnızca ağ hatası `Fail::Net` olur. Gövde en çok 8 MB okunur.
pub fn request(method: &str, url: &str, headers: &str, body: &[u8]) -> Result<Resp, Fail> {
    let c = open(method, url, headers, body)?;
    let retry_after = c.header(WINHTTP_QUERY_RETRY_AFTER).and_then(|s| s.trim().parse().ok());
    let mut out = Vec::new();
    let mut buf = vec![0u8; 16 * 1024];
    loop {
        let n = c.read(&mut buf).map_err(Fail::Net)?;
        if n == 0 || out.len() + n > 8 * 1024 * 1024 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(Resp { status: c.status, body: out, retry_after })
}

/// İsteği gönderir, yanıt başlıklarını alır; durum koduna bakmaz.
fn open(method: &str, url: &str, headers: &str, body: &[u8]) -> Result<Conn, Fail> {
    let Target { secure, host, port, path } = target(url).map_err(Fail::Net)?;
    unsafe {
        let ses = H(WinHttpOpen(w!("CarlUI"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0));
        if ses.0.is_null() {
            return Err(Fail::Net(t!("ağ açılamadı", "could not open the network").into()));
        }
        // Ad çözme, bağlanma, gönderme, alma: asılı kalan sunucu işi kilitlemesin.
        let _ = WinHttpSetTimeouts(ses.0, 15_000, 15_000, 30_000, 30_000);
        let host_w = wide(&host);
        let con = H(WinHttpConnect(ses.0, PCWSTR(host_w.as_ptr()), port, 0));
        if con.0.is_null() {
            return Err(Fail::Net(t!(format!("{host} bağlanılamadı"), format!("could not connect to {host}"))));
        }
        let path_w = wide(&path);
        let flags = if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let method_w = wide(method);
        let req = H(WinHttpOpenRequest(con.0, PCWSTR(method_w.as_ptr()), PCWSTR(path_w.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags));
        if req.0.is_null() {
            return Err(Fail::Net(t!("istek kurulamadı", "could not create the request").into()));
        }
        // Yönlendirmeyi WinHTTP izlemesin: eklenen başlıkları (çerezler) yeni sunucuya taşır.
        let _ = WinHttpSetOption(Some(req.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&WINHTTP_DISABLE_REDIRECTS.to_ne_bytes()));
        let hdr: Vec<u16> = headers.encode_utf16().collect();
        let opt = (!body.is_empty()).then_some(body.as_ptr() as *const std::ffi::c_void);
        let len = body.len() as u32;
        WinHttpSendRequest(req.0, (!hdr.is_empty()).then_some(hdr.as_slice()), opt, len, len, 0).map_err(|e| Fail::Net(format!("{}: {}", t!("gönderilemedi", "send failed"), e.message())))?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut()).map_err(|e| Fail::Net(format!("{}: {}", t!("yanıt yok", "no response"), e.message())))?;
        let c = Conn { req, _con: con, _ses: ses, url: String::new(), headers: String::new(), status: 0 };
        let status: u32 = c.header(WINHTTP_QUERY_STATUS_CODE).and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        Ok(Conn { status, ..c })
    }
}
