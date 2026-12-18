//! Tarayıcı eklentisiyle doldurma: hangi kayıt hangi sayfaya aittir ve
//! kayıttan hangi alanlar kullanıcı adı / parola olarak gider. Eşleme sıkıdır,
//! çünkü yanlış siteye parola vermek (oltalama) asıl tehlikedir:
//! - Sayfanın ana makinesi kayıttaki adresin makinesiyle aynı olmalı ya da onun
//!   alt alanı olmalı ("github.com" kaydı "gist.github.com"a uyar; tersi uymaz).
//!   Baştaki "www." yok sayılır. Benzer görünen alan adları (githuh.com,
//!   github.com.evil.io) uymaz.
//! - Kayıt https ise (şeması yazılmamışsa da https sayılır) sayfa da https olmalı.
//! - Kayıtta bağlantı noktası yazılıysa aynı olmalı.

use crate::entry::{Body, FieldKind};

/// Adresin (şema, makine, bağlantı noktası) parçaları; makine küçük harf, "www."suz.
fn parts(url: &str, default_https: bool) -> Option<(String, String, Option<u16>)> {
    let url = url.trim();
    let (scheme, rest) = match url.split_once("://") {
        Some((s, r)) => (s.to_ascii_lowercase(), r),
        None if default_https => ("https".to_string(), url),
        None => return None,
    };
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let auth = rest.split(['/', '?', '#']).next()?;
    // Kullanıcı bilgisi (user@host) atlanır.
    let auth = auth.rsplit('@').next()?;
    let (host, port) = match auth.rsplit_once(':') {
        Some((h, p)) if !h.contains(']') || h.ends_with(']') => (h, Some(p.parse::<u16>().ok()?)),
        _ => (auth, None),
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() || host.contains(|c: char| c.is_whitespace()) {
        return None;
    }
    let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
    Some((scheme, host, port))
}

/// Kayıttaki adres (`entry`) bu sayfaya (`page`) uyuyor mu.
pub fn url_matches(entry: &str, page: &str) -> bool {
    let (Some((es, eh, ep)), Some((ps, ph, pp))) = (parts(entry, true), parts(page, false)) else { return false };
    if es == "https" && ps != "https" {
        return false;
    }
    if ep.is_some() && ep != pp {
        return false;
    }
    ph == eh || ph.ends_with(&format!(".{eh}"))
}

/// Kaydın web adresi bu uygulamaya ait gibi mi: alan adının bir parçası
/// uygulama anahtarıyla başlıyor ("store.steampowered.com", "steamcommunity.com"
/// → `steam`). Anahtar en az 4 harf olmalı (kısa anahtar her yere uyar).
pub fn body_site_matches(body: &Body, key: &str) -> bool {
    key.len() >= 4
        && body.fields.iter().filter(|f| f.kind == FieldKind::Url).filter_map(|f| parts(&f.value, true)).any(|(_, host, _)| {
            let labels: Vec<&str> = host.split('.').collect();
            // Uzantı (com, net…) hariç parçalar.
            labels[..labels.len().saturating_sub(1)].iter().any(|l| l.starts_with(key))
        })
}

/// Kayıt bu sayfaya uyuyor mu (adres alanlarından herhangi biri).
pub fn body_matches(body: &Body, page: &str) -> bool {
    body.fields.iter().any(|f| f.kind == FieldKind::Url && url_matches(&f.value, page))
}

fn is_user_label(l: &str) -> bool {
    let l = l.to_lowercase();
    ["kullanıcı", "kullanici", "user", "e-posta", "eposta", "email", "e-mail", "posta", "giriş", "login", "hesap"].iter().any(|k| l.contains(k))
}

/// (kullanıcı adı, parola). Kullanıcı adı: etiketi kullanıcı/e-posta benzeri ilk
/// metin alanı, yoksa ilk metin alanı. Parola: ilk gizli alan.
pub fn credentials(body: &Body) -> (String, String) {
    let texts = || body.fields.iter().filter(|f| f.kind == FieldKind::Text && !f.value.trim().is_empty());
    let user = texts().find(|f| is_user_label(&f.label)).or_else(|| texts().next()).map(|f| f.value.trim().to_string()).unwrap_or_default();
    let pass = body.fields.iter().find(|f| f.kind == FieldKind::Secret && !f.value.is_empty()).map(|f| f.value.clone()).unwrap_or_default();
    (user, pass)
}

/// Kaydın 2FA anahtarı: ilk geçerli `FieldKind::Totp` alanı (alan sırası ve
/// çözülmüş anahtar). Geçersiz alanlar atlanır.
pub fn totp_of(body: &Body) -> Option<(usize, crate::totp::Totp)> {
    body.fields.iter().enumerate().filter(|(_, f)| f.kind == FieldKind::Totp).find_map(|(i, f)| crate::totp::Totp::parse(&f.value).ok().map(|t| (i, t)))
}

/// 2FA kodu hangi kayıttan verilir. `candidates`: sayfaya/uygulamaya uyan ve
/// 2FA anahtarı olan kayıtlar. Az önce giriş bilgisi verilen kayıt (`last`)
/// aralarındaysa o; değilse yalnızca tek aday varsa o. Aynı sitede birden çok
/// hesap varken tahmin edilmez (yanlış hesabın kodu verilmesin).
pub fn pick_totp<'a>(candidates: &[&'a str], last: Option<&str>) -> Option<&'a str> {
    if let Some(id) = last.and_then(|l| candidates.iter().find(|c| **c == l)) {
        return Some(id);
    }
    match candidates {
        [one] => Some(one),
        _ => None,
    }
}

