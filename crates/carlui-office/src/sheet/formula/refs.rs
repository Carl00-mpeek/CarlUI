//! Bu modül "hücre ve sütun adlarını (B12, XFD) sayıya, sayıyı ada çevirelim" sorununu
//! çözüyor.

/// "B12" / "$B$12" → (sütun, satır, sütun sabit, satır sabit); 0 tabanlı.
pub fn parse_ref(s: &str) -> Option<(u32, u32, bool, bool)> {
    let b = s.as_bytes();
    let mut i = 0;
    let ca = b.first() == Some(&b'$');
    if ca {
        i += 1;
    }
    let cs = i;
    while i < b.len() && b[i].is_ascii_alphabetic() {
        i += 1;
    }
    if i == cs || i - cs > 3 {
        return None;
    }
    let col = col_from(&s[cs..i])?;
    let ra = b.get(i) == Some(&b'$');
    if ra {
        i += 1;
    }
    if i >= b.len() || !b[i..].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let row: u32 = s[i..].parse().ok()?;
    if row == 0 || row > 1_048_576 || col >= 16_384 {
        return None;
    }
    Some((col, row - 1, ca, ra))
}

pub fn col_from(s: &str) -> Option<u32> {
    let mut n = 0u32;
    for ch in s.chars() {
        let u = ch.to_ascii_uppercase();
        if !u.is_ascii_uppercase() {
            return None;
        }
        n = n * 26 + (u as u32 - 'A' as u32 + 1);
        // Son sütun XFD; daha uzunu sütun adı değil (çok uzunu sayıyı da taşırırdı).
        if n > 16_384 {
            return None;
        }
    }
    n.checked_sub(1)
}

pub fn col_name(mut c: u32) -> String {
    let mut s = Vec::new();
    loop {
        s.push((b'A' + (c % 26) as u8) as char);
        if c < 26 {
            break;
        }
        c = c / 26 - 1;
    }
    s.iter().rev().collect()
}

pub fn cell_name(r: u32, c: u32) -> String {
    format!("{}{}", col_name(c), r + 1)
}

pub fn quote_sheet(s: &str) -> String {
    if s.chars().all(|c| c.is_alphanumeric() || c == '_') && !s.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "''"))
    }
}
