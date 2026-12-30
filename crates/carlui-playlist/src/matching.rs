//! Bir şarkının başka servisteki karşılığını seçer. ISRC (kaydın uluslararası
//! numarası) ikisinde de varsa kesin sonuçtur; yoksa ad, sanatçı ve süre
//! puanlanır. Canlı/remix/akustik gibi sürümler birbirinin yerine geçmez.

use crate::model::Track;

/// Bu puandan sonrası güvenli sayılır.
pub const SURE: f32 = 0.80;
/// Bunun altındakiler bulunamadı sayılır.
pub const MAYBE: f32 = 0.62;

/// Kaydı değiştiren sözcükler: iki tarafta da olmalı ya da ikisinde de olmamalı.
const VERSIONS: &[&str] = &["live", "canli", "konser", "remix", "mix", "acoustic", "akustik", "karaoke", "instrumental", "enstrumantal", "cover", "demo", "sped", "slowed", "nightcore", "unplugged", "8d"];
/// Parantezde ya da "-" sonrasında geçince atılan, kaydı değiştirmeyen sözcükler.
const NOISE: &[&str] = &[
    "official", "video", "videosu", "audio", "lyric", "lyrics", "clip", "klip", "visualizer", "visualiser", "hd", "hq", "4k", "remaster", "remastered", "explicit", "clean", "mono", "stereo", "version", "edit", "deluxe",
    "bonus", "feat", "ft", "featuring", "with", "resmi", "sozleri", "sarki", "from", "soundtrack", "mv", "m", "v", "radio", "single", "album", "original", "motion", "picture", "anniversary", "edition",
];

fn fold(c: char) -> &'static str {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'ç' | 'ć' | 'č' | 'ĉ' | 'ċ' => "c",
        'ď' | 'đ' | 'ð' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' | 'ė' | 'ə' => "e",
        'ğ' | 'ĝ' | 'ģ' => "g",
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => "i",
        'ł' | 'ľ' | 'ĺ' | 'ļ' => "l",
        'ñ' | 'ń' | 'ň' | 'ņ' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => "o",
        'ŕ' | 'ř' => "r",
        'ş' | 'ś' | 'š' | 'ș' | 'ŝ' => "s",
        'ţ' | 'ť' | 'ț' => "t",
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' | 'ų' => "u",
        'ý' | 'ÿ' => "y",
        'ž' | 'ź' | 'ż' => "z",
        'ß' => "ss",
        'æ' => "ae",
        'œ' => "oe",
        'þ' => "th",
        '&' => " and ",
        _ => "",
    }
}

/// Küçük harf, aksansız, yalnızca harf ve rakam; sözcükler tek boşlukla ayrılır.
pub fn norm(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    // 'İ' küçültülünce ardından birleşik nokta gelir; o da burada düşer.
    for c in s.chars().flat_map(char::to_lowercase) {
        let f = fold(c);
        if !f.is_empty() {
            o.push_str(f);
        } else if c.is_alphanumeric() {
            o.push(c);
        } else if !matches!(c, '\'' | '’' | '‘' | '`' | '´' | '.' | '\u{300}'..='\u{36f}') {
            o.push(' ');
        }
    }
    o.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn has(words: &str, set: &[&str]) -> bool {
    words.split(' ').any(|w| set.contains(&w))
}

/// Yalnız gürültü sözcükleri ve sayılar mı ("remastered 2011", "official video")?
fn noisy(words: &str) -> bool {
    has(words, NOISE) && !has(words, VERSIONS)
}

/// Parantezleri ve " - Remastered 2011" gibi ekleri atılmış başlık.
/// Sürüm bildirenler (remix, live…) kalır.
fn core_title(title: &str) -> String {
    let mut out = String::new();
    let mut inner = String::new();
    let mut depth = 0;
    for c in title.chars() {
        match c {
            '(' | '[' | '【' => {
                depth += 1;
                inner.push(' ');
            }
            ')' | ']' | '】' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    let n = norm(&inner);
                    if !noisy(&n) {
                        out.push(' ');
                        out.push_str(&inner);
                    }
                    inner.clear();
                }
            }
            _ if depth > 0 => inner.push(c),
            _ => out.push(c),
        }
    }
    out.push_str(&inner);
    // "Şarkı - Remastered 2011", "Şarkı | Official Video"
    while let Some(i) = out.rfind(" - ").or_else(|| out.rfind(" | ")) {
        if i == 0 || !noisy(&norm(&out[i + 3..])) {
            break;
        }
        out.truncate(i);
    }
    let n = norm(&out);
    // Parantezsiz "feat. X"
    for f in [" feat ", " ft ", " featuring "] {
        if let Some(i) = n.find(f).filter(|i| *i > 0) {
            return n[..i].to_string();
        }
    }
    if n.is_empty() {
        norm(title)
    } else {
        n
    }
}

