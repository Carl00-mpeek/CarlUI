//! Bu modül "pptx dosyasını okuyup slaytları, şekilleri ve devralınan
//! biçimleri bellekteki sunu modeline çevirelim" sorununu çözüyor. Sıra:
//! presentation.xml → asıllar (tema, renk eşlemesi, metin biçemleri) →
//! slaytlar; her slaytın düzeni gerektiğinde bir kez okunur. Yer tutucular
//! ebeveynlerinden (düzen → asıl) konum, liste düzeyleri ve gövde ayarlarını
//! devralır; slaytın kendi yazdıkları bunların üstüne biner.

mod layers;
mod shapes;
mod text;

use super::*;
use crate::{
    rich::{Run, PAlign},
    sheet::xlsx::rels,
    xml,
};
pub use layers::*;
pub use shapes::*;
pub use text::*;

type Rels = HashMap<String, (String, String)>;

/// Bir slayt parçasını okur. Düzeni `ensure_layout` ile önceden yüklenmiş olmalı.
pub fn parse_slide(d: &Deck, part: &str, src: String, r: Rels) -> Result<Slide, String> {
    let root = xml::parse(&src)?;
    let layout = r.values().find(|(t, _)| t.ends_with("/slideLayout")).map(|x| x.1.clone()).unwrap_or_default();
    let th = d.theme_for(&layout);
    let csld = root.child("cSld").ok_or("cSld yok")?;
    let tree = csld.child("spTree").ok_or("spTree yok")?;
    let mut shapes_v = Vec::new();
    {
        let empty = Vec::new();
        let parents = d.layers.get(&layout).map(|l| &l.shapes).unwrap_or(&empty);
        let cx = Ctx { th: &th, master: d.master_of(&layout), parents, dflt: &d.default_text, rels: &r, src: &src };
        shapes(tree, &cx, &mut shapes_v);
    }
    Ok(Slide {
        part: part.to_string(),
        bg: bg_of(csld, &th, &r),
        shapes: shapes_v,
        layout,
        show_master: root.attr("showMasterSp") != Some("0"),
        hidden: root.attr("show") == Some("0"),
        tree_end: tree.inner.1,
        rels: r,
        new_rels: None,
        id: 0,
        rid: String::new(),
        src,
    })
}

pub fn load(bytes: &[u8]) -> Result<Deck, String> {
    let z = Zip::parse(bytes).map_err(|e| e.to_string())?;
    let main = rels(&z, "").into_values().find(|(t, _)| t.ends_with("/officeDocument")).map(|x| x.1).unwrap_or_else(|| "ppt/presentation.xml".into());
    let main = main.trim_start_matches('/').to_string();
    let psrc = z.read_str(&main).ok_or("presentation.xml yok")?;
    let pres = xml::parse(&psrc)?;
    let prels = rels(&z, &main);
    let sz = pres.child("sldSz");
    let w = sz.and_then(|s| emu(s.attr("cx"))).unwrap_or(960.0);
    let h = sz.and_then(|s| emu(s.attr("cy"))).unwrap_or(540.0);
    let mut d = Deck { zip: z, w, h, slides: Vec::new(), layers: HashMap::new(), masters: HashMap::new(), default_text: Levels::default(), orig: Vec::new() };
    // Asılları oku (ilk asılın teması varsayılan metin biçemi için gerekir).
    let master_paths: Vec<String> = pres.child("sldMasterIdLst").map(|l| l.children.iter().filter_map(|m| m.attr("r:id")).filter_map(|id| prels.get(id).map(|x| x.1.clone())).collect()).unwrap_or_default();
    for mp in &master_paths {
        if let Some((m, l)) = load_master(&d.zip, mp, &Levels::default()) {
            d.masters.insert(mp.clone(), m);
            d.layers.insert(mp.clone(), l);
        }
    }
    if let Some(dt) = pres.child("defaultTextStyle") {
        let th = master_paths.first().and_then(|m| d.masters.get(m)).map(|m| m.theme.clone()).unwrap_or_default();
        d.default_text = lst_levels(dt, &th);
        // Asılların yer tutucu olmayan şekillerini doğru biçemle yeniden oku.
        for mp in &master_paths {
            if let Some((_, l)) = load_master(&d.zip, mp, &d.default_text) {
                d.layers.insert(mp.clone(), l);
            }
        }
    }
    let ids: Vec<(u32, String)> = pres.child("sldIdLst").map(|l| l.children.iter().filter_map(|s| Some((s.attr("id")?.parse().ok()?, s.attr("r:id")?.to_string()))).collect()).unwrap_or_default();
    for (id, rid) in ids {
        let Some((_, part)) = prels.get(&rid).cloned() else { continue };
        let Some(src) = d.zip.read_str(&part) else { continue };
        let r = rels(&d.zip, &part);
        if let Some((_, lp)) = r.values().find(|(t, _)| t.ends_with("/slideLayout")) {
            let lp = lp.clone();
            ensure_layout(&mut d, &lp);
        }
        let mut s = parse_slide(&d, &part, src, r)?;
        s.id = id;
        s.rid = rid.clone();
        d.orig.push((part, id, rid));
        d.slides.push(s);
    }
    // İlişkisi olup slayta bağlı olmayan düzenler de yeni slayt için lazım olabilir.
    let lays: Vec<String> = d.layers.values().map(|l| l.master.clone()).filter(|m| !m.is_empty()).collect();
    for m in lays {
        let mr = rels(&d.zip, &m);
        let paths: Vec<String> = mr.values().filter(|(t, _)| t.ends_with("/slideLayout")).map(|x| x.1.clone()).collect();
        for p in paths {
            ensure_layout(&mut d, &p);
        }
    }
    Ok(d)
}
