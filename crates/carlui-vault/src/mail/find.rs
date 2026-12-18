//! Posta metninden tek kullanımlık kodu bulma.

use super::*;

/// Kodun yakınında geçen sözcükler (küçük harf).
pub(super) const KEYWORDS: &[&str] = &[
    "code", "kod", "otp", "doğrulama", "dogrulama", "verification", "verify", "one-time", "one time", "tek kullanımlık", "şifre", "sifre", "passcode", "password", "pin", "güvenlik", "security",
    "onay", "confirm", "giriş", "login", "log in", "sign-in", "sign in", "authentication", "2fa", "parola",
];
/// Bu sözcüklerden hemen sonra gelen sayı kod değildir (sipariş, telefon…).
pub(super) const NOT_BEFORE: &[&str] = &["order", "sipariş", "siparis", "invoice", "fatura", "ref", "tel", "phone", "telefon", "no:", "no.", "#", "tutar", "amount", "total", "toplam"];
/// Anahtar sözcükten en çok bu kadar uzaktaki aday sayılır.
pub(super) const NEAR: usize = 90;

pub(super) struct Cand {
    start: usize,
    end: usize,
    value: String,
    alnum: bool,
}

pub(super) fn is_word(c: char) -> bool {
    c.is_alphanumeric()
}

pub(super) fn candidates(ch: &[char]) -> Vec<Cand> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < ch.len() {
        if !is_word(ch[i]) || (i > 0 && is_word(ch[i - 1])) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < ch.len() && is_word(ch[j]) {
            j += 1;
        }
        let word: String = ch[i..j].iter().collect();
        if word.chars().all(|c| c.is_ascii_digit()) {
            // "123 456" ya da "123-456": 3–4 haneli gruplar birleşir.
            let mut value = word.clone();
            let mut end = j;
            if (3..=4).contains(&word.len()) {
                loop {
                    let sep = end < ch.len() && (ch[end] == ' ' || ch[end] == '-');
                    if !sep {
                        break;
                    }
                    let mut k = end + 1;
                    while k < ch.len() && ch[k].is_ascii_digit() {
                        k += 1;
                    }
                    let group = k - end - 1;
                    let boundary = k >= ch.len() || !is_word(ch[k]);
                    if !(3..=4).contains(&group) || !boundary || value.len() + group > 8 {
                        break;
                    }
                    value.extend(&ch[end + 1..k]);
                    end = k;
                }
            }
            if (4..=8).contains(&value.len()) {
                out.push(Cand { start: i, end, value, alnum: false });
            }
        } else if (5..=8).contains(&word.chars().count())
            && word.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            && word.chars().any(|c| c.is_ascii_digit())
            && word.chars().any(|c| c.is_ascii_uppercase())
        {
            out.push(Cand { start: i, end: j, value: word, alnum: true });
        }
        i = j;
    }
    out
}

/// Adayı içeren boşluksuz parça (adres, e-posta, sorgu…) mu.
pub(super) fn in_link(ch: &[char], s: usize, e: usize) -> bool {
    let mut a = s;
    while a > 0 && !ch[a - 1].is_whitespace() {
        a -= 1;
    }
    let mut b = e;
    while b < ch.len() && !ch[b].is_whitespace() {
        b += 1;
    }
    let seg: String = ch[a..b].iter().collect::<String>().to_lowercase();
    seg.contains("http") || seg.contains("www.") || seg.contains('@') || seg.contains('/') || seg.contains('=') || seg.contains(".com")
}

