//! Bu modül "hoparlördeki sesin ne kadarı şarkı?" sorununu çözüyor: tek
//! uygulamanın sesi ayrı yakalanamadığında (bkz. `source.rs`) hoparlöre giden
//! karışık ses gelir (Discord'daki arkadaşlar, oyun sesi dahil). Her uygulamanın kendi
//! ses ölçeri ise ayrı okunabilir. Medya uygulamasının tepe değerinin tüm
//! uygulamaların toplamına oranı ("pay") karışık sese çarpan olur: yalnızca
//! arkadaşlar konuşurken pay ~0'dır, çubuklar durur. Uygulamanın kendi ses
//! kaydırıcısı kısıksa yakalanan ses de kısıktır; çarpan bunu geri büyütür.

/// Bu kadar kısık tepe "kimse çalmıyor" sayılır.
const QUIET: f32 = 1e-5;
/// Payın yeni ölçüme yaklaşma oranı (adım başına). Ölçerler ~10 ms'lik anlık
/// tepe verir; tek ölçüm gürültülü olduğundan biraz yumuşatılır.
const FOLLOW: f32 = 0.5;
/// Uygulama sesi bundan kısıksa daha fazla büyütülmez (gürültü büyümesin).
const MIN_VOLUME: f32 = 0.05;

/// Ölçeri karışımın tepesine bu kadar (oran) yakın oturum, kendi sesini değil
/// hoparlörü gösteriyor sayılır.
const SAME: f32 = 1e-3;

/// Medya dışındaki seslerin tepesi. `mix`: hoparlöre giden karışımın tepesi
/// (bilinmiyorsa 0), `rest`: diğer oturumların tepeleri. Hoparlörü dinleyen
/// uygulamaların (Discord) ölçeri şarkıyı da gösterir; bunlar sayılmaz, yoksa
/// şarkının payı kendi yankısıyla düşer. Böyle bir uygulamanın kendi sesi
/// varsa karışımın medyayı aşan kısmında görünür.
pub fn other(media: f32, mix: f32, rest: &[f32]) -> f32 {
    let own: f32 = rest.iter().filter(|&&p| mix <= 0.0 || (p - mix).abs() > mix * SAME).sum();
    own.max(mix - media).max(0.0)
}

/// Medyanın karışımdaki payı (0..1).
pub fn share(media: f32, other: f32) -> f32 {
    let total = media + other;
    if total < QUIET { 0.0 } else { (media / total).clamp(0.0, 1.0) }
}

/// Yakalanan örneklere uygulanacak çarpan: pay, uygulama sesine bölünür.
pub fn gain(share: f32, volume: f32) -> f32 {
    share / volume.clamp(MIN_VOLUME, 1.0)
}

/// Payı adımlar boyunca yumuşatır; ilk ölçüm doğrudan alınır.
#[derive(Default)]
pub struct Smooth(Option<f32>);

impl Smooth {
    pub fn update(&mut self, v: f32) -> f32 {
        let s = match self.0 {
            Some(p) => p + (v - p) * FOLLOW,
            None => v,
        };
        self.0 = Some(s);
        s
    }
}
