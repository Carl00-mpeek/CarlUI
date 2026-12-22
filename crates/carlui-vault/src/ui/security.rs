//! Güvenlik sayfası: ana parolayı değiştir, kurtarma anahtarı oluştur/kaldır,
//! içe ve dışa aktarma (şifreli `.carlvault` yedeği ya da şifresiz CSV/JSON),
//! otomatik kilit bilgisi (süre Ayarlar > Araçlar > Carl Vault'tan değişir).

use super::{clipped, input, list::column, para, primary, P};
use crate::app::{Act, App, Focus};
use carlui_core::t;
use carlui_ui::paint::{Align, GREEN, ORANGE, R, TEXT};
use carlui_vault::export::Kind;

fn section(p: &P, title: &str, x: f32, y: &mut f32, w: f32) {
    *y += 10.0;
    p.text(title, R::new(x + 2.0, *y, w, 22.0), 14.0, true, TEXT, 0.85, Align::Left);
    *y += 30.0;
}

pub fn paint(app: &App, p: &mut P, w: f32, h: f32) -> f32 {
    let (x, cw) = column(w);
    p.text(t!("Güvenlik", "Security"), R::new(x, 18.0, cw, 38.0), 22.0, true, TEXT, 0.95, Align::Left);
    let Some(v) = app.vault.as_ref() else { return 0.0 };
    let clip = R::new(super::SIDEBAR, 70.0, w - super::SIDEBAR, h - 70.0);
    let mut y = clip.y + 6.0 - app.scroll;
    clipped(p, clip, |p| {
        section(p, t!("Ana parola", "Master password"), x, &mut y, cw);
        let fw = cw.min(420.0);
        input(p, app, R::new(x, y, fw, 38.0), Focus::Form(2), true, t!("Mevcut parola", "Current password"));
        y += 46.0;
        input(p, app, R::new(x, y, fw, 38.0), Focus::Form(0), true, t!("Yeni parola (en az 8 karakter)", "New password (at least 8 characters)"));
        y += 46.0;
        input(p, app, R::new(x, y, fw, 38.0), Focus::Form(1), true, t!("Yeni parolayı tekrar yaz", "Type the new password again"));
        y += 50.0;
        if let Some(s) = app.wait_left() {
            y += para(p, &t!(format!("Çok fazla yanlış deneme. {s} sn bekleyin."), format!("Too many wrong attempts. Wait {s} s.")), x, y, fw, 12.5, ORANGE, 0.95) + 4.0;
        } else if let Some(e) = &app.error {
            y += para(p, e, x, y, fw, 12.5, ORANGE, 0.95) + 4.0;
        }
        primary(p, R::new(x, y, 180.0, 36.0), t!("Parolayı değiştir", "Change password"), Act::ChangePassword, app.wait_left().is_none());
        y += 50.0;

        section(p, t!("Kurtarma anahtarı", "Recovery key"), x, &mut y, cw);
        let (msg, col) = if v.has_recovery() { (t!("Kurtarma anahtarı var.", "A recovery key is set."), GREEN) } else { (t!("Kurtarma anahtarı yok.", "No recovery key."), ORANGE) };
        p.text(msg, R::new(x + 2.0, y, cw, 22.0), 13.0, true, col, 0.95, Align::Left);
        y += 28.0;
        y += para(
            p,
            t!(
                "Parolanı unutursan kasayı yalnızca bu anahtar açar. Yeni anahtar oluşturunca eskisi geçersiz olur. Hem parolayı hem anahtarı kaybedersen verilerin kurtarılamaz.",
                "If you forget your password, only this key opens the vault. Creating a new key invalidates the old one. If you lose both the password and the key, your data can't be recovered."
            ),
            x,
            y,
            cw,
            12.5,
            TEXT,
            0.6,
        ) + 10.0;
        let label = if v.has_recovery() { t!("Yeni anahtar oluştur", "Create a new key") } else { t!("Anahtar oluştur", "Create key") };
        p.button(R::new(x, y, 190.0, 34.0), Some('\u{E8D7}'), label, Act::NewRecovery, true, false);
        if v.has_recovery() {
            let l = if app.confirm_remove_recovery { t!("Emin misin?", "Sure?") } else { t!("Anahtarı kaldır", "Remove key") };
            p.button(R::new(x + 200.0, y, 160.0, 34.0), None, l, Act::RemoveRecovery, true, true);
        }
        y += 50.0;

        if app.hello_supported() {
            y = hello(app, p, x, y, cw);
        }
        y = leaks(app, p, x, y, cw);
        y = mail(app, p, x, y, cw);

        section(p, t!("İçe aktar", "Import"), x, &mut y, cw);
        y += para(
            p,
            t!(
                "Bir Carl Vault yedeğini (.carlvault) ya da başka bir parola yöneticisinin veya 2FA uygulamasının dışa aktarım dosyasını seç. Önce bir önizleme görürsün; kasada zaten olan kayıtlar tekrar eklenmez.",
                "Pick a Carl Vault backup (.carlvault) or an export file from another password manager or 2FA app. You'll see a preview first; items already in the vault aren't added again."
            ),
            x,
            y,
            cw,
            12.5,
            TEXT,
            0.6,
        ) + 4.0;
        y += para(
            p,
            t!(
                "Parola: Bitwarden (JSON/CSV), Chrome, Edge, Brave, Firefox, 1Password, LastPass, KeePass, Proton Pass, Dashlane, NordPass (CSV). 2FA: Aegis, 2FAS, andOTP (şifresiz yedek), otpauth listesi; Google Authenticator için aktarım QR'ının ekran görüntüsünü al.",
                "Passwords: Bitwarden (JSON/CSV), Chrome, Edge, Brave, Firefox, 1Password, LastPass, KeePass, Proton Pass, Dashlane, NordPass (CSV). 2FA: Aegis, 2FAS, andOTP (unencrypted backup), otpauth lists; for Google Authenticator, take a screenshot of its export QR."
            ),
            x,
            y,
            cw,
            12.0,
            TEXT,
            0.45,
        ) + 10.0;
        if let Some(e) = &app.import_error {
            y += para(p, e, x, y, cw, 12.5, ORANGE, 0.95) + 6.0;
        }
        p.button(R::new(x, y, 210.0, 34.0), Some('\u{E8B5}'), t!("Dosyadan içe aktar…", "Import from file…"), Act::Import, true, false);
        y += 50.0;

        y = export(app, p, x, y, cw);

        section(p, t!("Otomatik kilit", "Auto-lock"), x, &mut y, cw);
        let c = &app.cfg.vault;
        let mins = c.auto_lock_minutes.max(1);
        let sleep = if c.lock_on_sleep { t!(" Uyku ve oturum kilidinde de kilitlenir.", " Also locks on sleep and when the session is locked.") } else { "" };
        y += para(p, &t!(format!("{mins} dakika boşta kalınca kilitlenir.{sleep}"), format!("Locks after {mins} minutes idle.{sleep}")), x, y, cw, 13.0, TEXT, 0.75) + 8.0;
        p.button(R::new(x, y, 190.0, 34.0), Some('\u{E713}'), t!("Ayarlarda değiştir", "Change in Settings"), Act::OpenSettings, true, false);
        y += 50.0;
        para(
            p,
            t!(
                "Kasa yalnızca bu bilgisayarda, %APPDATA%\\CarlUI\\vault içinde şifreli durur. Kasa verisi sunucuya gönderilmez (Gmail bağlıysa yalnızca Google'dan posta okunur).Hiçbir yazılım mutlak güvenlik sağlayamaz; bilgisayarını güncel ve temiz tut.",
                "The vault is stored encrypted only on this computer, in %APPDATA%\\CarlUI\\vault. Vault data isn't sent to a server (with Gmail connected, mail is only read from Google).No software can promise absolute security; keep your computer updated and clean."
            ),
            x,
            y,
            cw,
            12.0,
            TEXT,
            0.45,
        );
        y += 60.0;
    });
    (y + app.scroll - clip.y + 20.0 - clip.h).max(0.0)
}

