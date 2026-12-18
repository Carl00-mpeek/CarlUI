//! Firefox'ta Mozilla hesabının 2FA sayfası. Firefox hiçbir eklentiyi
//! accounts.firefox.com'da çalıştırmaz; kodu oraya ada yazar: kutu UI Automation
//! ile bulunur, düğmeyi `appfill` gösterir.
//!
//! Oltalamaya karşı: pencere başlığı yalnızca ön süzgeçtir (her sayfada
//! Firefox'un erişilebilirliğini uyandırmamak için). Asıl denetim belgenin
//! Firefox'un bildirdiği adresidir; kutu başka bir sayfanın içindeki çerçevedeyse
//! (üst belgelerden biri uymuyorsa) sayılmaz. Kod yazılmadan hemen önce adres
//! yeniden denetlenir, odak kutudan çıkarsa yazma durur.

use carlui_core::{
    vaultlink::{ask, Request},
    win,
};
use std::time::{Duration, Instant};
use windows::{
    core::VARIANT,
    Win32::{
        Foundation::{HWND, RECT},
        System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED},
        UI::Accessibility::*,
    },
};

/// Kasaya yollanan adres (sayfanın sorgu bilgileri yollanmaz).
pub const SITE: &str = "https://accounts.firefox.com/";
/// Doğrulama uygulamasının kodunu isteyen sayfalar. 2FA kurulumu, e-posta kodu
/// ve kurtarma kodu sayfaları bilerek yok.
const PATHS: [&str; 2] = ["signin_totp_code", "confirm_totp_reset_password"];

/// Sayfadaki kod kutusu.
pub struct Found {
    el: IUIAutomationElement,
    pub r: RECT,
    pub empty: bool,
}

impl Found {
    /// Kutunun yerini ve dolu mu olduğunu yeniden okur; kutu gittiyse `None`.
    pub fn refresh(&mut self) -> Option<()> {
        unsafe {
            self.r = self.el.CurrentBoundingRectangle().ok()?;
            self.empty = value(&self.el)?.is_empty();
        }
        Some(())
    }

    fn focused(&self) -> bool {
        unsafe { self.el.CurrentHasKeyboardFocus() }.is_ok_and(|b| b.as_bool())
    }
}

/// Adres 2FA kodu sayfası mı.
fn page_url(url: &str) -> bool {
    url.strip_prefix(SITE).is_some_and(|rest| {
        let path = rest.split(['?', '#']).next().unwrap_or_default();
        PATHS.contains(&path.trim_end_matches('/'))
    })
}

/// Başlıkta tarayıcı adından önce "mozilla" geçiyor mu
/// ("Sign in with… – Mozilla accounts — Mozilla Firefox").
fn page_title(title: &str) -> bool {
    title.rsplit_once(" — ").is_some_and(|(page, _)| page.to_lowercase().contains("mozilla"))
}

/// Öndeki pencere bakmaya değer bir Firefox penceresi mi.
pub fn candidate(hwnd: HWND, title: &str) -> bool {
    page_title(title) && win::class_name(hwnd) == "MozillaWindowClass" && win::is_browser(&win::window_exe(hwnd))
}

unsafe fn value(el: &IUIAutomationElement) -> Option<String> {
    let p: IUIAutomationValuePattern = el.GetCurrentPatternAs(UIA_ValuePatternId).ok()?;
    p.CurrentValue().ok().map(|v| v.to_string())
}

/// Belgenin kendisinin ve üstündeki bütün belgelerin adresi uyuyor mu.
unsafe fn trusted(ua: &IUIAutomation, root: &IUIAutomationElement, doc: &IUIAutomationElement) -> bool {
    let Ok(walker) = ua.RawViewWalker() else { return false };
    let mut el = doc.clone();
    for _ in 0..64 {
        if ua.CompareElements(&el, root).is_ok_and(|b| b.as_bool()) {
            return true;
        }
        let Ok(kind) = el.CurrentControlType() else { return false };
        if kind == UIA_DocumentControlTypeId && !value(&el).is_some_and(|u| page_url(&u)) {
            return false;
        }
        let Ok(up) = walker.GetParentElement(&el) else { return false };
        el = up;
    }
    false
}

