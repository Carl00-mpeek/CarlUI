//! Çalınacak cihazın seçimi: Soloist açıksa önce o ("CarlUI"), yoksa bu
//! bilgisayardaki Spotify masaüstü uygulaması.

/// `/v1/me/player/devices`'taki bir cihaz.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// "Computer", "Smartphone", "Speaker"…
    pub kind: String,
    pub active: bool,
    /// Web API ile denetlenemiyor.
    pub restricted: bool,
}

/// Çalma hedefi türü.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Bu bilgisayarda açık Spotify masaüstü uygulaması.
    Desktop,
    /// CarlUI'nin açtığı Spotify Soloist.
    Soloist,
}

/// Denenme sırası: ilk eşleşen hedef kullanılır.
pub const ORDER: &[Target] = &[Target::Desktop];
/// Soloist kuruluyken.
pub const SOLOIST_ORDER: &[Target] = &[Target::Soloist, Target::Desktop];

impl Target {
    pub fn accepts(self, d: &Device) -> bool {
        let ours = d.name.eq_ignore_ascii_case(crate::soloist::NAME);
        match self {
            Target::Desktop => d.kind.eq_ignore_ascii_case("Computer") && !ours,
            Target::Soloist => ours,
        }
    }
}

/// Cihaz listesini çözer (geçersiz girdiler atlanır).
pub fn parse(v: &serde_json::Value) -> Vec<Device> {
    let s = |d: &serde_json::Value, k: &str| d.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let b = |d: &serde_json::Value, k: &str| d.get(k).and_then(|x| x.as_bool()).unwrap_or(false);
    v.get("devices")
        .and_then(|d| d.as_array())
        .map(|a| a.iter().map(|d| Device { id: s(d, "id"), name: s(d, "name"), kind: s(d, "type"), active: b(d, "is_active"), restricted: b(d, "is_restricted") }).filter(|d| !d.id.is_empty()).collect())
        .unwrap_or_default()
}

/// Sıradaki ilk hedefe uyan cihaz. Aynı hedefte önce adı bu bilgisayarın
/// adı olan, sonra etkin olan, sonra ilk cihaz seçilir.
pub fn pick<'a>(list: &'a [Device], order: &[Target], host: &str) -> Option<&'a Device> {
    for t in order {
        let ok: Vec<&Device> = list.iter().filter(|d| !d.restricted && t.accepts(d)).collect();
        let found = ok.iter().find(|d| !host.is_empty() && d.name.eq_ignore_ascii_case(host)).or_else(|| ok.iter().find(|d| d.active)).or_else(|| ok.first());
        if let Some(d) = found {
            return Some(d);
        }
    }
    None
}

/// Bu bilgisayarın adı (Spotify masaüstü cihazına bu adı verir).
pub fn host() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(id: &str, name: &str, kind: &str, active: bool) -> Device {
        Device { id: id.into(), name: name.into(), kind: kind.into(), active, restricted: false }
    }

    #[test]
    fn masaustu_secilir() {
        let list = vec![d("1", "Telefon", "Smartphone", true), d("2", "OFIS", "Computer", false), d("3", "CARL-PC", "Computer", false)];
        assert_eq!(pick(&list, ORDER, "carl-pc").unwrap().id, "3");
        assert_eq!(pick(&list, ORDER, "").unwrap().id, "2");
        let only_phone = vec![d("1", "Telefon", "Smartphone", true)];
        assert!(pick(&only_phone, ORDER, "CARL-PC").is_none());
    }

    #[test]
    fn etkin_ve_kisitli() {
        let mut list = vec![d("1", "A", "Computer", false), d("2", "B", "Computer", true)];
        assert_eq!(pick(&list, ORDER, "X").unwrap().id, "2");
        list[1].restricted = true;
        assert_eq!(pick(&list, ORDER, "X").unwrap().id, "1");
    }

    #[test]
    fn soloist_once_gelir() {
        let list = vec![d("1", "CARL-PC", "Computer", true), d("2", "CarlUI", "Computer", false)];
        assert_eq!(pick(&list, SOLOIST_ORDER, "CARL-PC").unwrap().id, "2");
        assert_eq!(pick(&list, ORDER, "").unwrap().id, "1");
        let only_soloist = vec![d("2", "CarlUI", "Speaker", false)];
        assert!(pick(&only_soloist, ORDER, "").is_none());
        let no_soloist = vec![d("1", "CARL-PC", "Computer", false)];
        assert_eq!(pick(&no_soloist, SOLOIST_ORDER, "").unwrap().id, "1");
    }

    #[test]
    fn json_cozulur() {
        let v = serde_json::json!({"devices":[{"id":"abc","name":"CARL-PC","type":"Computer","is_active":true,"is_restricted":false},{"id":null,"name":"x","type":"Computer"}]});
        let l = parse(&v);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0], d("abc", "CARL-PC", "Computer", true));
    }
}
