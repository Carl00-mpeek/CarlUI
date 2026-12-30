//! `spotify.json`: istemci kimliği ve DPAPI ile şifrelenmiş yenileme anahtarı.
//! Şifreli veri yalnızca bu Windows kullanıcısında çözülür.

use carlui_core::{dpapi, paths};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Saved {
    #[serde(default)]
    pub client_id: String,
    /// DPAPI ile şifrelenmiş yenileme anahtarı, base64. Boşsa bağlı değil.
    #[serde(default)]
    pub refresh: String,
    /// DPAPI ile şifrelenmiş Soloist API anahtarı, base64. Boşsa Soloist kapalı.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub soloist_key: String,
}

fn file() -> PathBuf {
    paths::data_dir().join("spotify.json")
}

pub fn load() -> Saved {
    std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Önce geçici dosyaya yazılır, sonra yerine taşınır: yarım dosya kalmaz.
pub fn save(s: &Saved) -> bool {
    let path = file();
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = path.with_extension("json.tmp");
    let Ok(body) = serde_json::to_vec_pretty(s) else { return false };
    let ok = std::fs::write(&tmp, body).is_ok() && std::fs::rename(&tmp, &path).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&tmp);
        warn!("spotify.json yazılamadı");
    }
    ok
}

/// Çözülmüş yenileme anahtarı.
pub fn refresh_token(s: &Saved) -> Option<String> {
    unseal(&s.refresh)
}

pub fn set_refresh(s: &mut Saved, token: &str) -> bool {
    seal(token).map(|v| s.refresh = v).is_some()
}

/// Çözülmüş Soloist anahtarı.
pub fn soloist_key(s: &Saved) -> Option<String> {
    unseal(&s.soloist_key)
}

pub fn set_soloist_key(s: &mut Saved, key: &str) -> bool {
    seal(key).map(|v| s.soloist_key = v).is_some()
}

/// Sırrı DPAPI ile şifreler, base64 döner.
pub fn seal(secret: &str) -> Option<String> {
    dpapi::protect(secret.as_bytes()).map(|b| b64(&b, STD))
}

/// `seal` ile şifrelenmiş sır; bozuksa ya da boşsa `None`.
pub fn unseal(sealed: &str) -> Option<String> {
    let blob = b64_decode(sealed)?;
    String::from_utf8(dpapi::unprotect(&blob)?).ok().filter(|t| !t.is_empty())
}

pub const STD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
pub const URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Base64; `STD` dolgulu, `URL` dolgusuz (PKCE).
pub fn b64(data: &[u8], abc: &[u8; 64]) -> String {
    let pad = abc == STD;
    let mut o = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                o.push(abc[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else if pad {
                o.push('=');
            }
        }
    }
    o
}

pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let s = s.trim().trim_end_matches('=');
    if s.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for ch in s.bytes() {
        let v = STD.iter().position(|&x| x == ch)? as u32;
        acc = acc << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_rfc4648() {
        for (raw, enc) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE="), ("foobar", "Zm9vYmFy")] {
            assert_eq!(b64(raw.as_bytes(), STD), enc);
            if !raw.is_empty() {
                assert_eq!(b64_decode(enc).unwrap(), raw.as_bytes());
            }
        }
        assert_eq!(b64(&[0xfb, 0xff], URL), "-_8");
    }

    #[test]
    fn refresh_token_round_trips_through_dpapi() {
        let mut s = Saved::default();
        assert!(set_refresh(&mut s, "AQC-test_token"));
        assert_ne!(s.refresh, "AQC-test_token");
        assert_eq!(refresh_token(&s).as_deref(), Some("AQC-test_token"));
        assert!(set_soloist_key(&mut s, "spak_test"));
        assert!(!s.soloist_key.contains("spak_"));
        assert_eq!(soloist_key(&s).as_deref(), Some("spak_test"));
    }
}
