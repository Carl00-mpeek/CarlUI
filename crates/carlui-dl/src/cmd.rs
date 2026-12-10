//! İndirmeler uygulamasından adaya giden komutlar (CarlUI veri yolu,
//! `Event::Custom { name: "downloads", data }`).

use carlui_core::bus::{BusClient, Event};
use serde_json::{json, Value};

pub const EVENT: &str = "downloads";

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Add(String),
    Pause(u64),
    Resume(u64),
    Cancel(u64),
    Retry(u64),
    /// Listeden kaldır (dosyaya dokunmaz; yarım dosya silinir).
    Remove(u64),
    /// Bitmiş kayıtları temizle.
    Clear,
}

impl Cmd {
    pub fn to_json(&self) -> Value {
        match self {
            Cmd::Add(url) => json!({ "op": "add", "url": url }),
            Cmd::Pause(id) => json!({ "op": "pause", "id": id }),
            Cmd::Resume(id) => json!({ "op": "resume", "id": id }),
            Cmd::Cancel(id) => json!({ "op": "cancel", "id": id }),
            Cmd::Retry(id) => json!({ "op": "retry", "id": id }),
            Cmd::Remove(id) => json!({ "op": "remove", "id": id }),
            Cmd::Clear => json!({ "op": "clear" }),
        }
    }

    pub fn from_json(v: &Value) -> Option<Cmd> {
        let id = || v.get("id").and_then(Value::as_u64);
        Some(match v.get("op")?.as_str()? {
            "add" => Cmd::Add(v.get("url")?.as_str()?.trim().to_string()).filter_url()?,
            "pause" => Cmd::Pause(id()?),
            "resume" => Cmd::Resume(id()?),
            "cancel" => Cmd::Cancel(id()?),
            "retry" => Cmd::Retry(id()?),
            "remove" => Cmd::Remove(id()?),
            "clear" => Cmd::Clear,
            _ => return None,
        })
    }

    fn filter_url(self) -> Option<Cmd> {
        match &self {
            Cmd::Add(u) if valid_url(u) => Some(self),
            Cmd::Add(_) => None,
            _ => Some(self),
        }
    }

    /// Adaya gönderir; CarlUI çalışmıyorsa `false`.
    pub fn send(&self) -> bool {
        BusClient::send_once(&Event::Custom { name: EVENT.into(), data: self.to_json() })
    }
}

/// Yalnızca http/https ve sunucu adı olan adresler.
pub fn valid_url(u: &str) -> bool {
    crate::http::target(u.trim()).is_ok() && !u.chars().any(char::is_whitespace)
}