/// "Windows Hello" bölümü: yüz, parmak izi ya da PIN ile açmayı aç/kapat.
fn hello(app: &App, p: &mut P, x: f32, mut y: f32, cw: f32) -> f32 {
    section(p, "Windows Hello", x, &mut y, cw);
    let on = app.vault.as_ref().is_some_and(|v| v.has_hello());
    let (msg, col) = if on { (t!("Windows Hello ile açma etkin.", "Windows Hello unlock is on."), GREEN) } else { (t!("Windows Hello ile açma kapalı.", "Windows Hello unlock is off."), TEXT) };
    p.text(msg, R::new(x + 2.0, y, cw, 22.0), 13.0, true, col, 0.95, Align::Left);
    y += 28.0;
    y += para(
        p,
        t!(
            "Kasa ana parola yerine yüz, parmak izi ya da Windows PIN'iyle açılır. Anahtar bu bilgisayarın güvenlik yongasında ve bu Windows kullanıcısında kalır; başka bilgisayara taşınmaz. Ana parola her zaman çalışır.",
            "Open the vault with your face, fingerprint or Windows PIN instead of the master password. The key stays in this computer's security chip and this Windows user; it doesn't move to another computer. The master password always works."
        ),
        x,
        y,
        cw,
        12.5,
        TEXT,
        0.6,
    ) + 10.0;
    let label = if app.hello_busy {
        t!("Windows Hello bekleniyor…", "Waiting for Windows Hello…")
    } else if on {
        t!("Kapat", "Turn off")
    } else {
        t!("Etkinleştir", "Turn on")
    };
    p.button(R::new(x, y, 210.0, 34.0), Some('\u{E8D7}'), label, Act::HelloToggle, !app.hello_busy, on);
    y + 50.0
}