/// İki harflilerin ortaklığı (Dice), 0..1.
fn dice(a: &str, b: &str) -> f32 {
    if a == b {
        return if a.is_empty() { 0.0 } else { 1.0 };
    }
    let grams = |s: &str| {
        let c: Vec<char> = s.chars().filter(|c| *c != ' ').collect();
        c.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()
    };
    let (x, mut y) = (grams(a), grams(b));
    let total = x.len() + y.len();
    if total == 0 {
        return 0.0;
    }
    let mut same = 0;
    for g in &x {
        if let Some(i) = y.iter().position(|h| h == g) {
            y.swap_remove(i);
            same += 1;
        }
    }
    2.0 * same as f32 / total as f32
}

/// Sözcük sınırında içerme.
fn within(hay: &str, needle: &str) -> bool {
    !needle.is_empty() && format!(" {hay} ").contains(&format!(" {needle} "))
}

fn artist_score(a: &Track, b: &Track) -> f32 {
    if a.artists.is_empty() || b.artists.is_empty() {
        return 0.5;
    }
    let (x, y): (Vec<_>, Vec<_>) = (a.artists.iter().map(|s| norm(s)).collect(), b.artists.iter().map(|s| norm(s)).collect());
    let mut best: f32 = 0.0;
    for p in &x {
        for q in &y {
            best = best.max(if p == q || within(p, q) || within(q, p) { 1.0 } else { dice(p, q) * 0.8 });
        }
    }
    // Video yükleyen kanal sanatçı olmayabilir: adı başlıkta aranır.
    if best < 0.9 && (x.iter().any(|p| within(&norm(&b.title), p)) || y.iter().any(|q| within(&norm(&a.title), q))) {
        best = 0.9;
    }
    best
}

fn title_score(a: &Track, b: &Track) -> f32 {
    let (x, y) = (core_title(&a.title), core_title(&b.title));
    let plain = dice(&x, &y);
    // "Sanatçı Şarkı" biçimindeki video başlığı.
    let strip = |t: &str, by: &Track| by.artists.iter().map(|s| norm(s)).find_map(|n| t.strip_prefix(&n).map(|r| r.trim().to_string())).filter(|r| !r.is_empty());
    let left = strip(&x, b).or_else(|| strip(&x, a)).map_or(0.0, |x| dice(&x, &y));
    let right = strip(&y, a).or_else(|| strip(&y, b)).map_or(0.0, |y| dice(&x, &y));
    plain.max(left).max(right)
}

/// 0..1 benzerlik.
pub fn score(a: &Track, b: &Track) -> f32 {
    if !a.isrc.is_empty() && a.isrc.eq_ignore_ascii_case(&b.isrc) {
        return 1.0;
    }
    let t = title_score(a, b);
    let r = artist_score(a, b);
    // Ad ya da sanatçı hiç tutmuyorsa ötekilerin tutması rastlantıdır.
    if t < 0.5 || r < 0.35 {
        return (t.min(r)) * 0.5;
    }
    let time = match (a.secs, b.secs) {
        (0, _) | (_, 0) => 0.75,
        (x, y) => match x.abs_diff(y) {
            0..=3 => 1.0,
            4..=8 => 0.8,
            9..=20 => 0.4,
            _ => 0.0,
        },
    };
    let version = |s: &Track| {
        let n = norm(&s.title);
        VERSIONS.iter().filter(|v| n.split(' ').any(|w| w == **v)).copied().collect::<Vec<_>>()
    };
    let penalty = if version(a) == version(b) { 0.0 } else { 0.3 };
    (0.5 * t + 0.33 * r + 0.17 * time - penalty).max(0.0)
}

/// En iyi aday ve puanı; `MAYBE` altındaysa `None`. Eşitlikte servisin sırası korunur.
pub fn best(want: &Track, found: &[Track]) -> Option<(Track, f32)> {
    let mut top: Option<(&Track, f32)> = None;
    for f in found {
        let s = score(want, f);
        if top.is_none_or(|(_, b)| s > b + 0.001) {
            top = Some((f, s));
        }
    }
    top.filter(|(_, s)| *s >= MAYBE).map(|(t, s)| (t.clone(), s))
}

/// Servislerin aramasına verilecek sorgu.
pub fn query(t: &Track) -> String {
    let title = core_title(&t.title);
    match t.artists.first().map(|a| norm(a)) {
        Some(a) if !within(&title, &a) => format!("{a} {title}"),
        _ => title,
    }
}