/// Başlık ve gövdeden en olası tek kullanımlık kod.
pub fn find_code(subject: &str, body: &str) -> Option<String> {
    let text: String = format!("{subject}\n\n{body}").chars().take(MAX_TEXT).collect();
    let ch: Vec<char> = text.chars().collect();
    // Konumlar korunsun diye karakter karakter küçültülür.
    let low: Vec<char> = ch.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect();
    let subject_len = subject.chars().count();
    let low_s: String = low.iter().collect();
    // Anahtar sözcüklerin karakter konumları.
    let mut keys: Vec<(usize, usize)> = Vec::new();
    for k in KEYWORDS {
        for (byte, _) in low_s.match_indices(k) {
            let s = low_s[..byte].chars().count();
            keys.push((s, s + k.chars().count()));
        }
    }
    if keys.is_empty() {
        return None;
    }
    let subject_has_key = keys.iter().any(|(s, _)| *s < subject_len);
    let mut best: Option<(i64, usize, String)> = None;
    for c in candidates(&ch) {
        let (s, e) = (c.start, c.end);
        let before = |n: usize| (s >= n).then(|| ch[s - n]);
        let after = |n: usize| ch.get(e + n - 1).copied();
        // Tarih, saat, fiyat parçası: "28.11.2026", "10:30", "1.250,00".
        let joined = |a: Option<char>, b: Option<char>| a.is_some_and(|c| ".,/:".contains(c)) && b.is_some_and(|c| c.is_ascii_digit());
        if joined(before(1), before(2)) || joined(after(1), after(2)) {
            continue;
        }
        if before(1).is_some_and(|c| "#+$€₺£%".contains(c)) || after(1).is_some_and(|c| "%€₺$£".contains(c)) {
            continue;
        }
        if in_link(&ch, s, e) {
            continue;
        }
        let dist = keys
            .iter()
            .map(|&(ks, ke)| {
                if ke <= s {
                    s - ke
                } else if ks >= e {
                    ks - e
                } else {
                    usize::MAX // aday sözcüğün içinde
                }
            })
            .min()
            .unwrap_or(usize::MAX);
        let in_subject = s < subject_len;
        if dist > NEAR && !(in_subject && subject_has_key) {
            continue;
        }
        let mut score = 100 - dist.min(NEAR) as i64;
        if in_subject && subject_has_key {
            score += 25;
        }
        if c.value.len() == 6 {
            score += 10;
        }
        if c.alnum {
            score -= 10;
            if dist > 40 {
                continue;
            }
        }
        if !c.alnum && c.value.len() == 4 && c.value.parse::<u32>().is_ok_and(|y| (1900..=2099).contains(&y)) {
            score -= 45;
        }
        let lead: String = low[s.saturating_sub(14)..s].iter().collect();
        if NOT_BEFORE.iter().any(|w| lead.contains(w)) {
            continue;
        }
        if best.as_ref().is_none_or(|(b, at, _)| score > *b || (score == *b && s < *at)) {
            best = Some((score, s, c.value));
        }
    }
    best.filter(|(score, _, _)| *score > 0).map(|(_, _, v)| v)
}

/// HTML'den düz metin: stil/betik atılır, etiketler boşluk olur, varlıklar çözülür.
pub fn html_text(html: &str) -> String {
    let low = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len() / 2);
    let mut i = 0;
    let b = html.as_bytes();
    while i < b.len() {
        if b[i] == b'<' {
            for tag in ["style", "script", "head"] {
                if low[i + 1..].starts_with(tag) {
                    let close = format!("</{tag}");
                    if let Some(p) = low[i..].find(&close) {
                        i += p;
                    }
                    break;
                }
            }
            match low[i..].find('>') {
                Some(p) => i += p + 1,
                None => break,
            }
            out.push(' ');
            continue;
        }
        if b[i] == b'&' {
            if let Some(p) = html[i..].find(';').filter(|p| *p <= 10) {
                let ent = &html[i + 1..i + p];
                let c = match ent {
                    "nbsp" => Some(' '),
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ if ent.starts_with("#x") || ent.starts_with("#X") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
                    _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32),
                    _ => None,
                };
                if let Some(c) = c {
                    out.push(c);
                    i += p + 1;
                    continue;
                }
            }
        }
        let c = html[i..].chars().next().unwrap_or(' ');
        out.push(c);
        i += c.len_utf8();
    }
    out
}