/// Pencerede görünen 2FA sayfasındaki tek kod kutusu.
pub fn find(ua: &IUIAutomation, hwnd: HWND) -> Option<Found> {
    unsafe {
        let shown = ua.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(false)).ok()?;
        let of = |kind: i32| ua.CreateAndCondition(&ua.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(kind)).ok()?, &shown).ok();
        let root = ua.ElementFromHandle(hwnd).ok()?;
        let docs = root.FindAll(TreeScope_Descendants, &of(UIA_DocumentControlTypeId.0)?).ok()?;
        let doc = (0..docs.Length().ok()?).filter_map(|i| docs.GetElement(i).ok()).find(|d| value(d).is_some_and(|u| page_url(&u)))?;
        if !trusted(ua, &root, &doc) {
            return None;
        }
        let edits = doc.FindAll(TreeScope_Descendants, &of(UIA_EditControlTypeId.0)?).ok()?;
        if edits.Length().ok()? != 1 {
            return None;
        }
        let el = edits.GetElement(0).ok()?;
        if !el.CurrentIsEnabled().ok()?.as_bool() || !trusted(ua, &root, &el) {
            return None;
        }
        let mut f = Found { el, r: RECT::default(), empty: false };
        f.refresh()?;
        (f.r.right > f.r.left && f.r.bottom > f.r.top).then_some(f)
    }
}

/// Düğmeye basıldı: taze kodu alır, sayfayı yeniden doğrular, kutuyu odağa alıp
/// yazar. Kendi iş parçacığında çağrılır.
pub fn fill(hwnd: HWND) -> Result<(), String> {
    let code = ask(&Request::SiteTotp { url: SITE.into() })?.code;
    if !(6..=8).contains(&code.len()) || !code.bytes().all(|b| b.is_ascii_digit()) {
        return Err("kasadan 2FA kodu gelmedi".into());
    }
    let ua: IUIAutomation = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?
    };
    let f = find(&ua, hwnd).filter(|f| f.empty).ok_or("sayfa doğrulanamadı ya da kutu boş değil")?;
    unsafe { f.el.SetFocus() }.map_err(|e| e.to_string())?;
    let started = Instant::now();
    while !f.focused() {
        if started.elapsed() > Duration::from_millis(400) {
            return Err("kod kutusu odağı almadı".into());
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    if crate::appfill::type_code(hwnd, &code, || f.focused()) {
        Ok(())
    } else {
        Err("kod yarıda kaldı".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_code_page() {
        assert!(page_url("https://accounts.firefox.com/signin_totp_code"));
        assert!(page_url("https://accounts.firefox.com/signin_totp_code/?context=x&email=a%40b.c#y"));
        assert!(page_url("https://accounts.firefox.com/confirm_totp_reset_password"));
        for bad in [
            "",
            "http://accounts.firefox.com/signin_totp_code",
            "https://accounts.firefox.com.evil.com/signin_totp_code",
            "https://accounts.firefox.com@evil.com/signin_totp_code",
            "https://evil.com/https://accounts.firefox.com/signin_totp_code",
            "https://accounts.firefox.com:8443/signin_totp_code",
            "https://accounts-firefox.com/signin_totp_code",
            "https://accounts.firefox.com/",
            "https://accounts.firefox.com/?x=signin_totp_code",
            "https://accounts.firefox.com/signin_token_code",
            "https://accounts.firefox.com/inline_totp_setup",
            "https://accounts.firefox.com/signin_totp_code/x",
        ] {
            assert!(!page_url(bad), "{bad}");
        }
    }

    #[test]
    fn titles() {
        assert!(page_title("\u{2068}Sign in with two-step authentication\u{2069} – \u{2068}Mozilla accounts\u{2069} — Mozilla Firefox"));
        assert!(!page_title("Yeni sekme — Mozilla Firefox"));
        assert!(!page_title("Mozilla Firefox"));
    }

    /// Canlı pencere, salt okunur: `CARLUI_HWND=<ondalık> cargo test -p carlui-island live_page -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_page() {
        let hwnd = HWND(std::env::var("CARLUI_HWND").unwrap().parse::<isize>().unwrap() as _);
        let ua: IUIAutomation = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap()
        };
        for _ in 0..3 {
            let started = Instant::now();
            let f = find(&ua, hwnd);
            println!("{:?} {:?}", f.map(|f| (f.r, f.empty, f.focused())), started.elapsed());
        }
    }
}
