//! zip yazma: yeni arşiv, var olana ekleme ve öğe yenileme.

use super::*;

pub(super) fn options(mtime: u64) -> zip::write::SimpleFileOptions {
    let mut o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(false);
    if let Some((y, mo, d, h, mi, s)) = fsx::local_parts(mtime) {
        if let Ok(dt) = zip::DateTime::from_date_and_time(y, mo, d, h, mi, s) {
            o = o.last_modified_time(dt);
        }
    }
    o
}

/// Sıkıştırmaya değer mi? Uzantıya değil içeriğe bakılır: dosyanın birkaç
/// yerinden alınan örnekler hızlıca sıkıştırılır. Belirgin küçülmüyorsa
/// (jpg, mp4, 7z, zip… ya da rastgele veri) dosya zaten sıkışıktır;
/// yeniden sıkıştırmak yalnız zaman alır, arşive olduğu gibi (Stored) konur.
/// Adı ".7z" olup içi düz metin olan dosya yine küçültülür.
pub(super) fn worth_compressing(path: &Path, len: u64) -> bool {
    // Testte eski davranışla karşılaştırmak için (her şey Deflate).
    #[cfg(test)]
    if std::env::var_os("CARLUI_ZIP_OLD").is_some() {
        return true;
    }
    use std::io::Seek;
    /// Örnek başına okunan; küçük dosyalar denenmeden sıkıştırılır.
    const SAMPLE: u64 = 128 * 1024;
    if len < 4096 {
        return true;
    }
    let Ok(mut f) = std::fs::File::open(path) else { return true };
    // Büyük dosyada baş, iki ara ve son bölgeden; küçükte bütünü.
    let spots: Vec<u64> = if len <= SAMPLE * 4 { vec![0] } else { (0..4).map(|i| (len - SAMPLE) * i / 3).collect() };
    let mut z = flate2::write::DeflateEncoder::new(std::io::sink(), flate2::Compression::fast());
    let mut buf = vec![0u8; SAMPLE.min(len) as usize];
    let mut read = 0u64;
    for at in spots {
        if f.seek(std::io::SeekFrom::Start(at)).is_err() {
            return true;
        }
        let n = match f.read(&mut buf) {
            Ok(n) => n,
            Err(_) => return true,
        };
        read += n as u64;
        if z.write_all(&buf[..n]).is_err() {
            return true;
        }
    }
    let _ = z.flush();
    let out = z.total_out();
    // %5'ten az kazanç: sıkıştırmaya değmez.
    read == 0 || (out as f64) < read as f64 * 0.95
}

/// Öğenin seçenekleri: sıkışmayan içerik saklanır, diğerleri Deflate.
pub(super) fn file_options(path: &Path, mtime: u64, len: u64) -> zip::write::SimpleFileOptions {
    let o = options(mtime);
    if worth_compressing(path, len) {
        o
    } else {
        o.compression_method(zip::CompressionMethod::Stored)
    }
}

/// Arşive girecek öğe (ağaç önce gezilir, sonra sırayla yazılır).
pub(super) enum Node {
    Dir { path: PathBuf, name: String, mtime: u64 },
    File { path: PathBuf, name: String, mtime: u64, len: u64 },
}

/// Bundan büyük dosyalar belleğe alınmadan, sırayla akıtılarak sıkıştırılır.
pub(super) const BIG: u64 = 32 << 20;
/// Paralel sıkıştırılan bir öbekteki en çok ham veri (bellek sınırı).
pub(super) const BATCH: u64 = 256 << 20;

/// Dosyayı tek başına, bellekteki küçük bir zip'e sıkıştırır (iş parçacığında).
pub(super) fn pack_one(path: &Path, name: &str, mtime: u64, len: u64, prog: &Progress, buf: &mut [u8]) -> Result<Vec<u8>, String> {
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::with_capacity(len as usize / 2 + 256)));
    w.start_file(name, file_options(path, mtime, len)).map_err(|e| e.to_string())?;
    loop {
        if prog.cancelled() {
            return Err(t!("iptal edildi", "cancelled").into());
        }
        let n = f.read(buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        w.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        prog.done.fetch_add(n as u64, Ordering::Relaxed);
    }
    Ok(w.finish().map_err(|e| e.to_string())?.into_inner())
}