/// Ad karşılaştırması: yalnızca harf ve rakam, küçük harf ("Git Hub" → "github").
fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Değer bir alan adına benziyorsa ("github.com") site adı ("Github").
fn domain_name(s: &str) -> Option<String> {
    let s = s.trim();
    (s.contains('.') && !s.contains(['@', ' '])).then(|| site_name(&format!("https://{s}")))
}

/// Alt alanları herkese açık barındırma siteleri: "biri.github.io" girişi
/// GitHub hesabı değildir, adından 2FA kaydına bağ kurulmaz.
const SHARED_HOSTS: [&str; 18] = [
    "github.io", "gitlab.io", "vercel.app", "netlify.app", "pages.dev", "workers.dev", "web.app", "firebaseapp.com", "herokuapp.com", "azurewebsites.net", "cloudfront.net", "amazonaws.com", "blogspot.com",
    "wordpress.com", "wixsite.com", "onrender.com", "fly.dev", "glitch.me",
];

/// Kaydın 2FA anahtarının otpauth adresindeki (yayıncı, hesap).
fn totp_names(body: &Body) -> (String, String) {
    totp_of(body).map(|(i, _)| crate::totp::names(&body.fields[i].value)).unwrap_or_default()
}

/// Adresi olmayan 2FA kaydı (QR ya da içe aktarma) bu giriş kaydının mı.
/// Yalnızca sayfaya/uygulamaya **sıkı uyan** giriş kaydıyla çağrılır: sayfanın
/// kendisi hiçbir zaman 2FA kaydının adıyla eşlenmez, yoksa "github.xyz"
/// oltalama sayfası GitHub kodunu alırdı. Adlar (kayıt adı, yayıncı, site adı)
/// tam eşit olmalı. Web adresi olan 2FA kaydı yalnızca o adrese uyar.
pub fn totp_linked(totp_name: &str, totp: &Body, login_name: &str, login: &Body) -> bool {
    let webs = |b: &Body| b.fields.iter().filter(|f| f.kind == FieldKind::Url).filter_map(|f| parts(&f.value, true)).map(|(_, h, _)| h).collect::<Vec<_>>();
    if !webs(totp).is_empty() {
        return false;
    }
    let hosts = webs(login);
    if hosts.iter().any(|h| SHARED_HOSTS.iter().any(|s| h == s || h.ends_with(&format!(".{s}")))) {
        return false;
    }
    let issuer = totp_names(totp).0;
    let mut ours: Vec<String> = [totp_name, &issuer].into_iter().flat_map(|s| [Some(norm(s)), domain_name(s).map(|d| norm(&d))]).flatten().collect();
    ours.retain(|s| !s.is_empty());
    let theirs = hosts.iter().map(|h| site_name(&format!("https://{h}"))).chain(domain_name(login_name)).chain([login_name.to_string()]);
    theirs.map(|s| norm(&s)).any(|s| ours.contains(&s))
}