/// "Sızıntı denetimi" bölümü: parolalar bilinen veri sızıntılarında var mı.
fn leaks(app: &App, p: &mut P, mut x: f32, mut y: f32, cw: f32) -> f32 {
    section(p, t!("Sızıntı denetimi", "Breach check"), x, &mut y, cw);
    y += para(
        p,
        t!(
            "Parolalarının bilinen veri sızıntılarında yayınlanıp yayınlanmadığını Have I Been Pwned ile denetler. Parolan gönderilmez: yalnızca SHA-1 özetinin ilk 5 karakteri gider, eşleşme bu bilgisayarda aranır. İstek yalnızca düğmeye basınca yapılır.",
            "Checks whether your passwords appear in known data breaches using Have I Been Pwned. Your password is never sent: only the first 5 characters of its SHA-1 hash go out, and the match is done on this computer. The request is made only when you press the button."
        ),
        x,
        y,
        cw,
        12.5,
        TEXT,
        0.6,
    ) + 10.0;
    let busy = app.leak.busy;
    let label = if busy { t!("Denetleniyor…", "Checking…") } else { t!("Parolaları denetle", "Check passwords") };
    p.button(R::new(x, y, 210.0, 34.0), Some('\u{E721}'), label, Act::LeakCheck, !busy, false);
    y += 46.0;
    let Some((r, _)) = &app.leak.report else { return y + 4.0 };
    if r.found.is_empty() && r.failed == 0 {
        p.text(&t!(format!("{} parola denetlendi, hiçbiri sızıntılarda yok.", r.checked), format!("{} passwords checked, none found in breaches.", r.checked)), R::new(x + 2.0, y, cw, 22.0), 13.0, true, GREEN, 0.95, Align::Left);
        return y + 36.0;
    }
    if !r.found.is_empty() {
        y += para(
            p,
            &t!(
                format!("{} parola sızıntılarda görülmüş. Bunları hemen değiştir:", r.found.len()),
                format!("{} passwords appear in breaches. Change them now:", r.found.len())
            ),
            x,
            y,
            cw,
            13.0,
            ORANGE,
            0.95,
        ) + 6.0;
        x += 8.0;
        for f in &r.found {
            let label = t!(format!("{}  ({} kez)", f.name, f.count), format!("{}  ({} times)", f.name, f.count));
            super::link(p, R::new(x, y, cw - 8.0, 24.0), &label, Act::Edit(f.id.clone()));
            y += 26.0;
        }
        x -= 8.0;
        y += 4.0;
    }
    if r.failed > 0 {
        y += para(
            p,
            &t!(format!("{} parola denetlenemedi (bağlantı yok mu?).", r.failed), format!("{} passwords couldn't be checked (no connection?).", r.failed)),
            x,
            y,
            cw,
            12.5,
            ORANGE,
            0.9,
        ) + 4.0;
    }
    y + 14.0
}

