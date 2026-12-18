//! Bu modülün testleri.

use super::*;
use crate::entry::{Field, FieldKind};

fn tmp() -> PathBuf {
    let d = std::env::temp_dir().join(format!("carlui-vault-test-{}", hex::encode(&crypto::random::<8>().unwrap())));
    let _ = std::fs::remove_dir_all(&d);
    d
}

#[test]
fn mail_link_sealed() {
    let d = tmp();
    let mut v = Vault::create(&d, "parola-1", KdfParams::fast()).unwrap();
    assert!(!v.has_mail_link());
    let l = |e: &str| crate::mail::Link { client_id: "id".into(), client_secret: "gizli-sir".into(), refresh_token: format!("1//yenile-{e}"), email: e.into() };
    let both = vec![l("a@b.c"), l("x@y.z")];
    v.set_mail_links(&both).unwrap();
    let raw = std::fs::read_to_string(d.join("vault.json")).unwrap();
    assert!(!raw.contains("gizli-sir") && !raw.contains("yenile") && !raw.contains("a@b.c"));
    let mut w = Vault::load(&d).unwrap();
    assert!(w.has_mail_link());
    assert!(w.mail_links().is_err());
    w.unlock("parola-1").unwrap();
    assert_eq!(w.mail_links().unwrap(), both);
    w.set_mail_links(&both[1..]).unwrap();
    assert_eq!(w.mail_links().unwrap(), both[1..]);
    w.set_mail_links(&[]).unwrap();
    assert!(!Vault::load(&d).unwrap().has_mail_link());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn eski_tek_gmail_baglantisi_okunur() {
    let d = tmp();
    let mut v = Vault::create(&d, "parola-1", KdfParams::fast()).unwrap();
    let l = crate::mail::Link { client_id: "id".into(), client_secret: "sir".into(), refresh_token: "1//r".into(), email: "a@b.c".into() };
    // 1.3.5 biçimi: tek bağlantı mühürlü.
    v.file.mail = Some(crypto::seal(&v.opened().unwrap().mk, AAD_MAIL, &to_json(&l).unwrap()).unwrap());
    v.save().unwrap();
    let mut w = Vault::load(&d).unwrap();
    w.unlock("parola-1").unwrap();
    assert_eq!(w.mail_links().unwrap(), vec![l.clone()]);
    // Yazınca liste biçimine geçer.
    let mut two = w.mail_links().unwrap();
    let mut x = l.clone();
    x.email = "x@y.z".into();
    two.push(x);
    w.set_mail_links(&two).unwrap();
    let mut z = Vault::load(&d).unwrap();
    z.unlock("parola-1").unwrap();
    assert_eq!(z.mail_links().unwrap(), two);
    let _ = std::fs::remove_dir_all(&d);
}

fn sample(name: &str, secret: &str) -> (Meta, Body) {
    let mut f = Field::new("Parola", FieldKind::Secret);
    f.value = secret.into();
    (Meta { name: name.into(), category: Category::Password, updated: 1 }, Body { fields: vec![f], file: None, passkeys: Vec::new() })
}

#[test]
fn roundtrip_through_disk() {
    let d = tmp();
    let mut v = Vault::create(&d, "doğru-parola", KdfParams::fast()).unwrap();
    let (m, b) = sample("GitHub", "s3cr3t-ğüş");
    let id = v.add(m, &b).unwrap();
    let raw = std::fs::read_to_string(d.join("vault.json")).unwrap();
    assert!(!raw.contains("GitHub") && !raw.contains("s3cr3t"), "düz metin diske yazılmamalı");

    let mut v2 = Vault::load(&d).unwrap();
    assert!(!v2.is_open());
    assert!(v2.decrypt(&id).is_err(), "kilitliyken çözülmemeli");
    v2.unlock("doğru-parola").unwrap();
    assert_eq!(v2.items()[0].meta.name, "GitHub");
    assert_eq!(v2.decrypt(&id).unwrap().fields[0].value, "s3cr3t-ğüş");

    let (m, mut b) = sample("GitHub 2", "yeni");
    b.fields.push(Field::new("Not", FieldKind::Multiline));
    v2.update(&id, m, &b).unwrap();
    v2.lock();
    assert!(v2.items().is_empty());
    let mut v3 = Vault::load(&d).unwrap();
    v3.unlock("doğru-parola").unwrap();
    assert_eq!(v3.items()[0].meta.name, "GitHub 2");
    assert_eq!(v3.decrypt(&id).unwrap().fields.len(), 2);
    v3.delete(&id).unwrap();
    assert!(Vault::load(&d).unwrap().file.entries.is_empty());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn wrong_password() {
    let d = tmp();
    Vault::create(&d, "parola1", KdfParams::fast()).unwrap();
    let mut v = Vault::load(&d).unwrap();
    assert_eq!(v.unlock("parola2").err(), Some(Error::WrongKey));
    assert_eq!(v.unlock("").err(), Some(Error::WrongKey));
    assert!(!v.is_open());
    v.unlock("parola1").unwrap();
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn corrupted_data() {
    let d = tmp();
    let mut v = Vault::create(&d, "pw", KdfParams::fast()).unwrap();
    let (m, b) = sample("A", "x");
    let id = v.add(m, &b).unwrap();
    // Gövdenin bir baytını değiştir: kasa açılır ama kayıt çözülmez.
    let mut f = Vault::load(&d).unwrap().file;
    f.entries[0].body.c[3] ^= 0x40;
    std::fs::write(d.join("vault.json"), serde_json::to_vec(&f).unwrap()).unwrap();
    let mut v = Vault::load(&d).unwrap();
    v.unlock("pw").unwrap();
    assert_eq!(v.decrypt(&id).err(), Some(Error::Corrupt));
    // Adın bozulması kasayı açtırmaz (sessizce yanlış ad göstermez).
    f.entries[0].meta.c[0] ^= 1;
    std::fs::write(d.join("vault.json"), serde_json::to_vec(&f).unwrap()).unwrap();
    assert_eq!(Vault::load(&d).unwrap().unlock("pw").err(), Some(Error::Corrupt));
    // Parola sarmalının bozulması yanlış parola gibi reddedilir.
    f.entries.clear();
    f.mk_password.c[0] ^= 1;
    std::fs::write(d.join("vault.json"), serde_json::to_vec(&f).unwrap()).unwrap();
    assert_eq!(Vault::load(&d).unwrap().unlock("pw").err(), Some(Error::WrongKey));
    // Geçersiz JSON.
    std::fs::write(d.join("vault.json"), b"{bozuk").unwrap();
    assert!(matches!(Vault::load(&d).err(), Some(Error::Format(_))));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn tampered_ids_and_kdf() {
    let d = tmp();
    let mut v = Vault::create(&d, "pw", KdfParams::fast()).unwrap();
    let (m, b) = sample("A", "x");
    v.add(m, &b).unwrap();
    let good = Vault::load(&d).unwrap().file;
    // Kimlik dosya yoluna çevrilirse (files\<id>.bin) kasa hiç açılmaz:
    // ad AAD'ye bağlı olduğundan çözülmez, yol kullanılmadan reddedilir.
    let mut f = good.clone();
    f.entries[0].id = r"..\..\kotu".into();
    std::fs::write(d.join("vault.json"), serde_json::to_vec(&f).unwrap()).unwrap();
    assert_eq!(Vault::load(&d).unwrap().unlock("pw").err(), Some(Error::Corrupt));
    // Argon2 ayarları kurcalanırsa (bellek 4 GiB) donmadan reddedilir.
    let mut f = good.clone();
    f.kdf.m_kib = 4 * 1024 * 1024;
    std::fs::write(d.join("vault.json"), serde_json::to_vec(&f).unwrap()).unwrap();
    assert!(matches!(Vault::load(&d).unwrap().unlock("pw").err(), Some(Error::Format(_))));
    // Biçim sürümü değiştirilirse yüklenmez.
    let mut f = good.clone();
    f.format = 99;
    std::fs::write(d.join("vault.json"), serde_json::to_vec(&f).unwrap()).unwrap();
    assert!(Vault::load(&d).is_err());
    // Kesilmiş dosya.
    let raw = serde_json::to_vec(&good).unwrap();
    std::fs::write(d.join("vault.json"), &raw[..raw.len() / 2]).unwrap();
    assert!(Vault::load(&d).is_err());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn per_entry_keys_are_separate() {
    let d = tmp();
    let mut v = Vault::create(&d, "pw", KdfParams::fast()).unwrap();
    let (m1, b1) = sample("Bir", "birinci");
    let (m2, b2) = sample("İki", "ikinci");
    let a = v.add(m1, &b1).unwrap();
    let b = v.add(m2, &b2).unwrap();
    let ka = v.dek(&a).unwrap();
    let kb = v.dek(&b).unwrap();
    assert_ne!(ka, kb, "her kaydın kendi anahtarı olmalı");
    // A'nın anahtarı B'nin gövdesini açamaz.
    assert!(crypto::open(&ka, &aad("body", &b), &v.rec(&b).unwrap().body).is_err());
    // Gövdeler yer değiştirilirse (AAD kimliğe bağlı) çözülmez.
    let mut f = v.file.clone();
    let (x, y) = (f.entries[0].body.clone(), f.entries[1].body.clone());
    f.entries[0].body = y;
    f.entries[1].body = x;
    std::fs::write(d.join("vault.json"), serde_json::to_vec(&f).unwrap()).unwrap();
    let mut v2 = Vault::load(&d).unwrap();
    v2.unlock("pw").unwrap();
    assert!(v2.decrypt(&a).is_err() && v2.decrypt(&b).is_err());
    // Bir kaydın gövdesi bozuksa diğeri etkilenmez.
    let mut f = v.file.clone();
    let i = f.entries.iter().position(|e| e.id == a).unwrap();
    f.entries[i].body.c[0] ^= 1;
    std::fs::write(d.join("vault.json"), serde_json::to_vec(&f).unwrap()).unwrap();
    let mut v3 = Vault::load(&d).unwrap();
    v3.unlock("pw").unwrap();
    assert!(v3.decrypt(&a).is_err());
    assert_eq!(v3.decrypt(&b).unwrap().fields[0].value, "ikinci");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn recovery_and_password_change() {
    let d = tmp();
    let mut v = Vault::create(&d, "eski", KdfParams::fast()).unwrap();
    let (m, b) = sample("A", "değer");
    let id = v.add(m, &b).unwrap();
    let key = v.new_recovery().unwrap();
    let mut v2 = Vault::load(&d).unwrap();
    assert_eq!(v2.unlock_recovery("0000-1111").err(), Some(Error::WrongKey));
    v2.unlock_recovery(&key).unwrap();
    assert_eq!(v2.decrypt(&id).unwrap().fields[0].value, "değer");
    v2.change_password_kdf("yeni", KdfParams::fast()).unwrap();
    let mut v3 = Vault::load(&d).unwrap();
    assert_eq!(v3.unlock("eski").err(), Some(Error::WrongKey));
    v3.unlock("yeni").unwrap();
    // Yeni kurtarma anahtarı eskisini geçersiz kılar; kaldırınca hiçbiri çalışmaz.
    let key2 = v3.new_recovery().unwrap();
    assert!(Vault::load(&d).unwrap().unlock_recovery(&key).is_err());
    assert!(Vault::load(&d).unwrap().unlock_recovery(&key2).is_ok());
    v3.remove_recovery().unwrap();
    assert!(Vault::load(&d).unwrap().unlock_recovery(&key2).is_err());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn add_many_writes_once() {
    let d = tmp();
    let mut v = Vault::create(&d, "pw", KdfParams::fast()).unwrap();
    let items: Vec<_> = (0..50).map(|i| sample(&format!("K{i:02}"), "x")).collect();
    assert_eq!(v.add_many(items).unwrap().len(), 50);
    assert_eq!(v.items().len(), 50);
    let mut v2 = Vault::load(&d).unwrap();
    v2.unlock("pw").unwrap();
    assert_eq!(v2.items().len(), 50);
    assert_eq!(v2.items()[0].meta.name, "K00");
    let id = v2.items()[7].id.clone();
    assert_eq!(v2.decrypt(&id).unwrap().fields[0].value, "x");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn import_round_trip() {
    // Dosyadan kasaya: içe aktarılan kayıtlar şifreli yazılır, geri açılır
    // ve ikinci aktarımda "kasada var" sayılır (karttaki biçim yükseltmesi dahil).
    use crate::import;
    let csv = "name,url,username,password,note\nRoblox,https://www.roblox.com/login,carl,Gizli-Parola-123,\n";
    let json = r#"{"encrypted":false,"items":[{"type":3,"name":"Ziraat","card":{"cardholderName":"CARL","number":"4111 1111 1111 1111","expMonth":"4","expYear":"2027","code":"123"}}]}"#;
    let d = tmp();
    let mut v = Vault::create(&d, "pw", KdfParams::fast()).unwrap();
    let mut keys = Vec::new();
    for data in [csv.as_bytes(), json.as_bytes()] {
        let b = import::parse(data).unwrap();
        let items: Vec<_> = b
            .items
            .into_iter()
            .map(|i| {
                keys.push(import::key(i.meta.category, &i.meta.name, &i.body));
                let mut body = i.body.clone();
                crate::card::upgrade(i.meta.category, &mut body);
                (i.meta.clone(), body)
            })
            .collect();
        v.add_many(items).unwrap();
    }
    assert_eq!(v.items().len(), 2);
    for f in std::fs::read_dir(&d).unwrap() {
        let raw = std::fs::read(f.unwrap().path()).unwrap();
        assert!(!raw.windows(10).any(|w| w == b"Gizli-Paro"), "parola düz yazılmamalı");
        assert!(!raw.windows(8).any(|w| w == b"41111111"), "kart no düz yazılmamalı");
    }
    let mut v2 = Vault::load(&d).unwrap();
    v2.unlock("pw").unwrap();
    for (it, k) in v2.items().iter().zip(&keys) {
        let body = v2.decrypt(&it.id).unwrap();
        assert_eq!(&import::key(it.meta.category, &it.meta.name, &body), k, "{} tekrar eklenirdi", it.meta.name);
    }
    let card = v2.items().iter().find(|i| i.meta.category == crate::entry::Category::Card).unwrap();
    let body = v2.decrypt(&card.id).unwrap();
    assert_eq!(crate::card::Part::NumberSpaced.value(&body).unwrap().as_str(), "4111 1111 1111 1111");
    assert_eq!(crate::card::Part::MmYyyy.value(&body).unwrap().as_str(), "04/2027");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn set_categories_persists() {
    let d = tmp();
    let mut v = Vault::create(&d, "pw", KdfParams::fast()).unwrap();
    let a = v.add(sample("Gmail", "x").0, &sample("Gmail", "x").1).unwrap();
    let b = v.add(sample("GitHub", "y").0, &sample("GitHub", "y").1).unwrap();
    assert_eq!(v.set_categories(&[a.clone(), "yok".into()], Category::Email).unwrap(), 1);
    let mut v2 = Vault::load(&d).unwrap();
    v2.unlock("pw").unwrap();
    let cat = |id: &str| v2.items().iter().find(|i| i.id == id).unwrap().meta.category;
    assert_eq!((cat(&a), cat(&b)), (Category::Email, Category::Password));
    assert_eq!(v2.decrypt(&a).unwrap().fields[0].value, "x", "içerik bozulmaz");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn attachments() {
    let d = tmp();
    let mut v = Vault::create(&d, "pw", KdfParams::fast()).unwrap();
    let (m, b) = sample("Dosya", "");
    let id = v.add(m, &b).unwrap();
    let data = b"PDF gizli icerik".to_vec();
    let att = v.attach(&id, "belge.pdf", &data).unwrap();
    assert_eq!(att.size, data.len() as u64);
    let raw = std::fs::read(v.blob(&id)).unwrap();
    assert!(!raw.windows(5).any(|w| w == b"gizli"));
    assert_eq!(&v.read_file(&id).unwrap()[..], &data[..]);
    let (m2, b2) = sample("Başka", "");
    let other = v.add(m2, &b2).unwrap();
    std::fs::copy(v.blob(&id), v.blob(&other)).unwrap();
    assert!(v.read_file(&other).is_err(), "başka kaydın dosyası açılmamalı");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn hello_imzasiyla_acilir() {
    let d = tmp();
    let mut v = Vault::create(&d, "doğru-parola", KdfParams::fast()).unwrap();
    let (m, b) = sample("GitHub", "x");
    v.add(m, &b).unwrap();
    assert!(!v.has_hello());
    let sig = [7u8; 256];
    v.enable_hello(b"tuz-tuz-tuz-tuz!", &sig).unwrap();
    assert_eq!(v.hello_challenge().unwrap(), hello_challenge(b"tuz-tuz-tuz-tuz!"));

    let mut v2 = Vault::load(&d).unwrap();
    assert!(v2.has_hello());
    assert_eq!(v2.unlock_hello(&[8u8; 256]), Err(Error::WrongKey));
    assert_eq!(v2.unlock_hello(&[7u8; 16]), Err(Error::WrongKey), "kısa imza reddedilir");
    v2.unlock_hello(&sig).unwrap();
    assert_eq!(v2.items().len(), 1);
    // Parola değişse de Hello sarmalı geçerli kalır (ana anahtar aynı).
    v2.change_password("yeni-parola-123").unwrap();
    let mut v3 = Vault::load(&d).unwrap();
    v3.unlock_hello(&sig).unwrap();
    v3.disable_hello().unwrap();
    assert!(!Vault::load(&d).unwrap().has_hello());
    let _ = std::fs::remove_dir_all(&d);
}
