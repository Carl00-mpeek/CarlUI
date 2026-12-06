//! Bu modül "kitabı, anlamadıklarımızı koruyarak xlsx'e yazalım" sorununu
//! çözüyor.

use super::*;

pub fn save(book: &mut Book) -> Result<Vec<u8>, String> {
    let mut z = match book.zip.clone() {
        Some(z) => z,
        None => {
            book.xf_base = 1;
            // Yeni kitapta tüm sayfalar yeni; stil 0 dışındakiler eklenecek.
            for s in &mut book.sheets {
                s.part.clear();
            }
            skeleton()
        }
    };
    let wb_part = workbook_part(&z);
    // Silinip (kaydedildikten sonra) geri alınan sayfanın parçası artık yok: yeni sayfa gibi yazılır.
    for s in &mut book.sheets {
        if !s.part.is_empty() && !z.has(&s.part) {
            s.part.clear();
            s.rows.clear();
            for (k, c) in s.cells.iter_mut() {
                c.raw = None;
                c.si = None;
                s.dirty.insert(*k);
            }
        }
    }
    add_new_sheets(&mut z, &wb_part, book)?;
    sync_sheets(&mut z, &wb_part, book)?;
    let rel = rels(&z, &wb_part);
    if book.names_dirty {
        let wb = z.read_str(&wb_part).ok_or("workbook.xml yok")?;
        let pos = sheet_positions(&xml::parse(&wb)?, &rel, book);
        z.set(&wb_part, crate::sheet::names::save(&wb, &book.names, &pos)?.into_bytes());
    }
    if book.numfmt.len() > book.xf_base {
        let sp = rel.values().find(|(t, _)| t.ends_with("/styles")).map(|(_, p)| p.clone()).ok_or("styles.xml yok")?;
        let src = z.read_str(&sp).ok_or("styles.xml okunamadı")?;
        z.set(&sp, add_styles(&src, book, book.xf_base)?.into_bytes());
    }
    // Koşullu biçimlerin dxf'leri (yalnızca kuralı değişen sayfa varsa).
    let mut dxf_ids: Vec<Vec<Option<usize>>> = vec![Vec::new(); book.sheets.len()];
    if book.sheets.iter().any(|s| s.cf_dirty) {
        let sp = rel.values().find(|(t, _)| t.ends_with("/styles")).map(|(_, p)| p.clone()).ok_or("styles.xml yok")?;
        let src = z.read_str(&sp).ok_or("styles.xml okunamadı")?;
        let (out, ids) = cf::add_dxfs(&src, book)?;
        z.set(&sp, out.into_bytes());
        dxf_ids = ids;
    }
    let mut any = false;
    for (i, sh) in book.sheets.iter().enumerate() {
        let src = z.read_str(&sh.part).ok_or_else(|| format!("{} okunamadı", sh.part))?;
        // Yeni sayfada (iskelet `<sheetData/>`) hücreler hep yazılmalı.
        if sh.dirty.is_empty() && !sh.cols_dirty && !sh.cf_dirty && !sh.valid_dirty && src.contains("<sheetData") && !src.contains("<sheetData/>") {
            continue;
        }
        any = true;
        z.set(&sh.part, patch_sheet(&src, sh, &dxf_ids[i])?.into_bytes());
    }
    for sh in book.sheets.iter().filter(|s| s.page_dirty) {
        let src = z.read_str(&sh.part).ok_or_else(|| format!("{} okunamadı", sh.part))?;
        z.set(&sh.part, crate::sheet::page::save(&src, &sh.page)?.into_bytes());
    }
    for i in 0..book.sheets.len() {
        if book.sheets[i].charts_dirty {
            crate::sheet::chart::save_sheet(&mut z, book, i)?;
        }
    }
    if any {
        remove_calc_chain(&mut z, &wb_part);
        let wb = z.read_str(&wb_part).ok_or("workbook.xml yok")?;
        z.set(&wb_part, set_full_calc(&wb)?.into_bytes());
    }
    let bytes = z.to_bytes();
    // Kaydedilen hal yeni taban: kirli işaretleri temizle, ham halleri güncelle.
    let fresh = load(&bytes)?;
    let base = fresh.xf_base;
    *book = Book { kind: Some(Kind::Xlsx), ..fresh };
    book.xf_base = base;
    Ok(bytes)
}
