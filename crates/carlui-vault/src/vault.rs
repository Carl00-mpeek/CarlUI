//! Kasa dosyası ve açık oturum. Anahtar düzeni:
//!
//! ```text
//! ana parola ──Argon2id──▶ parola anahtarı ─┐
//! kurtarma anahtarı (isteğe bağlı) ─────────┼─sarar─▶ ana anahtar (rastgele)
//!                                           │
//! ana anahtar ─sarar─▶ kayıt anahtarı (her kayda ayrı, rastgele)
//! ana anahtar ─mühürler─▶ kayıt adı/kategorisi (liste için)
//! kayıt anahtarı ─mühürler─▶ kayıt alanları ve ek dosya
//! ```
//!
//! Dosya `%APPDATA%\CarlUI\vault\vault.json`; ek dosyalar `files\<id>.bin`.
//! Diskte düz metin olarak yalnızca biçim sürümü, Argon2 ayarları, kayıt
//! kimlikleri ve sayısı durur. Yazma atomiktir (geçici dosya + yer değiştirme),
//! bir önceki hali `vault.json.bak` olarak kalır.
//!
//! Kasa açıkken bellekte ana anahtar ve kayıt adları vardır; bir kaydın
//! alanları yalnızca `decrypt` çağrılınca çözülür ve dönen `Body` düşünce
//! silinir. `lock` ana anahtarı ve adları bellekten siler.

use crate::{
    crypto::{self, Error, KdfParams, Key, Result, Sealed},
    entry::{Attachment, Body, Category, Meta},
    hex, recovery,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

const FORMAT: u32 = 1;
const AAD_MK_PW: &[u8] = b"carlui-vault/1/mk/password";
const AAD_MK_REC: &[u8] = b"carlui-vault/1/mk/recovery";
const AAD_MK_HELLO: &[u8] = b"carlui-vault/1/mk/hello";
const AAD_MAIL: &[u8] = b"carlui-vault/1/mail";
/// Ek dosya üst sınırı.
pub const MAX_FILE: u64 = 25 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone)]
struct EntryRec {
    id: String,
    meta: Sealed,
    dek: Sealed,
    body: Sealed,
}

#[derive(Serialize, Deserialize, Clone)]
struct VaultFile {
    format: u32,
    kdf: KdfParams,
    mk_password: Sealed,
    #[serde(default)]
    mk_recovery: Option<Sealed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mk_hello: Option<HelloWrap>,
    /// Gmail hesapları (`Vec<mail::Link>`; 1.3.5 ve öncesinde tek `Link`),
    /// ana anahtarla mühürlü.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mail: Option<Sealed>,
    entries: Vec<EntryRec>,
}

/// Mühürlü Gmail bağlantısının içeriği.
#[derive(Deserialize)]
#[serde(untagged)]
enum StoredMail {
    Many(Vec<crate::mail::Link>),
    One(crate::mail::Link),
}

/// Listede görünen kayıt.
pub struct Item {
    pub id: String,
    pub meta: Meta,
}

struct Open {
    mk: Key,
    items: Vec<Item>,
}

pub struct Vault {
    dir: PathBuf,
    file: VaultFile,
    open: Option<Open>,
}

fn aad(kind: &str, id: &str) -> Vec<u8> {
    format!("carlui-vault/1/{kind}/{id}").into_bytes()
}

/// Windows Hello sarmalı: tuz (imzalatılan metin için) ve DPAPI'li sarmal.
#[derive(Serialize, Deserialize, Clone)]
struct HelloWrap {
    #[serde(with = "crate::hex")]
    salt: Vec<u8>,
    #[serde(with = "crate::hex")]
    blob: Vec<u8>,
}

/// Hello'ya imzalatılan sabit metin: biçim etiketi + kasaya özgü tuz.
pub fn hello_challenge(salt: &[u8]) -> Vec<u8> {
    let mut v = b"carlui-vault/1/hello/challenge/".to_vec();
    v.extend_from_slice(salt);
    v
}

