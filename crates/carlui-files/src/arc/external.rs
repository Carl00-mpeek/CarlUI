//! zip dışındaki arşivler: tar.exe, rar ve 7z.

use super::*;

/// System32'deki tar.exe (bsdtar); Windows 10 1803'ten beri vardır.
pub(super) fn tar() -> PathBuf {
    let sys = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    sys.join("System32").join("tar.exe")
}

/// Disk bu kadarın altına inerse çıkarma durur (bomba ya da yetersiz alan).
pub(super) fn reserve(total: u64) -> u64 {
    (total / 20).clamp(256 << 20, GB)
}

pub(super) fn run_tar(args: &[&std::ffi::OsStr], prog: &Progress, watch: Option<&Path>) -> Result<(), String> {
    let mut cmd = Command::new(tar());
    cmd.args(args);
    run_child(cmd, "tar.exe", prog, watch)
}

/// Komut satırı arşivleyicisini penceresiz çalıştırır; iptali ve boş alanı izler.
pub(super) fn run_child(mut cmd: Command, name: &str, prog: &Progress, watch: Option<&Path>) -> Result<(), String> {
    let mut child = cmd.creation_flags(NO_WINDOW).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped()).spawn().map_err(|e| format!("{name}: {e}"))?;
    // stderr ayrı iş parçacığında okunur: dolarsa araç beklemede kalmasın.
    let mut err = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut s = Vec::new();
        if let Some(e) = err.as_mut() {
            let _ = e.read_to_end(&mut s);
        }
        s
    });
    let stop = |child: &mut std::process::Child| {
        let _ = child.kill();
        let _ = child.wait();
    };
    let mut n = 0u32;
    loop {
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            let msg = String::from_utf8_lossy(&reader.join().unwrap_or_default()).trim().to_string();
            return if st.success() {
                Ok(())
            } else {
                Err(if msg.is_empty() { t!("arşiv açılamadı", "couldn't open the archive").to_string() } else { msg.lines().last().unwrap_or("").to_string() })
            };
        }
        if prog.cancelled() {
            stop(&mut child);
            return Err(t!("iptal edildi", "cancelled").into());
        }
        n += 1;
        if let (Some(w), true) = (watch, n.is_multiple_of(8)) {
            if let Some((free, total)) = fsx::space(w) {
                if free < reserve(total) {
                    stop(&mut child);
                    return Err(t!("disk dolmak üzere, çıkarma durduruldu (arşiv bombası olabilir)", "disk almost full, extraction stopped (possible archive bomb)").into());
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
}

pub(super) fn tar_into(file: &Path, stage: &Path, prog: &Progress) -> Result<(), String> {
    // bsdtar, -P verilmedikçe mutlak yolları ve ".."yu zaten reddeder.
    run_tar(&["-xf".as_ref(), file.as_os_str(), "-C".as_ref(), stage.as_os_str()], prog, Some(stage))
}

// ------------------------------------------------------------- rar ve 7z

/// Çıkarırken ara sıra: iptal ve disk dolmak üzere mi (bomba).
pub(super) fn keep_going(prog: &Progress, stage: &Path) -> Result<(), String> {
    if prog.cancelled() {
        return Err(t!("iptal edildi", "cancelled").into());
    }
    if let Some((free, total)) = fsx::space(stage) {
        if free < reserve(total) {
            return Err(t!("disk dolmak üzere, çıkarma durduruldu (arşiv bombası olabilir)", "disk almost full, extraction stopped (possible archive bomb)").into());
        }
    }
    Ok(())
}

/// Rar: resmî UnRAR koduyla (RAR 1.5–7, WinRAR 7'nin yeni biçimi dahil).
/// Windows'un tar.exe'si RAR 7'yi tanımaz ("Truncated data in huffman tables").
pub(super) fn rar_into(file: &Path, stage: &Path, prog: &Progress) -> Result<(), String> {
    let mut a = unrar::Archive::new(file).open_for_processing().map_err(|e| e.to_string())?;
    while let Some(h) = a.read_header().map_err(|e| e.to_string())? {
        keep_going(prog, stage)?;
        let e = h.entry();
        if e.is_encrypted() {
            return Err(t!("şifreli arşiv, açılamıyor", "encrypted archive, can't open").into());
        }
        let (name, size, file) = (e.filename.to_string_lossy().into_owned(), e.unpacked_size, e.is_file());
        a = if file {
            prog.set_current(&name);
            // UnRAR mutlak yolları ve ".."yu atar; geri kalanı `sanitize` denetler.
            let next = h.extract_with_base(stage).map_err(|e| format!("{name}: {e}"))?;
            prog.done.fetch_add(size, Ordering::Relaxed);
            next
        } else {
            h.skip().map_err(|e| e.to_string())?
        };
    }
    Ok(())
}

/// 7z: saf Rust çözücüyle (LZMA, LZMA2, PPMd, BZip2, Deflate, BCJ…).
/// Windows'un tar.exe'si LZMA'yı bilmez; 7-Zip'in varsayılanı da LZMA2.
pub(super) fn sz_into(file: &Path, stage: &Path, prog: &Progress) -> Result<(), String> {
    let mut n = 0u32;
    sevenz_rust2::decompress_file_with_extract_fn(file, stage, |entry, data, path| {
        n += 1;
        if n.is_multiple_of(16) || entry.size() > 64 << 20 {
            keep_going(prog, stage).map_err(std::io::Error::other)?;
        }
        if entry.is_directory() {
            std::fs::create_dir_all(path)?;
            return Ok(true);
        }
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        prog.set_current(entry.name());
        let mut w = std::fs::File::create(path)?;
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            if prog.cancelled() {
                return Err(std::io::Error::other(t!("iptal edildi", "cancelled").to_string()).into());
            }
            let k = data.read(&mut buf)?;
            if k == 0 {
                break;
            }
            w.write_all(&buf[..k])?;
            prog.done.fetch_add(k as u64, Ordering::Relaxed);
        }
        Ok(true)
    })
    .map_err(|e| e.to_string())
}

pub(super) fn ext_of(file: &Path) -> String {
    file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Arşivi `stage`e açar: rar ve 7z önce kendi çözücümüzle; olmazsa (ya da
/// diğer biçimlerde) `tar.exe` ile. Uzantısı yanlış dosya da böylece açılır.
pub(super) fn unpack_into(file: &Path, stage: &Path, prog: &Progress) -> Result<(), String> {
    let own: Option<fn(&Path, &Path, &Progress) -> Result<(), String>> = match ext_of(file).as_str() {
        "rar" | "cbr" => Some(rar_into),
        "7z" | "cb7" => Some(sz_into),
        _ => None,
    };
    let Some(own) = own else { return tar_into(file, stage, prog) };
    match own(file, stage, prog) {
        Ok(()) => Ok(()),
        Err(e) if prog.cancelled() => Err(e),
        Err(e) => {
            warn!("arşiv: kendi çözücü başaramadı ({e}), tar.exe deneniyor");
            let _ = std::fs::remove_dir_all(stage);
            let _ = std::fs::create_dir_all(stage);
            prog.done.store(0, Ordering::Relaxed);
            // tar da başaramazsa ilk (daha anlamlı) hata gösterilir.
            tar_into(file, stage, prog).map_err(|_| e)
        }
    }
}

/// Boş ara klasöre çıkarır, denetler, sonra hedefe taşır.
pub(super) fn tar_extract(file: &Path, dest: &Path, prog: &Progress) -> Report {
    let mut rep = Report::default();
    let zone = zone(file);
    let stage = dest.join(format!(".carlui-{:x}", std::process::id() as u64 ^ (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0))));
    if let Err(e) = std::fs::create_dir_all(&stage) {
        rep.fail(dest, e);
        return rep;
    }
    prog.set_current(&file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let r = unpack_into(file, &stage, prog);
    if let Err(e) = r {
        let _ = std::fs::remove_dir_all(&stage);
        rep.fail(file, e);
        rep.cancelled = prog.cancelled();
        return rep;
    }
    sanitize(&stage, zone.as_deref(), &mut rep);
    if let Ok(rd) = std::fs::read_dir(&stage) {
        for e in rd.flatten() {
            let to = fsx::unique(&dest.join(e.file_name()));
            match std::fs::rename(e.path(), &to) {
                Ok(()) => {
                    rep.ok += 1;
                    rep.made.push(to);
                }
                Err(err) => rep.fail(&e.path(), err),
            }
        }
    }
    let _ = std::fs::remove_dir_all(&stage);
    rep.cancelled = prog.cancelled();
    rep
}