/// "E-posta kodları" bölümü: bağlı Gmail hesapları (ekle/kaldır) ya da
/// adım adım ilk kurulum.
fn mail(app: &App, p: &mut P, x: f32, mut y: f32, cw: f32) -> f32 {
    section(p, t!("E-posta kodları (Gmail)", "Email codes (Gmail)"), x, &mut y, cw);
    let accounts = app.mail_accounts();
    let (msg, col) = match accounts.len() {
        0 => (t!("Gmail bağlı değil.", "Gmail isn't connected.").to_string(), TEXT),
        1 => (t!("1 hesap bağlı.", "1 account connected.").to_string(), GREEN),
        n => (t!(format!("{n} hesap bağlı."), format!("{n} accounts connected.")), GREEN),
    };
    p.text(&msg, R::new(x + 2.0, y, cw, 22.0), 13.0, true, col, 0.95, Align::Left);
    y += 28.0;
    y += para(
        p,
        t!(
            "Siteler girişte e-postana kod yollayınca eklenti kod kutusunun yanında \"Vault: 123456\" gösterir; basınca yazılır. Masaüstü uygulamalarında (Steam Guard…) adanın düğmesi \"Kod 123456\" olur. Kasa yalnızca açıkken, kod istenirken ve yalnızca okuma izniyle, bağlı tüm hesaplarda son 15 dakikadaki postalara bakar. Posta içeriği kaydedilmez; bağlantı anahtarları kasanın içinde şifreli durur.",
            "When a site emails you a sign-in code, the extension shows \"Vault: 123456\" next to the code box; press it to fill. In desktop apps (Steam Guard…) the island button turns into \"Code 123456\". The vault looks only while it's unlocked, only while a code is being asked for, and only at the last 15 minutes of mail in every connected account, with read-only access. Mail content isn't stored; the connection keys stay encrypted inside the vault."
        ),
        x,
        y,
        cw,
        12.5,
        TEXT,
        0.6,
    ) + 10.0;
    if let Some(e) = &app.mail.error {
        y += para(p, e, x, y, cw, 12.5, ORANGE, 0.95) + 6.0;
    }
    if !accounts.is_empty() {
        let bw = 150.0;
        for a in &accounts {
            p.text(a, R::new(x + 2.0, y + 6.0, (cw - bw - 12.0).max(80.0), 22.0), 13.0, false, TEXT, 0.9, Align::Left);
            let sure = app.confirm_mail_remove.as_deref() == Some(a.as_str());
            let l = if sure { t!("Emin misin?", "Sure?") } else { t!("Kaldır", "Remove") };
            p.button(R::new(x + cw.min(560.0) - bw, y, bw, 32.0), Some('\u{E8BB}'), l, Act::MailRemove(a.clone()), true, true);
            y += 38.0;
            if let Some(e) = app.mail.errors.get(a) {
                y += para(p, e, x + 2.0, y - 2.0, cw, 12.0, ORANGE, 0.9) + 6.0;
            }
        }
        y += 6.0;
        if app.mail.connecting {
            y = waiting(p, x, y);
        } else {
            p.button(R::new(x, y, 210.0, 34.0), Some('\u{E710}'), t!("Başka hesap ekle", "Add another account"), Act::MailConnect, true, false);
            y += 42.0;
        }
        y += para(
            p,
            t!(
                "Yeni hesap aynı Google istemcisiyle bağlanır; tarayıcıda hangi hesabı seçersen o eklenir. Google \"Erişim engellendi … doğrulama sürecini tamamlamadı\" (403 access_denied) derse uygulaman hâlâ test modundadır: Kitle sayfasında \"Uygulamayı yayınla\"ya bas ya da yeni adresi \"Test kullanıcıları\"na ekle, sonra yeniden dene.",
                "New accounts use the same Google client; whichever account you pick in the browser is added. If Google says \"Access blocked … has not completed the verification process\" (403 access_denied), your app is still in testing: press \"Publish app\" on the Audience page or add the new address under \"Test users\", then try again."
            ),
            x,
            y,
            cw,
            12.0,
            TEXT,
            0.55,
        ) + 8.0;
        p.button(R::new(x, y, 210.0, 32.0), Some('\u{E8A7}'), t!("Kitle sayfasını aç", "Open the Audience page"), Act::MailAudience, true, false);
        return y + 46.0;
    }

    // İlk kurulum: her adımın düğmesi Google Cloud'da doğru sayfayı açar.
    y += para(
        p,
        t!(
            "Bir kez kurulur (yaklaşık 5 dakika). Gmail'e kendi Google Cloud projen üzerinden bağlanılır; kimse aracı olmaz. Her düğme Google Cloud'da ilgili sayfayı açar:",
            "Set up once (about 5 minutes). Gmail is reached through your own Google Cloud project; there's no middleman. Each button opens the right page in Google Cloud:"
        ),
        x,
        y,
        cw,
        12.5,
        TEXT,
        0.75,
    ) + 10.0;
    let steps = [
        t!("Yeni bir proje oluştur (adı önemli değil).", "Create a new project (any name)."),
        t!("Gmail API'de \"Etkinleştir\"e bas.", "Press \"Enable\" on the Gmail API."),
        t!(
            "\"Başlayın\"a bas: uygulama adı ve e-postanı yaz, kitle \"Harici\" olsun. Sonra \"Kitle\" sayfasında \"Uygulamayı yayınla\"ya bas (yoksa bağlantı 7 günde düşer).",
            "Press \"Get started\": enter an app name and your email, audience \"External\". Then press \"Publish app\" on the \"Audience\" page (otherwise the connection drops after 7 days)."
        ),
        t!(
            "İstemci oluştur: uygulama türü \"Masaüstü uygulaması\". Oluşunca \"JSON'u indir\"e bas.",
            "Create a client: application type \"Desktop app\". When it's created, press \"Download JSON\"."
        ),
    ];
    let bw = 96.0;
    for (i, s) in steps.iter().enumerate() {
        let done = app.mail.steps[i];
        let (g, l) = if done { ('\u{E73E}', t!("Açıldı", "Opened")) } else { ('\u{E8A7}', t!("Aç", "Open")) };
        p.button(R::new(x, y, bw, 30.0), Some(g), l, Act::MailStep(i), true, false);
        let h = para(p, &format!("{}. {s}", i + 1), x + bw + 12.0, y + 6.0, cw - bw - 12.0, 12.5, TEXT, if done { 0.55 } else { 0.85 });
        y += h.max(24.0) + 16.0;
    }
    p.button(R::new(x, y, 220.0, 34.0), Some('\u{E8E5}'), t!("İndirilen JSON'u seç…", "Pick the downloaded JSON…"), Act::MailPickJson, true, false);
    y += 42.0;
    y += para(p, t!("ya da kimliği ve sırrı elle yapıştır:", "or paste the ID and secret by hand:"), x, y, cw, 12.0, TEXT, 0.45) + 8.0;
    let fw = cw.min(420.0);
    input(p, app, R::new(x, y, fw, 38.0), Focus::Form(4), false, t!("İstemci kimliği (….apps.googleusercontent.com)", "Client ID (….apps.googleusercontent.com)"));
    y += 46.0;
    input(p, app, R::new(x, y, fw, 38.0), Focus::Form(5), true, t!("İstemci sırrı", "Client secret"));
    y += 50.0;
    if app.mail.connecting {
        y = waiting(p, x, y);
    } else {
        primary(p, R::new(x, y, 180.0, 36.0), t!("Gmail'i bağla", "Connect Gmail"), Act::MailConnect, true);
        y += 46.0;
    }
    y += para(
        p,
        t!(
            "Google \"Bu uygulama doğrulanmadı\" derse \"Gelişmiş\" → \"devam et\"e bas: uygulama senin kendi projen. Ayrıntı: KURULUM.md.",
            "If Google says \"This app isn't verified\", press \"Advanced\" → \"continue\": the app is your own project. Details: KURULUM.md."
        ),
        x,
        y,
        cw,
        12.0,
        TEXT,
        0.45,
    );
    y + 18.0
}