/// İmzadan sarma anahtarı: SHA-256(etiket || imza).
fn hello_key(signature: &[u8]) -> Result<Key> {
    use sha2::{Digest, Sha256};
    if signature.len() < 64 {
        return Err(Error::WrongKey);
    }
    let mut h = Sha256::new();
    h.update(b"carlui-vault/1/hello/key");
    h.update(signature);
    Key::from_bytes(&h.finalize()).ok_or(Error::Corrupt)
}

fn to_json<T: Serialize>(v: &T) -> Result<Zeroizing<Vec<u8>>> {
    serde_json::to_vec(v).map(Zeroizing::new).map_err(|e| Error::Format(e.to_string()))
}

fn from_json<T: for<'a> Deserialize<'a>>(b: &[u8]) -> Result<T> {
    serde_json::from_slice(b).map_err(|_| Error::Corrupt)
}

fn io(e: std::io::Error) -> Error {
    Error::Io(e.to_string())
}

/// Önce geçici dosyaya yaz, sonra yerine koy: yarıda kalan yazma kasayı bozmasın.
fn write_atomic(path: &Path, data: &[u8], backup: bool) -> Result<()> {
    let tmp = path.with_extension("tmp");
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp).map_err(io)?;
        f.write_all(data).map_err(io)?;
        // Yeniden adlandırmadan önce diske: elektrik kesilirse yarım kasa kalmasın.
        f.sync_all().map_err(io)?;
    }
    if backup && path.exists() {
        let _ = std::fs::copy(path, path.with_extension("json.bak"));
    }
    std::fs::rename(&tmp, path).map_err(io)
}

/// `%APPDATA%\CarlUI\vault`; `CARLUI_VAULT_DIR` (deneme için) önüne geçer.
pub fn default_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("CARLUI_VAULT_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(d);
    }
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("CarlUI").join("vault")
}

impl Vault {
    fn path(&self) -> PathBuf {
        self.dir.join("vault.json")
    }

    fn blob(&self, id: &str) -> PathBuf {
        self.dir.join("files").join(format!("{id}.bin"))
    }

    pub fn exists(dir: &Path) -> bool {
        dir.join("vault.json").exists()
    }

    /// Kilitli kasayı okur.
    pub fn load(dir: &Path) -> Result<Vault> {
        let raw = std::fs::read(dir.join("vault.json")).map_err(io)?;
        let file: VaultFile = serde_json::from_slice(&raw).map_err(|e| Error::Format(e.to_string()))?;
        if file.format != FORMAT {
            return Err(Error::Format(format!("sürüm {}", file.format)));
        }
        Ok(Vault { dir: dir.to_path_buf(), file, open: None })
    }

    /// Yeni, boş ve açık bir kasa oluşturur.
    pub fn create(dir: &Path, password: &str, kdf: KdfParams) -> Result<Vault> {
        std::fs::create_dir_all(dir).map_err(io)?;
        let mk = Key::random()?;
        let pk = kdf.derive(password.as_bytes())?;
        let file = VaultFile { format: FORMAT, mk_password: crypto::wrap_key(&pk, AAD_MK_PW, &mk)?, kdf, mk_recovery: None, mk_hello: None, mail: None, entries: Vec::new() };
        let v = Vault { dir: dir.to_path_buf(), file, open: Some(Open { mk, items: Vec::new() }) };
        v.save()?;
        Ok(v)
    }

