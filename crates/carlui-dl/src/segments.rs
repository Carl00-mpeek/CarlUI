//! Parça tablosu (saf mantık, ağ ve dosya yok).
//!
//! Her parça `[pos, end)` aralığını indirir. Bir bağlantı yazmadan önce bayt
//! ayırır (`reserve`, `pos` ilerler), yazdıktan sonra onaylar (`commit`,
//! `done` ilerler). Yan dosyaya yalnızca `done` yazılır: yazılmamış bayt asla
//! "indi" sayılmaz. İşi biten bağlantı en çok kalanı olan parçayı ikiye böler
//! ve ikinci yarıyı alır (dinamik bölme); böylece yavaş bir parça sona kalmaz.

/// Bölünmeye değer en küçük yarım (bundan azını ikiye bölmek kazandırmaz).
pub const MIN_SPLIT: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seg {
    /// Sıradaki ayrılacak bayt.
    pub pos: u64,
    /// Yazılıp onaylanmış son bayt + 1 (`done ≤ pos`).
    pub done: u64,
    /// Bitiş (hariç).
    pub end: u64,
    /// Bir bağlantı bu parça üzerinde çalışıyor.
    pub busy: bool,
}

impl Seg {
    pub fn left(&self) -> u64 {
        self.end.saturating_sub(self.pos)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub segs: Vec<Seg>,
}

impl Table {
    /// `total` baytı `n` eşit parçaya böler.
    pub fn initial(total: u64, n: usize) -> Table {
        let n = (n.max(1) as u64).min(total.max(1));
        let size = total / n;
        let segs = (0..n)
            .map(|i| {
                let start = i * size;
                let end = if i + 1 == n { total } else { start + size };
                Seg { pos: start, done: start, end, busy: false }
            })
            .filter(|s| s.end > s.pos)
            .collect();
        Table { segs }
    }

    /// Yan dosyadan: (done, end) çiftleri.
    pub fn resume(pairs: &[(u64, u64)]) -> Table {
        Table { segs: pairs.iter().map(|&(done, end)| Seg { pos: done, done, end, busy: false }).collect() }
    }

    /// Yan dosyaya: yalnızca onaylanmış baytlar; bitmiş parçalar atılır.
    pub fn snapshot(&self) -> Vec<(u64, u64)> {
        self.segs.iter().filter(|s| s.done < s.end).map(|s| (s.done, s.end)).collect()
    }

    /// Bir bağlantıya iş verir: önce sahipsiz parça, yoksa en büyük kalanı
    /// böler. Dönüş: parça sırası. `None` = verilecek iş kalmadı.
    pub fn claim(&mut self) -> Option<usize> {
        if let Some(i) = self.segs.iter().position(|s| !s.busy && s.left() > 0) {
            self.segs[i].busy = true;
            return Some(i);
        }
        let (i, s) = self.segs.iter().enumerate().filter(|(_, s)| s.busy).max_by_key(|(_, s)| s.left())?;
        if s.left() < 2 * MIN_SPLIT {
            return None;
        }
        let mid = s.pos + s.left() / 2;
        let end = s.end;
        self.segs[i].end = mid;
        self.segs.push(Seg { pos: mid, done: mid, end, busy: true });
        Some(self.segs.len() - 1)
    }

    /// `want` bayt ayırır; dönüş (konum, ayrılan). 0 = parça bitti (bölünmüş olabilir).
    pub fn reserve(&mut self, i: usize, want: u64) -> (u64, u64) {
        let s = &mut self.segs[i];
        let n = want.min(s.left());
        let at = s.pos;
        s.pos += n;
        (at, n)
    }

    /// Yazılan baytları onaylar.
    pub fn commit(&mut self, i: usize, n: u64) {
        let s = &mut self.segs[i];
        s.done = (s.done + n).min(s.pos);
    }

    /// Bağlantı parçayı bırakır (hata, duraklatma); ayrılıp yazılmayan geri alınır.
    pub fn release(&mut self, i: usize) {
        let s = &mut self.segs[i];
        s.pos = s.done;
        s.busy = false;
    }

    /// Parçanın sıradaki indirilecek baytı ve bitişi.
    pub fn range(&self, i: usize) -> (u64, u64) {
        (self.segs[i].pos, self.segs[i].end)
    }

    /// Onaylanmış toplam bayt (`total` dosyada).
    pub fn written(&self, total: u64) -> u64 {
        let missing: u64 = self.segs.iter().map(|s| s.end.saturating_sub(s.done)).sum();
        total.saturating_sub(missing)
    }

    pub fn finished(&self) -> bool {
        self.segs.iter().all(|s| s.done >= s.end)
    }
}