/// Dosya ve klasörleri yazara ekler; arşiv içi adları `inner/ad` olur.
/// Bağlantılara girilmez (döngü ve beklenmedik yerleri arşivleme olmasın).
///
/// Hız: küçük ve orta dosyalar öbekler hâlinde tüm çekirdeklerde aynı anda
/// sıkıştırılır, sonra sırayla (yeniden sıkıştırmadan) arşive kopyalanır;
/// büyük dosyalar akıtılır. Arşivdeki sıra ve içerik tek iş parçacığıyla
/// yazılanla aynıdır.
pub(super) fn add_all<W: Write + std::io::Seek>(w: &mut zip::ZipWriter<W>, files: &[PathBuf], inner: &str, skip: &Path, prog: &Progress, rep: &mut Report) {
    let items = walk(files, inner, skip, prog, rep);
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 16);
    // Testte karşılaştırma için iş parçacığı sayısı değiştirilebilir.
    #[cfg(test)]
    let workers = std::env::var("CARLUI_ZIP_THREADS").ok().and_then(|v| v.parse().ok()).unwrap_or(workers);
    let mut buf = vec![0u8; 256 * 1024];
    let mut i = 0;
    while i < items.len() {
        if prog.cancelled() {
            return;
        }
        if let Node::File { path, name, mtime, len } = &items[i] {
            if *len >= BIG {
                stream_one(w, path, name, *mtime, *len, prog, rep, &mut buf);
                i += 1;
                continue;
            }
        }
        // Öbek: büyük dosyaya ya da bellek sınırına kadar ardışık öğeler.
        let mut j = i;
        let mut raw = 0u64;
        while j < items.len() && raw < BATCH {
            match &items[j] {
                Node::File { len, .. } if *len >= BIG => break,
                Node::File { len, .. } => raw += len,
                Node::Dir { .. } => {}
            }
            j += 1;
        }
        let batch = &items[i..j];
        let out: Vec<std::sync::Mutex<Option<Result<Vec<u8>, String>>>> = batch.iter().map(|_| std::sync::Mutex::new(None)).collect();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let files_in = batch.iter().filter(|it| matches!(it, Node::File { .. })).count();
        std::thread::scope(|s| {
            for _ in 0..workers.min(files_in.max(1)) {
                s.spawn(|| {
                    let mut buf = vec![0u8; 256 * 1024];
                    loop {
                        let k = next.fetch_add(1, Ordering::Relaxed);
                        let Some(it) = batch.get(k) else { break };
                        if let Node::File { path, name, mtime, len } = it {
                            if prog.cancelled() {
                                break;
                            }
                            prog.set_current(name);
                            let r = pack_one(path, name, *mtime, *len, prog, &mut buf);
                            *out[k].lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                        }
                    }
                });
            }
        });
        for (it, res) in batch.iter().zip(out) {
            match it {
                Node::Dir { path, name, mtime } => {
                    if let Err(e) = w.add_directory(format!("{name}/"), options(*mtime)) {
                        rep.fail(path, e);
                    }
                }
                Node::File { path, .. } => {
                    let r = match res.into_inner().unwrap_or_else(|e| e.into_inner()) {
                        Some(Ok(bytes)) => (|| -> Result<(), String> {
                            let mut a = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
                            let f = a.by_index_raw(0).map_err(|e| e.to_string())?;
                            w.raw_copy_file(f).map_err(|e| e.to_string())
                        })(),
                        Some(Err(e)) => Err(e),
                        None => Err(t!("iptal edildi", "cancelled").into()),
                    };
                    match r {
                        Ok(()) => rep.ok += 1,
                        Err(e) => rep.fail(path, e),
                    }
                }
            }
        }
        i = j;
    }
}