/// 2FA kaydının hesabı: kullanıcı alanı, yoksa otpauth etiketindeki hesap.
pub fn totp_account(body: &Body) -> String {
    let user = credentials(body).0;
    if user.is_empty() { totp_names(body).1 } else { user }
}

/// 2FA kodu verebilecek kayıt.
pub struct TotpCandidate<'a> {
    pub id: &'a str,
    pub account: String,
    pub code: String,
    /// Kayıt sayfaya kendisi uyuyor (giriş kaydı üzerinden bağlanmadı).
    pub direct: bool,
}

/// Adaylardan hangisinin kodu verilir (sırası). `last`: az önce giriş bilgisi
/// verilen kayıt; `user`: biliniyorsa girişi yapılan hesabın kullanıcı adı.
/// Aynı anahtarın kopyaları (aynı kod) tek sayılır; belirsizse kod verilmez.
pub fn choose_totp(list: &[TotpCandidate], last: Option<&str>, user: Option<&str>) -> Option<usize> {
    let ids: Vec<&str> = list.iter().map(|c| c.id).collect();
    if let Some(i) = last.and_then(|l| ids.iter().position(|id| *id == l)) {
        return Some(i);
    }
    let only = |keep: &dyn Fn(&TotpCandidate) -> bool| {
        let mut of = list.iter().enumerate().filter(|(_, c)| keep(c));
        let (i, first) = of.next()?;
        of.all(|(_, c)| c.code == first.code).then_some(i)
    };
    let user = user.map(|u| u.trim().to_lowercase()).filter(|u| !u.is_empty());
    user.and_then(|u| only(&|c| c.account.trim().to_lowercase() == u)).or_else(|| only(&|_| true)).or_else(|| {
        let direct: Vec<&str> = list.iter().filter(|c| c.direct).map(|c| c.id).collect();
        let id = pick_totp(&direct, None)?;
        ids.iter().position(|i| *i == id)
    })
}

/// E-posta sağlayıcısının giriş sayfaları. Bunlara ait girişler "E-posta"
/// kategorisine girer (alt alanlar da uyar: "accounts.google.com" → Google).
const MAIL_SITES: [&str; 22] = [
    "accounts.google.com",
    "mail.google.com",
    "myaccount.google.com",
    "gmail.com",
    "login.live.com",
    "account.live.com",
    "outlook.live.com",
    "outlook.com",
    "hotmail.com",
    "login.microsoftonline.com",
    "login.yahoo.com",
    "mail.yahoo.com",
    "passport.yandex.com",
    "passport.yandex.com.tr",
    "passport.yandex.ru",
    "mail.yandex.com",
    "account.proton.me",
    "mail.proton.me",
    "icloud.com",
    "mail.ru",
    "gmx.net",
    "zoho.com",
];

