//! Bu modül "zip içindeki parçaları birbirine bağlayalım: ilişki, içerik türü,
//! boş parça adı" sorununu çözüyor.

use super::*;

/// `from` parçasından `to` parçasına göreli ilişki hedefi.
pub(super) fn rel_target(from: &str, to: &str) -> String {
    let fd: Vec<&str> = from.split('/').collect();
    let td: Vec<&str> = to.split('/').collect();
    let fd = &fd[..fd.len() - 1];
    let mut i = 0;
    while i < fd.len() && i + 1 < td.len() && fd[i] == td[i] {
        i += 1;
    }
    let mut v: Vec<String> = (i..fd.len()).map(|_| "..".to_string()).collect();
    v.extend(td[i..].iter().map(|s| s.to_string()));
    v.join("/")
}

/// İlişki ekler, yeni kimliği döndürür.
pub(in crate::sheet) fn add_rel(z: &mut Zip, part: &str, ty: &str, to: &str) -> Result<String, String> {
    let rp = zip::rels_path(part);
    let src = z.read_str(&rp).unwrap_or_else(|| RELS_HEAD.to_string());
    let root = xml::parse(&src)?;
    let mut n = 1;
    while src.contains(&format!("Id=\"rId{n}\"")) {
        n += 1;
    }
    let id = format!("rId{n}");
    let add = format!("<Relationship Id=\"{id}\" Type=\"{ty}\" Target=\"{}\"/>", escape(&rel_target(part, to)));
    let out = if root.self_closing(&src) { xml::splice(&src, vec![(root.start, root.end, format!("{}{add}</Relationships>", root.open_tag(&src)))]) } else { xml::splice(&src, vec![(root.inner.1, root.inner.1, add)]) };
    z.set(&rp, out.into_bytes());
    Ok(id)
}

pub(super) fn remove_rel(z: &mut Zip, part: &str, id: &str) {
    let rp = zip::rels_path(part);
    let Some(src) = z.read_str(&rp) else { return };
    let Ok(root) = xml::parse(&src) else { return };
    let edits: Vec<_> = root.children.iter().filter(|c| c.attr("Id") == Some(id)).map(|c| (c.start, c.end, String::new())).collect();
    z.set(&rp, xml::splice(&src, edits).into_bytes());
}

pub(in crate::sheet) fn ct_add(z: &mut Zip, path: &str, ct: &str) -> Result<(), String> {
    let src = z.read_str("[Content_Types].xml").ok_or("içerik türleri yok")?;
    let root = xml::parse(&src)?;
    let add = format!("<Override PartName=\"/{path}\" ContentType=\"{ct}\"/>");
    z.set("[Content_Types].xml", xml::splice(&src, vec![(root.inner.1, root.inner.1, add)]).into_bytes());
    Ok(())
}

fn ct_remove(z: &mut Zip, paths: &[String]) {
    let Some(src) = z.read_str("[Content_Types].xml") else { return };
    let Ok(root) = xml::parse(&src) else { return };
    let edits: Vec<_> = root.children.iter().filter(|c| c.attr("PartName").is_some_and(|p| paths.iter().any(|x| p.trim_start_matches('/') == x))).map(|c| (c.start, c.end, String::new())).collect();
    z.set("[Content_Types].xml", xml::splice(&src, edits).into_bytes());
}

pub(super) fn free_part(z: &Zip, dir: &str, stem: &str) -> String {
    let mut n = 1;
    loop {
        let p = if dir.is_empty() { format!("{stem}s/{stem}{n}.xml") } else { format!("{dir}/{stem}s/{stem}{n}.xml") };
        if !z.has(&p) {
            return p;
        }
        n += 1;
    }
}

/// Grafiği kaldırılan parçayı ve ona bağlı (stil / renk) parçaları siler.
pub(super) fn drop_part(z: &mut Zip, part: &str) {
    let deps: Vec<String> = xlsx::rels(z, part).into_values().map(|(_, p)| p).filter(|p| z.has(p)).collect();
    let mut gone = vec![part.to_string()];
    for d in deps {
        z.remove(&d);
        gone.push(d);
    }
    z.remove(part);
    z.remove(&zip::rels_path(part));
    ct_remove(z, &gone);
}
