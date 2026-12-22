//! Sürükleyerek sıralamanın hesabı: imlecin altındaki sıra ve uygulamaların
//! dock'taki dizilişi. Görsel ya da pencere bilmez; testleri aşağıda.

/// Sıra değişsin diye ikon, bulunduğu sıranın merkezinden bu kadar (slot
/// oranı) uzaklaşmalı. Yarımdan biraz fazla: imleç tam sınırda titrerken
/// komşular gidip gelmesin.
const LEAVE: f32 = 0.55;

/// Sürüklenen ikonun uygulamalar arasındaki yeni sırası.
///
/// `x`: ikonun merkezi, `first`: ilk uygulama sırasının merkezi, `n`: uygulama
/// sayısı, `cur`: şimdiki sıra. Sıraların yeri sürükleme boyunca sabittir;
/// komşuların o anki (yeni kaymış) konumlarına bakılmaz.
pub(super) fn target(x: f32, first: f32, slot: f32, n: usize, cur: usize) -> usize {
    let at = (x - first) / slot;
    if (at - cur as f32).abs() < LEAVE {
        return cur;
    }
    (at.round().max(0.0) as usize).min(n.saturating_sub(1))
}

/// `from` sırasındaki öğeyi `to` sırasına taşır, aradakiler bir kayar.
pub(super) fn shift(order: &mut Vec<usize>, from: usize, to: usize) {
    let i = order.remove(from);
    order.insert(to.min(order.len()), i);
}

/// Bırakılan açık uygulama sabitlensin mi: baştaki sabitlenmişlerin arasına ya da
/// hemen arkasına bırakıldıysa evet. `others`: öbür uygulamalar sırayla, sabitlenmiş mi.
pub(super) fn pins_at(others: &[bool], at: usize) -> bool {
    at <= others.iter().take_while(|&&p| p).count()
}

/// Uygulamaların (anahtar, sabitlenmiş mi) dock'taki dizilişi. `order` kullanıcının
/// sürükleyerek kurduğu sıradır; boşsa gelen sıra (sabitlenmişler, açıklar) kalır.
///
/// - Sırada olmayan açık uygulama en sona, sabitlenmiş ise son sabitlenmişin arkasına gelir.
/// - Sabitlenmişler kendi aralarında hep ayardaki sıradadır (ayar dışarıdan da değişebilir).
pub(super) fn arrange(apps: &[(&str, bool)], order: &[String]) -> Vec<usize> {
    if order.is_empty() {
        return (0..apps.len()).collect();
    }
    let rank = |i: usize| order.iter().position(|k| k == apps[i].0);
    let mut out: Vec<usize> = (0..apps.len()).filter(|&i| rank(i).is_some()).collect();
    out.sort_by_key(|&i| rank(i));
    for i in (0..apps.len()).filter(|&i| rank(i).is_none()) {
        let at = if apps[i].1 { out.iter().rposition(|&o| apps[o].1).map_or(0, |p| p + 1) } else { out.len() };
        out.insert(at, i);
    }
    let mut pins = (0..apps.len()).filter(|&i| apps[i].1);
    for o in out.iter_mut().filter(|o| apps[**o].1) {
        if let Some(p) = pins.next() {
            *o = p;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLOT: f32 = 40.0;
    const FIRST: f32 = -100.0;

    /// `from` sırasındaki ikonu verilen sıralara (kesirli) adım adım sürükler;
    /// her durakta varılan sırayı döndürür.
    fn drag(n: usize, from: usize, stops: &[f32]) -> Vec<usize> {
        let (mut cur, mut x) = (from, FIRST + from as f32 * SLOT);
        stops
            .iter()
            .map(|s| {
                let to = FIRST + s * SLOT;
                while (to - x).abs() > 0.01 {
                    x += (to - x).clamp(-3.0, 3.0);
                    cur = target(x, FIRST, SLOT, n, cur);
                }
                cur
            })
            .collect()
    }

    fn keys(k: &[&str]) -> Vec<String> {
        k.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn tek_surukleme_her_siradan_gecer() {
        assert_eq!(drag(6, 0, &[1.0, 2.0, 3.0, 4.0, 5.0]), [1, 2, 3, 4, 5]);
        assert_eq!(drag(6, 5, &[4.0, 3.0, 2.0, 1.0, 0.0]), [4, 3, 2, 1, 0]);
        // Aynı sürüklemede yön değiştirmek.
        assert_eq!(drag(6, 2, &[5.0, 1.0, 3.0, 0.0]), [5, 1, 3, 0]);
    }

    #[test]
    fn uclarin_disinda_ilk_ve_son_sirada_kalir() {
        assert_eq!(drag(4, 1, &[3.4, 9.0, -6.0, 9.0]), [3, 3, 0, 3]);
        assert_eq!(drag(1, 0, &[5.0, -5.0]), [0, 0]);
    }

    #[test]
    fn hizli_harekette_ara_siralar_atlanir() {
        assert_eq!(target(FIRST + 4.0 * SLOT, FIRST, SLOT, 6, 0), 4);
        assert_eq!(target(FIRST, FIRST, SLOT, 6, 5), 0);
    }

    #[test]
    fn sinirda_titremez() {
        let mid = FIRST + 1.5 * SLOT;
        let mut cur = 1;
        let mut changes = 0;
        for k in 0..20 {
            let next = target(mid + if k % 2 == 0 { 1.0 } else { -1.0 }, FIRST, SLOT, 4, cur);
            changes += (next != cur) as usize;
            cur = next;
        }
        assert!(changes <= 1, "{changes}");
    }

    #[test]
    fn tasima_aradakileri_kaydirir() {
        let mut v = vec![0, 1, 2, 3, 4];
        shift(&mut v, 1, 3);
        assert_eq!(v, [0, 2, 3, 1, 4]);
        shift(&mut v, 3, 1);
        assert_eq!(v, [0, 1, 2, 3, 4]);
        shift(&mut v, 0, 99);
        assert_eq!(v, [1, 2, 3, 4, 0]);
    }

    #[test]
    fn surukleme_yapilmadiysa_sira_degismez() {
        assert_eq!(arrange(&[("a", true), ("x", false), ("y", false)], &[]), [0, 1, 2]);
    }

    #[test]
    fn acik_uygulamalarin_sirasi_korunur() {
        let apps = [("a", true), ("b", true), ("x", false), ("y", false)];
        // Açıklar kendi arasında; sabitlenmiş açıkların arasında.
        assert_eq!(arrange(&apps, &keys(&["a", "b", "y", "x"])), [0, 1, 3, 2]);
        assert_eq!(arrange(&apps, &keys(&["b", "x", "a", "y"])), [0, 2, 1, 3]);
    }

    #[test]
    fn yeni_gelenler_yerini_bulur_sabitler_ayardaki_sirada_kalir() {
        // z yeni açıldı, c yeni sabitlendi, kapanan "eski" yok sayılır.
        let apps = [("a", true), ("c", true), ("x", false), ("z", false)];
        assert_eq!(arrange(&apps, &keys(&["eski", "x", "a"])), [2, 0, 1, 3]);
        // Sabitlenmiş hiç yokken yeni sabitlenen başa gelir.
        assert_eq!(arrange(&[("p", true), ("x", false)], &keys(&["x"])), [0, 1]);
    }

    #[test]
    fn acik_uygulama_yalnizca_sabitlerin_yaninda_sabitlenir() {
        let others = [true, true, false, true];
        assert_eq!((0..=4).map(|at| pins_at(&others, at)).collect::<Vec<_>>(), [true, true, true, false, false]);
    }
}