/// Adres bir e-posta sağlayıcısının giriş sayfası mı.
pub fn is_mail_site(url: &str) -> bool {
    let Some((_, host, _)) = parts(url, true) else { return false };
    MAIL_SITES.iter().any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// Parola kaydı aslında bir e-posta hesabı mı (adresi sağlayıcının sitesi).
pub fn is_mail_login(body: &Body) -> bool {
    body.fields.iter().any(|f| f.kind == FieldKind::Url && is_mail_site(&f.value))
}

/// Sayfanın kökeni ("https://www.roblox.com"); kayda yol ve sorgu (oturum
/// belirteci içerebilir) yazılmasın diye yalnızca bu saklanır.
pub fn origin(url: &str) -> Option<String> {
    let (scheme, rest) = url.trim().split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let auth = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?.to_ascii_lowercase();
    (!auth.is_empty()).then(|| format!("{scheme}://{auth}"))
}

/// Kayıt adı: alan adının asıl kısmı ("accounts.google.com" → "Google",
/// "www.hepsiburada.com.tr" → "Hepsiburada"); IP ya da tek parçalı adda makinenin kendisi.
pub fn site_name(url: &str) -> String {
    let Some((_, host, _)) = parts(url, false) else { return String::new() };
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 || host.parse::<std::net::Ipv4Addr>().is_ok() {
        return host;
    }
    let n = labels.len();
    // "com.tr", "co.uk" gibi ikili uzantılar.
    let second = labels[n - 2];
    let pick = if n >= 3 && labels[n - 1].len() == 2 && ["com", "co", "org", "net", "gov", "edu", "ac", "gen", "web", "bel"].contains(&second) { labels[n - 3] } else { second };
    let mut c = pick.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Tarayıcıda gönderilen giriş/kayıt formunun kasadaki karşılığı.
#[derive(Debug, PartialEq, Eq)]
pub enum Capture {
    /// Bu site ve kullanıcı adıyla kayıt yok.
    New,
    /// Kayıt var, parola farklı (kaydın kimliği).
    Changed(String),
    /// Aynısı zaten kayıtlı.
    Same,
}

/// Yakalanan bilgiyi kasadaki kayıtlarla karşılaştırır. Kullanıcı adı büyük/küçük
/// harf duyarsız eşlenir; form kullanıcı adı vermediyse sitede tek kayıt varsa o sayılır.
pub fn classify<'a>(items: impl IntoIterator<Item = (&'a str, &'a Body)>, url: &str, user: &str, password: &str) -> Capture {
    let user = user.trim();
    let site: Vec<(&str, String, String)> = items
        .into_iter()
        .filter(|(_, b)| body_matches(b, url))
        .map(|(id, b)| {
            let (u, p) = credentials(b);
            (id, u, p)
        })
        .collect();
    let same_user: Vec<_> = if user.is_empty() && site.len() == 1 { site.iter().collect() } else { site.iter().filter(|(_, u, _)| u.eq_ignore_ascii_case(user)).collect() };
    if same_user.iter().any(|(_, _, p)| p == password) {
        return Capture::Same;
    }
    match same_user.first() {
        Some((id, _, _)) => Capture::Changed(id.to_string()),
        None => Capture::New,
    }
}

/// Kaydın parola alanını değiştirir (yoksa ekler).
pub fn set_password(body: &mut Body, password: &str) {
    match body.fields.iter_mut().find(|f| f.kind == FieldKind::Secret) {
        Some(f) => f.value = password.into(),
        None => body.fields.push(crate::entry::Field { label: carlui_core::t!("Parola", "Password").into(), value: password.into(), kind: FieldKind::Secret, fmt: Default::default() }),
    }
}

/// Yakalanan bilgiden yeni giriş kaydı.
pub fn new_login(url: &str, user: &str, password: &str) -> (crate::entry::Meta, Body) {
    let origin = origin(url).unwrap_or_default();
    let name = site_name(url);
    let i = crate::import::login(crate::import::Login { name: &name, url: &origin, user, password, totp: "", notes: "" });
    (i.meta, i.body)
}

/// Masaüstü uygulaması bağının şeması (`app://steam`).
pub const APP_SCHEME: &str = "app://";

/// `app://<anahtar>` değerinin anahtarı (küçük harf); başka değerse None.
pub fn app_of(value: &str) -> Option<String> {
    let v = value.trim();
    let rest = v.get(..APP_SCHEME.len()).filter(|s| s.eq_ignore_ascii_case(APP_SCHEME)).map(|_| &v[APP_SCHEME.len()..])?;
    let key = rest.trim_end_matches('/').to_ascii_lowercase();
    (!key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))).then_some(key)
}

/// Kaydın bağlı olduğu uygulamalar.
pub fn body_apps(body: &Body) -> impl Iterator<Item = String> + '_ {
    body.fields.iter().filter(|f| f.kind == FieldKind::Url).filter_map(|f| app_of(&f.value))
}

/// Kayıt bu uygulamaya bağlı mı.
pub fn body_app_matches(body: &Body, key: &str) -> bool {
    body_apps(body).any(|k| k == key)
}

