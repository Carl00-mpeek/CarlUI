//! Bu modül "formül metnini belirteçlere ayıralım" sorununu
//! çözüyor.

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Num(f64, String),
    Str(String),
    Ident(String),
    /// Tırnaklı sayfa adı: 'Sayfa 1'.
    Quoted(String),
    Op(String),
    LParen,
    RParen,
    Sep,
    Colon,
    Bang,
    Err(String),
}

pub fn tokenize(s: &str) -> Result<Vec<Tok>, String> {
    let c: Vec<char> = s.chars().collect();
    // Türkçe yazımda ayırıcı `;`, ondalık `,` olur: `YUVARLA(2,345;2)`.
    // Tırnak dışında `;` varsa rakamlar arasındaki virgül ondalık sayılır.
    let tr_comma = {
        let mut q = false;
        c.iter().any(|&x| {
            if x == '"' {
                q = !q;
            }
            !q && x == ';'
        })
    };
    let mut i = 0;
    let mut out = Vec::new();
    while i < c.len() {
        let ch = c[i];
        match ch {
            ' ' | '\t' | '\n' | '\r' => i += 1,
            '"' => {
                let mut t = String::new();
                i += 1;
                loop {
                    if i >= c.len() {
                        return Err("tırnak kapanmadı".into());
                    }
                    if c[i] == '"' {
                        if c.get(i + 1) == Some(&'"') {
                            t.push('"');
                            i += 2;
                            continue;
                        }
                        i += 1;
                        break;
                    }
                    t.push(c[i]);
                    i += 1;
                }
                out.push(Tok::Str(t));
            }
            '\'' => {
                let mut t = String::new();
                i += 1;
                while i < c.len() {
                    if c[i] == '\'' {
                        if c.get(i + 1) == Some(&'\'') {
                            t.push('\'');
                            i += 2;
                            continue;
                        }
                        break;
                    }
                    t.push(c[i]);
                    i += 1;
                }
                i += 1;
                out.push(Tok::Quoted(t));
            }
            '#' => {
                let rest: String = c[i..].iter().take(8).collect::<String>().to_uppercase();
                let known = ["#DIV/0!", "#N/A", "#REF!", "#NAME?", "#VALUE!", "#NUM!", "#NULL!"];
                let Some(k) = known.iter().find(|k| rest.starts_with(*k)) else { return Err("bilinmeyen hata değeri".into()) };
                i += k.chars().count();
                out.push(Tok::Err(k.to_string()));
            }
            '(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            ')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            ',' | ';' => {
                out.push(Tok::Sep);
                i += 1;
            }
            ':' => {
                out.push(Tok::Colon);
                i += 1;
            }
            '!' => {
                out.push(Tok::Bang);
                i += 1;
            }
            '<' | '>' => {
                let mut op = ch.to_string();
                if let Some(&n) = c.get(i + 1) {
                    if n == '=' || (ch == '<' && n == '>') {
                        op.push(n);
                    }
                }
                i += op.chars().count();
                out.push(Tok::Op(op));
            }
            '+' | '-' | '*' | '/' | '^' | '&' | '=' | '%' => {
                out.push(Tok::Op(ch.to_string()));
                i += 1;
            }
            d if d.is_ascii_digit() || (d == '.' && c.get(i + 1).is_some_and(|x| x.is_ascii_digit())) => {
                let st = i;
                while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.' || (tr_comma && c[i] == ',' && c.get(i + 1).is_some_and(|x| x.is_ascii_digit()) && i > st)) {
                    i += 1;
                }
                if i < c.len() && (c[i] == 'E' || c[i] == 'e') && c.get(i + 1).is_some_and(|x| x.is_ascii_digit() || *x == '+' || *x == '-') {
                    i += 2;
                    while i < c.len() && c[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                let t: String = c[st..i].iter().map(|&x| if x == ',' { '.' } else { x }).collect();
                // "1:3" gibi satır aralığı ya da sayı.
                out.push(Tok::Num(t.parse().map_err(|_| format!("sayı: {t}"))?, t));
            }
            _ if ch.is_alphanumeric() || ch == '_' || ch == '$' || ch == '\\' => {
                let st = i;
                while i < c.len() && (c[i].is_alphanumeric() || matches!(c[i], '_' | '$' | '.' | '\\')) {
                    i += 1;
                }
                out.push(Tok::Ident(c[st..i].iter().collect()));
            }
            _ => return Err(format!("beklenmeyen karakter: {ch}")),
        }
    }
    Ok(out)
}
