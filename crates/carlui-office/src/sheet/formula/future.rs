//! Bu modül "Excel 2010'dan sonra gelen işlevler dosyada `_xlfn.` önekiyle
//! durur (yoksa Excel #AD? gösterir), kullanıcı ise öneki görmesin" sorununu
//! çözüyor.

use super::*;

/// Önek isteyen işlevler.
const NEW: &[&str] = &[
    "CONCAT", "TEXTJOIN", "IFS", "SWITCH", "MAXIFS", "MINIFS", "XLOOKUP", "XMATCH", "UNIQUE", "SORTBY", "SEQUENCE", "RANDARRAY", "TEXTSPLIT", "TEXTBEFORE", "TEXTAFTER", "VSTACK", "HSTACK", "TOCOL",
    "TOROW", "TAKE", "DROP", "CHOOSECOLS", "CHOOSEROWS", "EXPAND", "WRAPROWS", "WRAPCOLS", "IFNA", "XOR", "DAYS", "ISOWEEKNUM", "NUMBERVALUE", "FORMULATEXT", "ISFORMULA", "SHEET", "SHEETS", "UNICHAR",
    "UNICODE", "STDEV.S", "STDEV.P", "VAR.S", "VAR.P", "MODE.SNGL", "RANK.EQ", "RANK.AVG", "PERCENTILE.INC", "PERCENTILE.EXC", "QUARTILE.INC", "QUARTILE.EXC",
];
/// Çalışma sayfası adlarıyla karışmasın diye ikinci bir önek de isteyenler.
const NEW_WS: &[&str] = &["FILTER", "SORT"];

fn calls(src: &str, f: impl Fn(&str) -> Option<String>) -> String {
    let Ok(mut t) = tokenize(src) else { return src.to_string() };
    let mut changed = false;
    for i in 0..t.len() {
        if t.get(i + 1) != Some(&Tok::LParen) {
            continue;
        }
        if let Tok::Ident(id) = &t[i] {
            if let Some(n) = f(id) {
                t[i] = Tok::Ident(n);
                changed = true;
            }
        }
    }
    if changed { join(&t) } else { src.to_string() }
}

/// Bellekteki formül → dosyadaki.
pub fn to_file(src: &str) -> String {
    calls(src, |id| {
        let up = id.to_uppercase();
        if NEW.contains(&up.as_str()) {
            Some(format!("_xlfn.{up}"))
        } else {
            NEW_WS.contains(&up.as_str()).then(|| format!("_xlfn._xlws.{up}"))
        }
    })
}

/// Dosyadaki formül → bellekteki; tanımadığımız işlevin öneki yerinde kalır.
pub fn from_file(src: &str) -> String {
    if !src.contains("_xlfn.") {
        return src.to_string();
    }
    calls(src, |id| {
        let up = id.to_uppercase();
        let n = up.strip_prefix("_XLFN.")?;
        let w = n.strip_prefix("_XLWS.").unwrap_or(n);
        (NEW.contains(&n) || NEW_WS.contains(&w)).then(|| w.to_string())
    })
}