    fn save(&self) -> Result<()> {
        let data = serde_json::to_vec_pretty(&self.file).map_err(|e| Error::Format(e.to_string()))?;
        write_atomic(&self.path(), &data, true)
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn has_recovery(&self) -> bool {
        self.file.mk_recovery.is_some()
    }

    fn opened(&self) -> Result<&Open> {
        self.open.as_ref().ok_or(Error::WrongKey)
    }

    /// Ana anahtarla açar: yalnızca kayıt adları çözülür.
    fn open_with(&mut self, mk: Key) -> Result<()> {
        let mut items = Vec::with_capacity(self.file.entries.len());
        for e in &self.file.entries {
            let b = crypto::open(&mk, &aad("meta", &e.id), &e.meta)?;
            items.push(Item { id: e.id.clone(), meta: from_json(&b)? });
        }
        items.sort_by_cached_key(|i| i.meta.name.to_lowercase());
        self.open = Some(Open { mk, items });
        Ok(())
    }

    pub fn unlock(&mut self, password: &str) -> Result<()> {
        let pk = self.file.kdf.derive(password.as_bytes())?;
        let mk = crypto::unwrap_key(&pk, AAD_MK_PW, &self.file.mk_password)?;
        self.open_with(mk)
    }

    /// Parola doğru mu (kasa durumunu değiştirmez; parola değiştirirken sorulur).
    pub fn verify_password(&self, password: &str) -> bool {
        self.file.kdf.derive(password.as_bytes()).and_then(|pk| crypto::unwrap_key(&pk, AAD_MK_PW, &self.file.mk_password)).is_ok()
    }

    pub fn unlock_recovery(&mut self, text: &str) -> Result<()> {
        let rk = recovery::parse(text).ok_or(Error::WrongKey)?;
        let w = self.file.mk_recovery.as_ref().ok_or(Error::WrongKey)?;
        let mk = crypto::unwrap_key(&rk, AAD_MK_REC, w)?;
        self.open_with(mk)
    }

    /// Ana anahtarı ve adları bellekten siler.
    pub fn lock(&mut self) {
        self.open = None;
    }

    /// Yeni parola: yeni tuz ile parola sarmalı yenilenir (kayıtlara dokunulmaz).
    pub fn change_password(&mut self, password: &str) -> Result<()> {
        let kdf = KdfParams { salt: crypto::random::<16>()?.to_vec(), ..self.file.kdf.clone() };
        self.change_password_kdf(password, kdf)
    }

    fn change_password_kdf(&mut self, password: &str, kdf: KdfParams) -> Result<()> {
        let pk = kdf.derive(password.as_bytes())?;
        let w = crypto::wrap_key(&pk, AAD_MK_PW, &self.opened()?.mk)?;
        self.file.kdf = kdf;
        self.file.mk_password = w;
        self.save()
    }

    /// Yeni kurtarma anahtarı üretir (eskisi geçersiz olur) ve gösterilmek üzere döner.
    pub fn new_recovery(&mut self) -> Result<Zeroizing<String>> {
        let rk = recovery::new()?;
        self.file.mk_recovery = Some(crypto::wrap_key(&rk, AAD_MK_REC, &self.opened()?.mk)?);
        self.save()?;
        Ok(recovery::format(&rk))
    }

    pub fn remove_recovery(&mut self) -> Result<()> {
        self.opened()?;
        self.file.mk_recovery = None;
        self.save()
    }

    /// Windows Hello ile açma etkin mi.
    pub fn has_hello(&self) -> bool {
        self.file.mk_hello.is_some()
    }

    /// Hello'ya imzalatılacak metin (tuz kasaya özgü, bkz. `hello`).
    pub fn hello_challenge(&self) -> Option<Vec<u8>> {
        self.file.mk_hello.as_ref().map(|h| hello_challenge(&h.salt))
    }

    /// Ana anahtarı Hello imzasından türeyen anahtarla sarar; sarmal DPAPI ile
    /// bu Windows kullanıcısına kilitlenir. `salt` imzalatılan metnin tuzudur.
    pub fn enable_hello(&mut self, salt: &[u8], signature: &[u8]) -> Result<()> {
        let kek = hello_key(signature)?;
        let sealed = crypto::wrap_key(&kek, AAD_MK_HELLO, &self.opened()?.mk)?;
        let blob = crate::hello::protect(&to_json(&sealed)?).ok_or_else(|| Error::Format("dpapi".into()))?;
        let old = self.file.mk_hello.replace(HelloWrap { salt: salt.to_vec(), blob });
        if let Err(e) = self.save() {
            self.file.mk_hello = old;
            return Err(e);
        }
        Ok(())
    }

    pub fn unlock_hello(&mut self, signature: &[u8]) -> Result<()> {
        let w = self.file.mk_hello.as_ref().ok_or(Error::WrongKey)?;
        let json = crate::hello::unprotect(&w.blob).ok_or(Error::WrongKey)?;
        let sealed: Sealed = from_json(&json)?;
        let mk = crypto::unwrap_key(&hello_key(signature)?, AAD_MK_HELLO, &sealed)?;
        self.open_with(mk)
    }

    pub fn disable_hello(&mut self) -> Result<()> {
        if self.file.mk_hello.take().is_some() {
            self.save()?;
        }
        Ok(())
    }

    /// En az bir Gmail hesabı bağlı mı (kilitliyken de bilinir; içerik çözülmez).
    pub fn has_mail_link(&self) -> bool {
        self.file.mail.is_some()
    }

    /// Bağlı Gmail hesapları. Eski kasalardaki tek bağlantı da okunur.
    pub fn mail_links(&self) -> Result<Vec<crate::mail::Link>> {
        let mk = &self.opened()?.mk;
        match &self.file.mail {
            None => Ok(Vec::new()),
            Some(s) => Ok(match from_json::<StoredMail>(&crypto::open(mk, AAD_MAIL, s)?)? {
                StoredMail::Many(v) => v,
                StoredMail::One(l) => vec![l],
            }),
        }
    }

    /// Gmail hesaplarını yazar; liste boşsa bağlantı tümden silinir.
    /// Kaydedilemezse eski hal kalır.
    pub fn set_mail_links(&mut self, links: &[crate::mail::Link]) -> Result<()> {
        let sealed = match links {
            [] => None,
            l => Some(crypto::seal(&self.opened()?.mk, AAD_MAIL, &to_json(&l)?)?),
        };
        let old = std::mem::replace(&mut self.file.mail, sealed);
        if let Err(e) = self.save() {
            self.file.mail = old;
            return Err(e);
        }
        Ok(())
    }

    pub fn items(&self) -> &[Item] {
        self.open.as_ref().map(|o| o.items.as_slice()).unwrap_or(&[])
    }

    fn rec(&self, id: &str) -> Result<&EntryRec> {
        self.file.entries.iter().find(|e| e.id == id).ok_or(Error::Corrupt)
    }

    fn dek(&self, id: &str) -> Result<Key> {
        let mk = &self.opened()?.mk;
        crypto::open(mk, &aad("dek", id), &self.rec(id)?.dek).and_then(|b| Key::from_bytes(&b).ok_or(Error::Corrupt))
    }

    /// Yalnızca bu kaydın alanlarını çözer.
    pub fn decrypt(&self, id: &str) -> Result<Body> {
        let dek = self.dek(id)?;
        let b = crypto::open(&dek, &aad("body", id), &self.rec(id)?.body)?;
        from_json(&b)
    }

    fn seal_rec(&self, id: &str, dek: &Key, meta: &Meta, body: &Body) -> Result<EntryRec> {
        let mk = &self.opened()?.mk;
        Ok(EntryRec {
            id: id.to_string(),
            meta: crypto::seal(mk, &aad("meta", id), &to_json(meta)?)?,
            dek: crypto::wrap_key(mk, &aad("dek", id), dek)?,
            body: crypto::seal(dek, &aad("body", id), &to_json(body)?)?,
        })
    }

    fn put_item(&mut self, id: &str, meta: Meta) {
        if let Some(o) = self.open.as_mut() {
            o.items.retain(|i| i.id != id);
            o.items.push(Item { id: id.to_string(), meta });
            o.items.sort_by_cached_key(|i| i.meta.name.to_lowercase());
        }
    }

    /// Yeni kayıt: kendi rastgele anahtarıyla. Kimliği döner.
    pub fn add(&mut self, meta: Meta, body: &Body) -> Result<String> {
        let id = hex::encode(&crypto::random::<12>()?);
        let rec = self.seal_rec(&id, &Key::random()?, &meta, body)?;
        self.file.entries.push(rec);
        self.save()?;
        self.put_item(&id, meta);
        Ok(id)
    }

    /// Kaydı yeniden mühürler (yeni nonce'larla, aynı kayıt anahtarıyla).
    pub fn update(&mut self, id: &str, meta: Meta, body: &Body) -> Result<()> {
        let rec = self.seal_rec(id, &self.dek(id)?, &meta, body)?;
        let slot = self.file.entries.iter_mut().find(|e| e.id == id).ok_or(Error::Corrupt)?;
        *slot = rec;
        self.save()?;
        self.put_item(id, meta);
        Ok(())
    }

    /// Kayıtların kategorisini değiştirir (yalnızca `Meta` yeniden mühürlenir);
    /// dosya bir kez yazılır, hata olursa hiçbiri değişmez. Değişen sayısını döner.
    pub fn set_categories(&mut self, ids: &[String], category: Category) -> Result<usize> {
        let before = self.file.entries.clone();
        let mut metas = Vec::new();
        for id in ids {
            let Some(item) = self.items().iter().find(|i| &i.id == id) else { continue };
            let mut meta = item.meta.clone();
            meta.category = category;
            let sealed = crypto::seal(&self.opened()?.mk, &aad("meta", id), &to_json(&meta)?)?;
            self.file.entries.iter_mut().find(|e| &e.id == id).ok_or(Error::Corrupt)?.meta = sealed;
            metas.push((id.clone(), meta));
        }
        if metas.is_empty() {
            return Ok(0);
        }
        if let Err(e) = self.save() {
            self.file.entries = before;
            return Err(e);
        }
        let n = metas.len();
        for (id, meta) in metas {
            self.put_item(&id, meta);
        }
        Ok(n)
    }

    /// Çok kaydı tek seferde ekler (içe aktarma): hepsi mühürlenir, dosya bir kez
    /// yazılır. Eklenen kayıtların kimliklerini (verilen sırayla) döner.
    pub fn add_many(&mut self, items: Vec<(Meta, Body)>) -> Result<Vec<String>> {
        let mut recs = Vec::with_capacity(items.len());
        let mut metas = Vec::with_capacity(items.len());
        for (meta, body) in &items {
            let id = hex::encode(&crypto::random::<12>()?);
            recs.push(self.seal_rec(&id, &Key::random()?, meta, body)?);
            metas.push((id, meta.clone()));
        }
        let n = recs.len();
        self.file.entries.extend(recs);
        if let Err(e) = self.save() {
            let keep = self.file.entries.len() - n;
            self.file.entries.truncate(keep);
            return Err(e);
        }
        if let Some(o) = self.open.as_mut() {
            o.items.extend(metas.iter().map(|(id, meta)| Item { id: id.clone(), meta: meta.clone() }));
            o.items.sort_by_cached_key(|i| i.meta.name.to_lowercase());
        }
        Ok(metas.into_iter().map(|(id, _)| id).collect())
    }

    pub fn delete(&mut self, id: &str) -> Result<()> {
        self.opened()?;
        self.file.entries.retain(|e| e.id != id);
        self.save()?;
        let _ = std::fs::remove_file(self.blob(id));
        if let Some(o) = self.open.as_mut() {
            o.items.retain(|i| i.id != id);
        }
        Ok(())
    }

    /// Ek dosyayı kaydın anahtarıyla mühürleyip yazar; gövdeye konacak bilgiyi döner.
    pub fn attach(&self, id: &str, name: &str, data: &[u8]) -> Result<Attachment> {
        if data.len() as u64 > MAX_FILE {
            return Err(Error::Io(carlui_core::t!("Dosya 25 MB'tan büyük.", "File is larger than 25 MB.").into()));
        }
        let dek = self.dek(id)?;
        let s = crypto::seal(&dek, &aad("file", id), data)?;
        let path = self.blob(id);
        std::fs::create_dir_all(path.parent().unwrap_or(&self.dir)).map_err(io)?;
        write_atomic(&path, &serde_json::to_vec(&s).map_err(|e| Error::Format(e.to_string()))?, false)?;
        Ok(Attachment { name: name.to_string(), size: data.len() as u64 })
    }

    pub fn read_file(&self, id: &str) -> Result<Zeroizing<Vec<u8>>> {
        let dek = self.dek(id)?;
        let raw = std::fs::read(self.blob(id)).map_err(io)?;
        let s: Sealed = serde_json::from_slice(&raw).map_err(|_| Error::Corrupt)?;
        crypto::open(&dek, &aad("file", id), &s)
    }

    pub fn remove_file(&self, id: &str) {
        let _ = std::fs::remove_file(self.blob(id));
    }
}

#[cfg(test)]
mod tests;