/// Tarayıcıda onay beklenirken: bekleme ve vazgeç düğmeleri.
fn waiting(p: &mut P, x: f32, y: f32) -> f32 {
    p.button(R::new(x, y, 230.0, 34.0), None, t!("Tarayıcıda onay bekleniyor…", "Waiting for approval…"), Act::MailConnect, false, false);
    p.button(R::new(x + 240.0, y, 110.0, 34.0), None, t!("Vazgeç", "Cancel"), Act::MailCancel, true, false);
    y + 42.0
}

/// "Dışa aktar" bölümü: biçim, parola seçimi, ana parola ve düğme.
fn export(app: &App, p: &mut P, x: f32, mut y: f32, cw: f32) -> f32 {
    section(p, t!("Dışa aktar", "Export"), x, &mut y, cw);
    let kind = app.export_kind;
    let items: Vec<(&str, Act)> = Kind::ALL.iter().map(|k| (k.title(), Act::ExportKind(*k))).collect();
    let sel = Kind::ALL.iter().position(|k| *k == kind).unwrap_or(0);
    p.segments(R::new(x, y, cw.min(420.0), 34.0), &items, sel);
    y += 46.0;
    if kind.encrypted() {
        y += para(
            p,
            t!(
                "Tüm kayıtlar ve ek dosyalar tek bir şifreli dosyaya yazılır. Geri yüklemek için bu sayfadaki \"Dosyadan içe aktar…\" ile dosyayı seç.",
                "All items and attachments are written to a single encrypted file. To restore, pick the file with \"Import from file…\" on this page."
            ),
            x,
            y,
            cw,
            12.5,
            TEXT,
            0.6,
        ) + 8.0;
        p.toggle(
            x,
            y,
            t!("Yedek için güçlü bir parola üret (ana parola yerine)", "Generate a strong password for the backup (instead of the master password)"),
            app.export_generated,
            Act::ToggleExportGenerated,
        );
        y += 32.0;
        let note = if app.export_generated {
            t!("Üretilen parola yalnızca bir kez gösterilir. Onu kaybedersen yedek açılamaz.", "The generated password is shown only once. If you lose it, the backup can't be opened.")
        } else {
            t!(
                "Yedek, şu anki ana parolanla şifrelenir. Parolanı sonra değiştirsen de yedeği eski parolayla açarsın.",
                "The backup is encrypted with your current master password. If you change it later, open the backup with the old one."
            )
        };
        y += para(p, note, x, y, cw, 12.0, TEXT, 0.5) + 10.0;
    } else {
        y += para(
            p,
            &t!(
                format!("Dikkat: {} dosyası ŞİFRELENMEZ. Parolalar, 2FA anahtarları ve notlar düz metin olarak yazılır; dosyayı açan herkes okuyabilir. Ek dosyalar ve passkey'ler dahil edilmez. Başka bir uygulamaya aktardıktan sonra dosyayı hemen sil.", kind.title()),
                format!("Warning: the {} file is NOT encrypted. Passwords, 2FA secrets and notes are written as plain text; anyone who opens the file can read them. Attachments and passkeys aren't included. Delete the file as soon as you've imported it elsewhere.", kind.title())
            ),
            x,
            y,
            cw,
            12.5,
            ORANGE,
            0.95,
        ) + 10.0;
    }
    let fw = cw.min(420.0);
    input(p, app, R::new(x, y, fw, 38.0), Focus::Form(3), true, t!("Onay için ana parola", "Master password to confirm"));
    y += 50.0;
    if let Some(s) = app.wait_left() {
        y += para(p, &t!(format!("Çok fazla yanlış deneme. {s} sn bekleyin."), format!("Too many wrong attempts. Wait {s} s.")), x, y, fw, 12.5, ORANGE, 0.95) + 4.0;
    } else if let Some(e) = &app.export_error {
        y += para(p, e, x, y, fw, 12.5, ORANGE, 0.95) + 4.0;
    }
    let label = if kind.encrypted() { t!("Yedeği dışa aktar…", "Export backup…") } else { t!("Şifresiz dışa aktar…", "Export unencrypted…") };
    primary(p, R::new(x, y, 210.0, 36.0), label, Act::Export, app.wait_left().is_none());
    y + 50.0
}