/// Büyük dosyayı doğrudan arşive akıtır.
#[allow(clippy::too_many_arguments)]
pub(super) fn stream_one<W: Write + std::io::Seek>(w: &mut zip::ZipWriter<W>, path: &Path, name: &str, mtime: u64, len: u64, prog: &Progress, rep: &mut Report, buf: &mut [u8]) {
    prog.set_current(name);
    let r = (|| -> Result<(), String> {
        let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
        w.start_file(name, file_options(path, mtime, len).large_file(len >= 0xFFFF_FFFF)).map_err(|e| e.to_string())?;
        loop {
            if prog.cancelled() {
                return Err(t!("iptal edildi", "cancelled").into());
            }
            let n = f.read(buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            w.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            prog.done.fetch_add(n as u64, Ordering::Relaxed);
        }
        Ok(())
    })();
    match r {
        Ok(()) => rep.ok += 1,
        Err(e) => rep.fail(path, e),
    }
}

/// Eklenecek ağacı sırayla gezer (klasör, ardından içindekiler, ada göre).
pub(super) fn walk(files: &[PathBuf], inner: &str, skip: &Path, prog: &Progress, rep: &mut Report) -> Vec<Node> {
    let mut items = Vec::new();
    let mut stack: Vec<(PathBuf, String)> = files.iter().filter_map(|p| p.file_name().map(|n| (p.clone(), if inner.is_empty() { n.to_string_lossy().into_owned() } else { format!("{inner}/{}", n.to_string_lossy()) }))).collect();
    stack.reverse();
    while let Some((p, name)) = stack.pop() {
        if prog.cancelled() {
            break;
        }
        // Arşiv kendi içine eklenmesin.
        if p == skip {
            continue;
        }
        let Ok(m) = std::fs::symlink_metadata(&p) else {
            rep.fail(&p, t!("bulunamadı", "not found"));
            continue;
        };
        let mtime = m.last_write_time();
        if m.file_attributes() & ATTR_REPARSE != 0 && m.file_attributes() & 0x10 != 0 {
            rep.fail(&p, t!("bağlantı klasörü atlandı", "linked folder skipped"));
            continue;
        }
        if m.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&p) {
                let mut kids: Vec<_> = rd.flatten().map(|e| (e.path(), format!("{name}/{}", e.file_name().to_string_lossy()))).collect();
                kids.sort();
                kids.reverse();
                stack.extend(kids);
            }
            items.push(Node::Dir { path: p, name, mtime });
            continue;
        }
        items.push(Node::File { path: p, name, mtime, len: m.len() });
    }
    items
}

/// Yeni zip oluşturur.
pub fn create_zip(out: &Path, files: &[PathBuf], prog: &Progress) -> Report {
    let mut rep = Report::default();
    prog.total.store(fsx::measure(files, prog), Ordering::Relaxed);
    let res = (|| -> Result<(), String> {
        let f = std::fs::File::create(out).map_err(|e| e.to_string())?;
        let mut w = zip::ZipWriter::new(std::io::BufWriter::new(f));
        add_all(&mut w, files, "", out, prog, &mut rep);
        w.finish().map_err(|e| e.to_string())?;
        Ok(())
    })();
    if let Err(e) = res {
        rep.fail(out, e);
    }
    if prog.cancelled() || rep.ok == 0 {
        let _ = std::fs::remove_file(out);
    } else {
        rep.made.push(out.to_path_buf());
    }
    rep.cancelled = prog.cancelled();
    rep
}

/// Var olan zip'e, içindeki `inner` klasörüne ekler. Aynı adlı öğe varsa
/// eklenmez (zip'te aynı ad iki kez olamaz). Yazma yarıda kalırsa arşiv
/// bozulmasın diye önce yedeği alınır.
pub fn zip_add(file: &Path, files: &[PathBuf], inner: &str, prog: &Progress) -> Report {
    let mut rep = Report::default();
    prog.total.store(fsx::measure(files, prog), Ordering::Relaxed);
    let backup = file.with_extension("carlui-yedek");
    let res = (|| -> Result<(), String> {
        let existing = zip_list(file)?;
        let mut keep = Vec::new();
        for p in files {
            let Some(n) = p.file_name() else { continue };
            let name = if inner.is_empty() { n.to_string_lossy().into_owned() } else { format!("{inner}/{}", n.to_string_lossy()) };
            if existing.iter().any(|it| it.path.to_lowercase() == name.to_lowercase()) {
                rep.fail(p, t!("arşivde aynı adlı öğe var", "the archive already has an item with this name"));
            } else {
                keep.push(p.clone());
            }
        }
        if keep.is_empty() {
            return Ok(());
        }
        std::fs::copy(file, &backup).map_err(|e| e.to_string())?;
        let f = std::fs::OpenOptions::new().read(true).write(true).open(file).map_err(|e| e.to_string())?;
        let mut w = zip::ZipWriter::new_append(f).map_err(|e| e.to_string())?;
        add_all(&mut w, &keep, inner, file, prog, &mut rep);
        w.finish().map_err(|e| e.to_string())?;
        Ok(())
    })();
    let broken = res.is_err() || prog.cancelled() || zip_list(file).is_err();
    if let Err(e) = res {
        rep.fail(file, e);
    }
    if backup.exists() {
        if broken {
            let _ = std::fs::rename(&backup, file).or_else(|_| std::fs::copy(&backup, file).map(|_| ()));
        }
        let _ = std::fs::remove_file(&backup);
    }
    rep.cancelled = prog.cancelled();
    rep
}

