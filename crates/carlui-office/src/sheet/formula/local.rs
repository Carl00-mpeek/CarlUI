//! Bu modül "kullanıcının yazdığı Türkçe işlev adlarını ve ; ayırıcısını dosya biçimine çevirelim" sorununu
//! çözüyor.

use super::*;

/// Türkçe Excel işlev adları → dosyada kullanılan İngilizce adlar.
const TR_NAMES: &[(&str, &str)] = &[
    ("TOPLA", "SUM"),
    ("ORTALAMA", "AVERAGE"),
    ("MİN", "MIN"),
    ("MAK", "MAX"),
    ("BAĞ_DEĞ_SAY", "COUNT"),
    ("BAĞ_DEĞ_DOLU_SAY", "COUNTA"),
    ("EĞER", "IF"),
    ("YUVARLA", "ROUND"),
    ("YUKARIYUVARLA", "ROUNDUP"),
    ("AŞAĞIYUVARLA", "ROUNDDOWN"),
    ("MUTLAK", "ABS"),
    ("VE", "AND"),
    ("YADA", "OR"),
    ("DEĞİL", "NOT"),
    ("BİRLEŞTİR", "CONCATENATE"),
    ("ARALIKBİRLEŞTİR", "CONCAT"),
    ("UZUNLUK", "LEN"),
    ("BÜYÜKHARF", "UPPER"),
    ("KÜÇÜKHARF", "LOWER"),
    ("KIRP", "TRIM"),
    ("TEMİZ", "CLEAN"),
    ("YERİNEKOY", "SUBSTITUTE"),
    ("DEĞİŞTİR", "REPLACE"),
    ("BUL", "FIND"),
    ("MBUL", "SEARCH"),
    ("YAZIM.DÜZENİ", "PROPER"),
    ("YİNELE", "REPT"),
    ("ÖZDEŞ", "EXACT"),
    ("METİNBİRLEŞTİR", "TEXTJOIN"),
    ("SOLDAN", "LEFT"),
    ("SAĞDAN", "RIGHT"),
    ("PARÇAAL", "MID"),
    ("EĞERHATA", "IFERROR"),
    ("ÇARPIM", "PRODUCT"),
    ("KAREKÖK", "SQRT"),
    ("TAMSAYI", "INT"),
    ("KUVVET", "POWER"),
    ("ETOPLA", "SUMIF"),
    ("EĞERSAY", "COUNTIF"),
    ("BOŞLUKSAY", "COUNTBLANK"),
    ("ORTANCA", "MEDIAN"),
    ("METNEÇEVİR", "TEXT"),
    ("SAYIYAÇEVİR", "VALUE"),
    ("DÜŞEYARA", "VLOOKUP"),
    ("YATAYARA", "HLOOKUP"),
    ("ÇAPRAZARA", "XLOOKUP"),
    ("İNDİS", "INDEX"),
    ("KAÇINCI", "MATCH"),
    ("ÇOKETOPLA", "SUMIFS"),
    ("ÇOKEĞERSAY", "COUNTIFS"),
    ("EĞERORTALAMA", "AVERAGEIF"),
    ("ÇOKEĞERORTALAMA", "AVERAGEIFS"),
    ("TOPLA.ÇARPIM", "SUMPRODUCT"),
    ("BUGÜN", "TODAY"),
    ("ŞİMDİ", "NOW"),
    ("TARİH", "DATE"),
    ("YIL", "YEAR"),
    ("AY", "MONTH"),
    ("GÜN", "DAY"),
    ("HAFTANINGÜNÜ", "WEEKDAY"),
    ("METİN", "TEXT"),
    ("NSAT", "TRUNC"),
    ("TAVANAYUVARLA", "CEILING"),
    ("TABANAYUVARLA", "FLOOR"),
    ("KYUVARLA", "MROUND"),
    ("EBOŞSA", "ISBLANK"),
    ("ESAYIYSA", "ISNUMBER"),
    ("EMETİNSE", "ISTEXT"),
    ("EHATALIYSA", "ISERROR"),
    ("ÇOKEĞER", "IFS"),
];

fn english(name: &str) -> &str {
    let up = name.to_uppercase();
    TR_NAMES.iter().find(|(tr, _)| *tr == up).map(|(_, en)| *en).unwrap_or(name)
}

/// Hücreye yazılan metnin formül gövdesini verir (başındaki `=` olmadan).
/// Olağan biçim `=A1+B5`; hesap makinesi alışkanlığıyla yazılan `a1+b5=` de
/// kabul edilir. Sondaki `=` yalnızca gövde gerçekten hücre başvurulu bir işlemse
/// formül sayılır; "Toplam=" ya da "x1=" gibi etiketler metin kalır.
pub fn typed(input: &str) -> Option<&str> {
    if let Some(f) = input.strip_prefix('=') {
        return Some(f).filter(|f| !f.trim().is_empty());
    }
    let body = input.trim().strip_suffix('=')?;
    let t = tokenize(body).ok()?;
    let has_ref = t.iter().any(|x| matches!(x, Tok::Ident(id) if parse_ref(id).is_some()));
    let acts = t.iter().any(|x| matches!(x, Tok::Op(_) | Tok::LParen));
    (has_ref && acts && parse(body).is_ok()).then_some(body)
}

/// Kullanıcı girdisini dosya biçimine çevirir: Türkçe adlar → İngilizce,
/// `;` → `,`. Başındaki `=` olmadan verilir.
pub fn normalize(src: &str) -> String {
    let Ok(mut t) = tokenize(src) else { return src.to_string() };
    for i in 0..t.len() {
        let is_call = t.get(i + 1) == Some(&Tok::LParen);
        if let Tok::Ident(id) = &t[i] {
            if is_call {
                t[i] = Tok::Ident(english(id).to_uppercase());
            } else if matches!(id.to_uppercase().as_str(), "DOĞRU") {
                t[i] = Tok::Ident("TRUE".into());
            } else if matches!(id.to_uppercase().as_str(), "YANLIŞ") {
                t[i] = Tok::Ident("FALSE".into());
            } else if parse_ref(id).is_some() {
                t[i] = Tok::Ident(id.to_uppercase());
            }
        }
    }
    join(&t)
}
