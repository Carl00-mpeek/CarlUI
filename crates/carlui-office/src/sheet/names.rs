//! Bu modül "çalışma kitabındaki adlar (adlandırılmış aralık, yazdırma alanı,
//! yinelenen başlık satırı) okunsun, satır/sütun ya da sayfa değişince ardından
//! gitsin ve dosyaya geri yazılsın" sorununu çözüyor. Hepsi workbook.xml'deki
//! `<definedNames>` listesindedir; Excel'in kendi adları `_xlnm.` ile başlar.

use super::{formula, Book};
use crate::xml::{self, escape};

pub const AREA: &str = "_xlnm.Print_Area";
pub const TITLES: &str = "_xlnm.Print_Titles";

/// Sol üst ve sağ alt hücre.
pub type Area = ((u32, u32), (u32, u32));

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Name {
    pub name: String,
    /// Yalnızca bu sayfada geçerli (yoksa tüm kitapta).
    pub local: Option<usize>,
    /// Neye karşılık geldiği (başında `=` olmadan).
    pub refers: String,
    /// Dokunmadığımız öznitelikler (hidden, comment…).
    pub attrs: Vec<(String, String)>,
}

/// `pos`: dosyadaki sayfa sırası → kitaptaki sayfa (gösterilmeyen grafik sayfası için None).
pub fn load(root: &xml::Node, src: &str, pos: &[Option<usize>]) -> Vec<Name> {
    let Some(list) = root.child("definedNames") else { return Vec::new() };
    list.children_named("definedName")
        .filter_map(|d| {
            let local = match d.attr("localSheetId").and_then(|v| v.parse::<usize>().ok()) {
                Some(p) => Some(pos.get(p).copied().flatten()?),
                None => None,
            };
            let attrs = d.attrs.iter().filter(|(k, _)| k != "name" && k != "localSheetId").cloned().collect();
            Some(Name { name: d.attr("name")?.to_string(), local, refers: d.text(src), attrs })
        })
        .collect()
}

/// Ad listesini yeniden yazar. Gösterilmeyen sayfalara ait adlar olduğu gibi kalır.
pub fn save(src: &str, names: &[Name], pos: &[Option<usize>]) -> Result<String, String> {
    let root = xml::parse(src)?;
    let old = root.child("definedNames");
    let mut body = String::new();
    for n in names {
        let local = match n.local {
            Some(i) => match pos.iter().position(|p| *p == Some(i)) {
                Some(p) => format!(" localSheetId=\"{p}\""),
                None => continue,
            },
            None => String::new(),
        };
        let rest: String = n.attrs.iter().map(|(k, v)| format!(" {k}=\"{}\"", escape(v))).collect();
        body.push_str(&format!("<definedName name=\"{}\"{local}{rest}>{}</definedName>", escape(&n.name), escape(&n.refers)));
    }
    if let Some(o) = old {
        for d in o.children_named("definedName") {
            if d.attr("localSheetId").and_then(|v| v.parse::<usize>().ok()).is_some_and(|p| pos.get(p) == Some(&None)) {
                body.push_str(d.raw(src));
            }
        }
    }
    // Boş `<definedNames/>` geçersizdir.
    let new = if body.is_empty() { String::new() } else { format!("<definedNames>{body}</definedNames>") };
    let (a, b) = match old {
        Some(o) => (o.start, o.end),
        None => {
            let at = ["externalReferences", "functionGroups", "sheets"].iter().find_map(|n| root.child(n)).map(|n| n.end).ok_or("sheets yok")?;
            (at, at)
        }
    };
    Ok(xml::splice(src, vec![(a, b, new)]))
}

impl Book {
    /// Sayfaya özgü ad (yazdırma alanı gibi).
    pub fn sheet_name(&self, sh: usize, name: &str) -> Option<&Name> {
        self.names.iter().find(|n| n.local == Some(sh) && n.name.eq_ignore_ascii_case(name))
    }

    /// Adın gösterdiği bölgeler; hücre bölgesi değilse boş.
    pub fn name_areas(&self, sh: usize, name: &str) -> Vec<Area> {
        self.sheet_name(sh, name).map(|n| formula::areas(&n.refers)).unwrap_or_default()
    }

    /// Sayfaya özgü adı yazar ya da (`None`) kaldırır; değişti mi?
    pub fn set_sheet_name(&mut self, sh: usize, name: &str, refers: Option<String>) -> bool {
        let at = self.names.iter().position(|n| n.local == Some(sh) && n.name.eq_ignore_ascii_case(name));
        if at.map(|i| &self.names[i].refers) == refers.as_ref() {
            return false;
        }
        match (at, refers) {
            (Some(i), Some(r)) => self.names[i].refers = r,
            (Some(i), None) => {
                self.names.remove(i);
            }
            (None, Some(r)) => self.names.push(Name { name: name.into(), local: Some(sh), refers: r, attrs: Vec::new() }),
            (None, None) => {}
        }
        self.names_dirty = true;
        true
    }

    /// Adların gösterdiği yerleri `f` ile yeniden yazar; bölgesi kalmayan yazdırma adları silinir.
    pub(super) fn rewrite_names(&mut self, f: impl Fn(&Name) -> String) {
        for n in &mut self.names {
            let new = f(n);
            if new != n.refers {
                n.refers = new;
                self.names_dirty = true;
            }
        }
        let before = self.names.len();
        self.names.retain(|n| !(n.name.starts_with("_xlnm.") && n.refers.contains("#REF!")));
        self.names_dirty |= self.names.len() != before;
    }

    /// Silinen sayfanın adları gider, sonrakilerin sayfa dizini kayar.
    pub(super) fn drop_sheet_names(&mut self, i: usize) {
        if self.names.is_empty() {
            return;
        }
        self.names.retain(|n| n.local != Some(i));
        for l in self.names.iter_mut().filter_map(|n| n.local.as_mut()).filter(|l| **l > i) {
            *l -= 1;
        }
        self.names_dirty = true;
    }
}