/// Zip'teki `inner` öğesinin içeriğini `src` ile yeniler (öğe silinmişse sona
/// ekler). Arşiv yerinde değiştirilmez: yanına yenisi yazılır, denetlenir ve
/// tek adımda eskisinin yerine konur; bir sorun çıkarsa eskisi olduğu gibi kalır.
pub fn zip_replace(file: &Path, inner: &str, src: &Path, prog: &Progress) -> Report {
    let mut rep = Report::default();
    let tmp = fsx::unique(&file.with_extension("carlui-yeni"));
    let res = (|| -> Result<(), String> {
        let text = |e: zip::result::ZipError| e.to_string();
        let m = std::fs::metadata(src).map_err(|e| e.to_string())?;
        let old = std::fs::metadata(file).map_err(|e| e.to_string())?;
        if old.permissions().readonly() {
            return Err(t!("arşiv salt okunur", "the archive is read-only").into());
        }
        if fsx::space(file).is_some_and(|(free, _)| free < old.len().saturating_add(m.len())) {
            return Err(t!("diskte yeterli yer yok", "not enough disk space").into());
        }
        prog.total.store(m.len(), Ordering::Relaxed);
        let f = std::fs::File::open(file).map_err(|e| e.to_string())?;
        let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(text)?;
        // Şifreli öğe olduğu gibi kopyalanınca şifre bilgisi kaybolurdu.
        for i in 0..z.len() {
            if z.by_index_raw(i).map_err(text)?.encrypted() {
                return Err(t!("arşivde şifreli öğe var, değişiklik yazılamadı", "the archive has encrypted entries, can't write the change").into());
            }
        }
        let mut w = zip::ZipWriter::new(std::io::BufWriter::new(std::fs::File::create(&tmp).map_err(|e| e.to_string())?));
        w.set_raw_comment(z.comment().into()).map_err(text)?;
        let mut buf = vec![0u8; 256 * 1024];
        let mut put = |w: &mut zip::ZipWriter<_>, o: zip::write::SimpleFileOptions| -> Result<(), String> {
            let mut f = std::fs::File::open(src).map_err(|e| e.to_string())?;
            w.start_file(inner, o.large_file(m.len() >= 0xFFFF_FFFF)).map_err(text)?;
            loop {
                if prog.cancelled() {
                    return Err(t!("iptal edildi", "cancelled").into());
                }
                let n = f.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    return Ok(());
                }
                w.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                prog.done.fetch_add(n as u64, Ordering::Relaxed);
            }
        };
        prog.set_current(inner);
        let opts = file_options(src, m.last_write_time(), m.len());
        let mut found = false;
        for i in 0..z.len() {
            if prog.cancelled() {
                return Err(t!("iptal edildi", "cancelled").into());
            }
            let e = z.by_index_raw(i).map_err(text)?;
            if found || e.is_dir() || e.name().map_or(true, |n| norm(&n) != inner) {
                w.raw_copy_file(e).map_err(text)?;
                continue;
            }
            found = true;
            // Sıkıştırılmadan duran öğe öyle kalır (epub'ın "mimetype"ı gibi).
            let mut o = if e.compression() == zip::CompressionMethod::Stored { opts.compression_method(zip::CompressionMethod::Stored) } else { opts };
            if let Some(mode) = e.unix_mode() {
                o = o.unix_permissions(mode);
            }
            drop(e);
            put(&mut w, o)?;
        }
        if !found {
            put(&mut w, opts)?;
        }
        let f = w.finish().map_err(text)?.into_inner().map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
        drop((f, z));
        // Yazılan arşiv okunabiliyor mu?
        zip_list(&tmp)?;
        fsx::replace(&tmp, file)
    })();
    match res {
        Ok(()) => rep.ok = 1,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            rep.fail(file, e);
        }
    }
    rep.cancelled = prog.cancelled();
    rep
}