/// Kayda `app://<anahtar>` bağını ekler (zaten varsa dokunmaz).
pub fn link_app(body: &mut Body, key: &str) -> bool {
    if body_app_matches(body, key) {
        return false;
    }
    body.fields.push(crate::entry::Field {
        label: carlui_core::t!("Uygulama", "App").into(),
        value: format!("{APP_SCHEME}{key}"),
        kind: FieldKind::Url,
        fmt: Default::default(),
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::Field;

    #[test]
    fn app_links() {
        assert_eq!(app_of("app://steam").as_deref(), Some("steam"));
        assert_eq!(app_of(" APP://Discord/ ").as_deref(), Some("discord"));
        assert_eq!(app_of("app://"), None);
        assert_eq!(app_of("app://a b"), None);
        assert_eq!(app_of("https://steam.com"), None);
        assert!(!url_matches("app://steam", "https://steam/"), "uygulama bağı web sayfasına uymaz");
        let mut b = Body::default();
        b.fields = vec![Field { label: "Kullanıcı adı".into(), value: "carl".into(), kind: FieldKind::Text, fmt: Default::default() }];
        assert!(!body_app_matches(&b, "steam"));
        assert!(link_app(&mut b, "steam"));
        assert!(!link_app(&mut b, "steam"), "ikinci kez eklenmez");
        let mut s = Body::default();
        s.fields = vec![Field { label: "Adres".into(), value: "https://store.steampowered.com/login".into(), kind: FieldKind::Url, fmt: Default::default() }];
        assert!(body_site_matches(&s, "steam"));
        assert!(!body_site_matches(&s, "discord"));
        assert!(!body_site_matches(&s, "com"), "kısa anahtar");
        assert!(body_app_matches(&b, "steam"));
        assert!(!body_app_matches(&b, "discord"));
        assert_eq!(credentials(&b).0, "carl", "bağ alanı kullanıcı adı sanılmaz");
        assert!(!body_matches(&b, "https://steam/"));
    }

    #[test]
    fn strict_matching() {
        assert!(url_matches("https://github.com", "https://github.com/login"));
        assert!(url_matches("github.com", "https://github.com/login?x=1"));
        assert!(url_matches("https://www.github.com/", "https://github.com/"));
        assert!(url_matches("github.com", "https://gist.github.com/"));
        assert!(url_matches("GitHub.com", "https://WWW.GITHUB.COM/"));
        assert!(!url_matches("gist.github.com", "https://github.com/"), "üst alan uymaz");
        assert!(!url_matches("github.com", "https://githuh.com/"));
        assert!(!url_matches("github.com", "https://github.com.evil.io/login"));
        assert!(!url_matches("github.com", "https://evilgithub.com/"));
        assert!(!url_matches("github.com", "https://evil.io/?u=github.com"));
        assert!(!url_matches("github.com", "https://github.com@evil.io/"));
        assert!(!url_matches("https://github.com", "http://github.com/"), "https kaydı http sayfaya gitmez");
        assert!(url_matches("http://192.168.1.1", "http://192.168.1.1/admin"));
        assert!(url_matches("http://localhost:8765", "http://localhost:8765/login"));
        assert!(!url_matches("http://localhost:8765", "http://localhost:9000/login"));
        assert!(!url_matches("github.com", "file:///C:/github.com/x.html"));
        assert!(!url_matches("", "https://github.com/"));
    }

    #[test]
    fn picks_fields() {
        let f = |label: &str, value: &str, kind| Field { label: label.into(), value: value.into(), kind, fmt: Default::default() };
        let body = Body {
            fields: vec![f("Not", "x", FieldKind::Text), f("E-posta", "carl@ornek.com", FieldKind::Text), f("Parola", "s3cret", FieldKind::Secret), f("Adres", "https://github.com", FieldKind::Url)],
            file: None,
            passkeys: Vec::new(),
        };
        assert_eq!(credentials(&body), ("carl@ornek.com".into(), "s3cret".into()));
        assert!(body_matches(&body, "https://github.com/login"));
        assert!(!body_matches(&body, "https://gitlab.com/login"));
    }
    #[test]
    fn totp_for_fill() {
        let f = |label: &str, value: &str, kind| Field { label: label.into(), value: value.into(), kind, fmt: Default::default() };
        let mut body = Body {
            fields: vec![f("Kullanıcı adı", "carl", FieldKind::Text), f("2FA", "bozuk!", FieldKind::Totp), f("2FA anahtarı", "JBSWY3DPEHPK3PXP", FieldKind::Totp), f("Adres", "https://github.com", FieldKind::Url)],
            file: None,
            passkeys: Vec::new(),
        };
        let (slot, t) = totp_of(&body).expect("geçerli ikinci alan");
        assert_eq!(slot, 2, "geçersiz alan atlanır");
        // RFC 6238 ile bağımsız hesaplanan değer (bkz. totp::tests).
        assert_eq!(t.code(1_793_787_336).as_str(), "775566");
        body.fields.retain(|f| f.kind != FieldKind::Totp);
        assert!(totp_of(&body).is_none());

        assert_eq!(pick_totp(&["a"], None), Some("a"));
        assert_eq!(pick_totp(&["a"], Some("b")), Some("a"), "tek aday");
        assert_eq!(pick_totp(&["a", "b"], None), None, "birden çok hesapta tahmin yok");
        assert_eq!(pick_totp(&["a", "b"], Some("b")), Some("b"), "az önce doldurulan kayıt");
        assert_eq!(pick_totp(&["a", "b"], Some("c")), None);
        assert_eq!(pick_totp(&[], Some("a")), None, "doldurulan kayıt sayfaya uymuyorsa verilmez");
    }

    #[test]
    fn totp_links_through_login() {
        let f = |label: &str, value: &str, kind| Field { label: label.into(), value: value.into(), kind, fmt: Default::default() };
        let login = |url: &str| Body { fields: vec![f("Kullanıcı adı", "carl", FieldKind::Text), f("Parola", "x", FieldKind::Secret), f("Adres", url, FieldKind::Url)], file: None, passkeys: Vec::new() };
        let otp = |uri: &str, url: &str| Body { fields: vec![f("Hesap", "", FieldKind::Text), f("Gizli anahtar", uri, FieldKind::Totp), f("Adres", url, FieldKind::Url)], file: None, passkeys: Vec::new() };
        let uri = "otpauth://totp/GitHub:carl?secret=JBSWY3DPEHPK3PXP&issuer=GitHub";
        let gh = login("https://github.com");

        assert!(totp_linked("GitHub", &otp(uri, ""), "Github", &gh));
        assert!(totp_linked("İş hesabım", &otp(uri, ""), "Kod deposu", &gh), "yayıncı = site adı");
        assert!(totp_linked("github.com", &otp("JBSWY3DPEHPK3PXP", ""), "İş", &gh), "alan adı yazılmış kayıt");
        assert!(!totp_linked("Discord", &otp("JBSWY3DPEHPK3PXP", ""), "Github", &gh));
        assert!(!totp_linked("Git", &otp("JBSWY3DPEHPK3PXP", ""), "Github", &gh), "parça eşleşmesi yok");
        assert!(!totp_linked("GitHub", &otp(uri, "https://github.example"), "Github", &gh), "adresi olan kayıt yalnızca adresine uyar");
        assert!(!totp_linked("GitHub", &otp(uri, ""), "Github", &login("https://biri.github.io")), "paylaşılan barındırma");
        assert!(!totp_linked("", &otp("JBSWY3DPEHPK3PXP", ""), "", &login("")), "boş adlar eşleşmez");
        assert!(totp_linked("Steam", &otp(uri, ""), "Steam", &login("app://steam")), "uygulamaya bağlı giriş");
        // Oltalama: giriş kaydı sayfaya uymadığından bağ hiç sorulmaz.
        for page in ["https://github.xyz/login", "https://github.com.evil.io/", "https://githuh.com/"] {
            assert!(!body_matches(&gh, page));
        }
        assert_eq!(totp_account(&otp(uri, "")), "carl");
    }

    #[test]
    fn chooses_account() {
        let c = |id, account: &str, code: &str, direct| TotpCandidate { id, account: account.into(), code: code.into(), direct };
        let two = [c("a", "carl@x.com", "111111", false), c("b", "is@x.com", "222222", false)];
        assert_eq!(choose_totp(&[], None, None), None);
        assert_eq!(choose_totp(&two[..1], None, Some("baska")), Some(0), "tek aday");
        assert_eq!(choose_totp(&two, None, None), None, "hangi hesap belirsiz");
        assert_eq!(choose_totp(&two, None, Some("IS@x.com ")), Some(1), "girişi yapılan hesap");
        assert_eq!(choose_totp(&two, None, Some("baska")), None);
        assert_eq!(choose_totp(&two, Some("a"), Some("is@x.com")), Some(0), "az önce doldurulan kayıt");
        assert_eq!(choose_totp(&[c("a", "x", "111111", true), c("b", "y", "111111", false)], None, None), Some(0), "aynı anahtarın kopyası");
        assert_eq!(choose_totp(&[c("a", "x", "111111", false), c("b", "y", "222222", true)], None, None), Some(1), "sayfaya kendisi uyan öne geçer");
    }

    #[test]
    fn mail_sites() {
        assert!(is_mail_site("https://accounts.google.com/signin/v2"));
        assert!(is_mail_site("accounts.google.com"));
        assert!(is_mail_site("https://login.live.com/"));
        assert!(is_mail_site("https://outlook.live.com/mail"));
        assert!(!is_mail_site("https://www.google.com/"), "Google arama e-posta değil");
        assert!(!is_mail_site("https://accounts.google.com.evil.io/"), "benzer alan adı");
        assert!(!is_mail_site("https://github.com/login"));
        let (meta, body) = new_login("https://accounts.google.com/signin", "carl@gmail.com", "x");
        assert_eq!(meta.category, crate::entry::Category::Email);
        assert_eq!(meta.name, "Google");
        assert!(is_mail_login(&body));
        assert_eq!(credentials(&body).0, "carl@gmail.com", "e-posta adresi kullanıcı adı olarak doldurulur");
        assert!(body_matches(&body, "https://accounts.google.com/v3/signin"));
    }

    #[test]
    fn captured_logins() {
        assert_eq!(origin("https://www.Roblox.com/signup?ref=abc#x").as_deref(), Some("https://www.roblox.com"));
        assert_eq!(origin("http://localhost:8765/login").as_deref(), Some("http://localhost:8765"));
        assert_eq!(origin("https://user:pw@site.com/").as_deref(), Some("https://site.com"));
        assert_eq!(origin("file:///C:/x.html"), None);
        assert_eq!(site_name("https://www.roblox.com/signup"), "Roblox");
        assert_eq!(site_name("https://accounts.google.com/"), "Google");
        assert_eq!(site_name("https://giris.hepsiburada.com.tr/"), "Hepsiburada");
        assert_eq!(site_name("https://www.bbc.co.uk/"), "Bbc");
        assert_eq!(site_name("http://192.168.1.1/"), "192.168.1.1");
        assert_eq!(site_name("http://localhost:3000/"), "localhost");

        let (meta, body) = new_login("https://www.roblox.com/signup?ref=abc", "carl", "Parola-1");
        assert_eq!(meta.name, "Roblox");
        assert_eq!(credentials(&body), ("carl".into(), "Parola-1".into()));
        assert!(body.fields.iter().any(|f| f.kind == FieldKind::Url && f.value == "https://www.roblox.com"), "yol ve sorgu saklanmaz");
        assert!(body_matches(&body, "https://www.roblox.com/login"));

        let (_, other) = new_login("https://github.com/login", "carl", "x");
        let items = [("r", &body), ("g", &other)];
        assert_eq!(classify(items, "https://www.roblox.com/login", "Carl", "Parola-1"), Capture::Same);
        assert_eq!(classify(items, "https://www.roblox.com/login", "carl", "Yeni-2"), Capture::Changed("r".into()));
        assert_eq!(classify(items, "https://www.roblox.com/login", "baska", "Parola-1"), Capture::New);
        assert_eq!(classify(items, "https://www.roblox.com/login", "", "Yeni-2"), Capture::Changed("r".into()), "kullanıcı adı yoksa tek kayıt");
        assert_eq!(classify(items, "https://roblox.com.evil.io/login", "carl", "Parola-1"), Capture::New, "benzer alan adı eşlenmez");

        let mut b = body.clone();
        set_password(&mut b, "Yeni-2");
        assert_eq!(credentials(&b).1, "Yeni-2");
    }
}