/// Video başlığı "Sanatçı - Şarkı (Official Video)" ise ikiye ayırır; kanal
/// adındaki " - Topic" ve "VEVO" atılır.
pub fn tidy_video(mut t: Track) -> Track {
    for a in &mut t.artists {
        if let Some(s) = a.strip_suffix(" - Topic").or_else(|| a.strip_suffix("VEVO")) {
            *a = s.trim().to_string();
        }
    }
    if let Some((l, r)) = t.title.split_once(" - ").or_else(|| t.title.split_once(" – ")) {
        let (l, r) = (l.trim(), r.trim());
        let rn = norm(r);
        let tail = has(&rn, NOISE) || has(&rn, VERSIONS);
        let channel = t.artists.first().map(|a| norm(a)).unwrap_or_default();
        let ln = norm(l);
        // Sağ taraf yalnız ekse ("- Remastered") başlık olduğu gibi kalır; soldaki
        // kanalın adıysa ek de olsa sol sanatçıdır.
        if !ln.is_empty() && !rn.is_empty() && (!tail || within(&channel, &ln) || within(&ln, &channel) || core_title(r).split(' ').count() > 1 && r.contains(['(', '['])) {
            let (l, r) = (l.to_string(), r.to_string());
            t.title = r;
            if channel != ln {
                t.artists.insert(0, l);
            }
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(title: &str, artist: &str, secs: u32) -> Track {
        Track { title: title.into(), artists: artist.split(';').filter(|s| !s.is_empty()).map(Into::into).collect(), secs, ..Default::default() }
    }

    #[test]
    fn turkce_ve_aksan() {
        assert_eq!(norm("İSTANBUL'DA Sonbahar"), "istanbulda sonbahar");
        assert_eq!(norm("Işık Çağrı  Şöför"), "isik cagri sofor");
        assert_eq!(norm("AC/DC & Beyoncé"), "ac dc and beyonce");
    }

    #[test]
    fn baslik_ekleri_atilir() {
        assert_eq!(core_title("Yesterday - Remastered 2009"), "yesterday");
        assert_eq!(core_title("Dudu (Official Video)"), "dudu");
        assert_eq!(core_title("Stay (with Justin Bieber)"), "stay");
        assert_eq!(core_title("Song feat. Someone"), "song");
        assert_eq!(core_title("One (Live)"), "one live");
        assert_eq!(core_title("(I Can't Get No) Satisfaction"), "i cant get no satisfaction");
        assert_eq!(core_title("(Official)"), "official");
    }

    #[test]
    fn ayni_kayit_guvenli() {
        assert!(score(&t("Yesterday - Remastered 2009", "The Beatles", 125), &t("Yesterday", "The Beatles", 126)) >= SURE);
        assert!(score(&t("Kuzu Kuzu", "Tarkan", 232), &t("Tarkan - Kuzu Kuzu (Official Video)", "Some Channel", 236)) >= SURE);
        assert!(score(&t("Blinding Lights", "The Weeknd", 200), &t("Blinding Lights", "The Weeknd", 0)) >= SURE);
        assert!(score(&t("X", "Y;Z", 100), &t("X", "Z", 101)) >= SURE);
    }

    #[test]
    fn baska_kayit_guvenli_degil() {
        assert!(score(&t("One", "Metallica", 446), &t("One (Live)", "Metallica", 460)) < MAYBE);
        assert!(score(&t("Hello", "Adele", 295), &t("Hello", "Lionel Richie", 251)) < MAYBE);
        assert!(score(&t("Titanium", "David Guetta", 245), &t("Titanium (Remix)", "David Guetta", 245)) < SURE);
        assert!(score(&t("Love Song", "Sara Bareilles", 258), &t("Gravity", "Sara Bareilles", 258)) < MAYBE);
    }

    #[test]
    fn isrc_kesin() {
        let a = Track { isrc: "USUM71".into(), ..t("A", "B", 1) };
        let b = Track { isrc: "usum71".into(), ..t("C", "D", 9) };
        assert_eq!(score(&a, &b), 1.0);
    }

    #[test]
    fn en_iyi_aday() {
        let w = t("One", "Metallica", 446);
        let f = [t("One (Live)", "Metallica", 450), t("One", "U2", 276), t("One", "Metallica", 447)];
        assert_eq!(best(&w, &f).unwrap().0.secs, 447);
        assert!(best(&w, &f[1..2]).is_none());
        assert!(best(&w, &[]).is_none());
    }

    #[test]
    fn video_basligi_ayrilir() {
        let v = tidy_video(t("Tarkan - Dudu (Official Video)", "TarkanVEVO", 0));
        assert_eq!((v.title.as_str(), v.artists.as_slice()), ("Dudu (Official Video)", &["Tarkan".to_string()][..]));
        let v = tidy_video(t("Sezen Aksu - Gidiyorum", "müzik arşivi", 0));
        assert_eq!((v.title.as_str(), v.artists[0].as_str()), ("Gidiyorum", "Sezen Aksu"));
        let v = tidy_video(t("Yesterday - Remastered 2009", "The Beatles - Topic", 0));
        assert_eq!((v.title.as_str(), v.artists[0].as_str()), ("Yesterday - Remastered 2009", "The Beatles"));
    }

    #[test]
    fn sorgu() {
        assert_eq!(query(&t("Dudu (Official Video)", "Tarkan;X", 0)), "tarkan dudu");
        assert_eq!(query(&t("Tarkan Dudu", "Tarkan", 0)), "tarkan dudu");
    }
}
