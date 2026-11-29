//! Bu modül "modelleri hangi motorla, ekran kartında nasıl çalıştırırız?"
//! sorusunu çözüyor. ONNX Runtime (MIT, Microsoft) kurucuya konmaz: ilk
//! yapay zekâ modeli indirilirken resmi NuGet paketinden (DirectML derlemesi)
//! `onnxruntime.dll` çıkarılır. DirectML her üreticinin (NVIDIA, AMD, Intel)
//! ekran kartında çalışır; Windows'un kendi kopyası (Win10'da 1.0) motora eski
//! kaldığından istenen sürüm de NuGet'ten alınıp yanına konur. Ekran kartı
//! açılamazsa işlemciye düşülür.

use ort::session::{builder::GraphOptimizationLevel, Session};
use std::{
    path::PathBuf,
    sync::{atomic::AtomicBool, OnceLock},
};

pub const ORT_VERSION: &str = "1.24.4";
pub(crate) const ORT_URL: &str = "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime.directml/1.24.4/microsoft.ml.onnxruntime.directml.1.24.4.nupkg";
pub(crate) const ORT_SIZE: u64 = 12_458_649;
pub(crate) const ORT_SHA256: &str = "57e9f11b73437bef7a309496135d4c1f96b1a8e9ddba60013fa27bfc1d788681";

pub fn dll() -> PathBuf {
    crate::store::root().join("onnxruntime").join("onnxruntime.dll")
}

/// Motorun istediği DirectML (Microsoft.AI.DirectML paketinden).
pub fn dml_dll() -> PathBuf {
    dll().with_file_name("DirectML.dll")
}

// Motorun istediği DirectML sürümü. Paketin tamamı 200 MB; içinden yalnızca
// `bin/x64-win/DirectML.dll` kaydının bayt aralığı (yerel başlık + sıkışık
// veri) indirilir.
pub(crate) const DML_URL: &str = "https://api.nuget.org/v3-flatcontainer/microsoft.ai.directml/1.15.4/microsoft.ai.directml.1.15.4.nupkg";
pub(crate) const DML_ENTRY: &str = "bin/x64-win/DirectML.dll";
pub(crate) const DML_FROM: u64 = 142_873_380;
pub(crate) const DML_SIZE: u64 = 9_332_795;
pub(crate) const DML_PART_SHA256: &str = "881b74f738250da8b6ef896d745bdb3bc1371ea44dbfea78eeafbf56e6662449";
pub(crate) const DML_SHA256: &str = "9c9e6d822561c6c41b90e6994b3e8857cf1d66dbfb1e0c4c799c7c89b4e92da1";

/// Motor kurulu mu (DirectML olmadan da işlemcide çalışır).
pub fn installed() -> bool {
    dll().is_file()
}

/// Motor ve ekran kartı için gereken DirectML ikisi de yerinde mi?
pub fn complete() -> bool {
    installed() && dml_dll().is_file()
}

/// İndirme onayında gösterilecek boyut (bayt): motor yoksa motor + DirectML.
/// Motor varken eksik DirectML sorulmadan, ilk işte indirilir.
pub fn missing_bytes() -> u64 {
    if installed() { 0 } else { ORT_SIZE + DML_SIZE }
}

/// Motoru (yaklaşık 12 MB) ve DirectML'i (yaklaşık 9 MB) indirir. Model
/// kurulumundan önce çağrılır. DirectML inmezse yalnızca uyarılır: motor
/// işlemcide yine çalışır.
pub fn install(cancel: &AtomicBool, progress: &dyn Fn(f32)) -> Result<(), String> {
    let total = ((if installed() { 0 } else { ORT_SIZE }) + (if dml_dll().is_file() { 0 } else { DML_SIZE })).max(1) as f32;
    let first = if installed() { 0 } else { ORT_SIZE };
    if !installed() {
        install_ort(cancel, &|f| progress(f * ORT_SIZE as f32 / total))?;
    }
    if !dml_dll().is_file() {
        if let Err(e) = install_dml(cancel, &|n| progress(((first + n) as f32 / total).min(0.99))) {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(e);
            }
            carlui_core::warn!("DirectML indirilemedi, motor işlemcide çalışacak: {e}");
        }
    }
    progress(1.0);
    Ok(())
}

fn install_dml(cancel: &AtomicBool, tick: &dyn Fn(u64)) -> Result<(), String> {
    let d = dll().parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let zip = d.join("dml.zip");
    crate::net::fetch_range(DML_URL, Some(DML_FROM), &zip, DML_SIZE, DML_PART_SHA256, cancel, tick)?;
    // Parça tek başına geçerli bir arşiv değil: kayıt düz bir ada çevrilip
    // sonuna tek kayıtlık merkez dizini eklenir ki tar.exe klasör açmadan
    // motorun yanına çıkarsın. Doğrulanmadan asıl adına geçmez.
    const NEW: &str = "DirectML.dll.new";
    let b = std::fs::read(&zip).map_err(|e| e.to_string())?;
    let b = single_zip(&b, DML_ENTRY, NEW).ok_or_else(|| t!("DirectML parçası bozuk", "The DirectML piece is broken").to_string())?;
    std::fs::write(&zip, &b).map_err(|e| e.to_string())?;
    let src = d.join(NEW);
    let _ = std::fs::remove_file(&src);
    let r = crate::net::unzip(&zip, &d, Some(NEW)).and_then(|_| {
        if crate::store::sha256_file(&src)? != DML_SHA256 {
            return Err(t!("DirectML doğrulanamadı", "DirectML failed verification").into());
        }
        std::fs::rename(&src, dml_dll()).map_err(|e| e.to_string())
    });
    let _ = std::fs::remove_file(&src);
    r
}

/// Tek bir yerel kayıttan (`PK\3\4…`, adı `was`) kaydı `name` adıyla taşıyan
/// eksiksiz bir arşiv kurar (yerel başlık + veri + merkez dizini + dizin sonu).
fn single_zip(part: &[u8], was: &str, name: &str) -> Option<Vec<u8>> {
    if part.len() < 30 || part[..4] != [0x50, 0x4b, 0x03, 0x04] {
        return None;
    }
    let u16_at = |i: usize| u16::from_le_bytes([part[i], part[i + 1]]) as usize;
    let (name_len, extra_len) = (u16_at(26), u16_at(28));
    if part.get(30..30 + name_len)? != was.as_bytes() {
        return None;
    }
    let data = part.get(30 + name_len + extra_len..)?;
    let n = (name.len() as u16).to_le_bytes();
    let mut z = Vec::with_capacity(part.len() + 128);
    z.extend(&part[..26]); // imza, sürüm, bayraklar, yöntem, zaman, CRC, boyutlar
    z.extend(n);
    z.extend([0, 0]); // ek alan yok
    z.extend(name.as_bytes());
    z.extend(data);
    let cd_at = z.len() as u32;
    z.extend([0x50, 0x4b, 0x01, 0x02, 20, 0]); // imza, oluşturan sürüm
    z.extend(&part[4..26]);
    z.extend(n);
    z.extend([0u8; 12]); // ek alan, açıklama, disk, iç/dış öznitelik
    z.extend(0u32.to_le_bytes()); // yerel başlık konumu
    z.extend(name.as_bytes());
    let cd_len = z.len() as u32 - cd_at;
    z.extend([0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0, 1, 0, 1, 0]);
    z.extend(cd_len.to_le_bytes());
    z.extend(cd_at.to_le_bytes());
    z.extend([0, 0]);
    Some(z)
}

fn install_ort(cancel: &AtomicBool, progress: &dyn Fn(f32)) -> Result<(), String> {
    let d = dll().parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let pkg = d.join("ort.zip");
    crate::net::fetch(ORT_URL, &pkg, ORT_SIZE, ORT_SHA256, cancel, &|n| progress((n as f32 / ORT_SIZE as f32).min(0.99)))?;
    let x = d.join("x");
    let _ = std::fs::create_dir_all(&x);
    let ok = crate::net::unzip(&pkg, &x, Some("runtimes/win-x64/native/onnxruntime.dll"));
    let src = x.join("runtimes").join("win-x64").join("native").join("onnxruntime.dll");
    let r = if let Err(e) = ok {
        Err(e)
    } else if src.is_file() { std::fs::rename(&src, dll()).map_err(|e| e.to_string()) } else { Err(t!("ONNX Runtime açılamadı", "Couldn't extract ONNX Runtime").into()) };
    let _ = std::fs::remove_dir_all(&x);
    progress(1.0);
    r
}

static ENV: OnceLock<Result<ort::environment::Environment, String>> = OnceLock::new();

fn env() -> Result<&'static ort::environment::Environment, String> {
    ENV.get_or_init(|| {
        if !installed() {
            return Err(t!("Yapay zekâ motoru kurulu değil", "The AI engine isn't installed").into());
        }
        // Windows'un kendi DirectML'i (Win10'da 1.0) bu motora eski kalır ve
        // ekran kartı açılamaz; yanındaki yeni sürüm önce yüklenir ki motor
        // adıyla istediğinde o bulunsun.
        if dml_dll().is_file() {
            let p = windows::core::HSTRING::from(dml_dll().as_os_str());
            if let Err(e) = unsafe { windows::Win32::System::LibraryLoader::LoadLibraryW(&p) } {
                carlui_core::warn!("DirectML.dll yüklenemedi: {e}");
            }
        }
        ort::init_from(dll()).map_err(|e| e.to_string())?.with_name("CarlUI").build().map_err(|e| e.to_string())
    })
    .as_ref()
    .map_err(|e| e.clone())
}

/// Ekran kartı kullanılsın mı (ayarlardan). Varsayılan: evet.
pub fn gpu_allowed() -> bool {
    std::env::var("CARLUI_AI_CPU").is_err() && carlui_core::config::load().ai.gpu
}

fn builder(env: &ort::environment::Environment, gpu: bool, fuse: bool) -> Result<ort::session::builder::SessionBuilder, String> {
    let e = |e: ort::Error| e.to_string();
    let mut b = Session::builder(env).map_err(e)?.with_optimization_level(GraphOptimizationLevel::Level3).map_err(|e| e.to_string())?;
    if gpu {
        // DirectML bellek desenini ve paralel yürütmeyi desteklemez.
        if !fuse {
            // BiRefNet gibi büyük ağlarda DirectML birleştirmesi bellek tükenmesine yol açıyor.
            b = b.with_config_entry("ep.dml.disable_graph_fusion", "1").map_err(|e| e.to_string())?;
        }
        b = b.with_memory_pattern(false).map_err(|e| e.to_string())?.with_parallel_execution(false).map_err(|e| e.to_string())?;
        b = b.with_execution_providers([ort::ep::DirectML::default().build().error_on_failure()]).map_err(|e| e.to_string())?;
    } else {
        let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        b = b.with_intra_threads(n.saturating_sub(1).max(1)).map_err(|e| e.to_string())?;
    }
    Ok(b)
}

pub enum Src<'a> {
    Bytes(&'a [u8]),
    File(&'a std::path::Path),
}

/// Oturum açar: önce ekran kartı, olmazsa işlemci.
pub fn session(src: Src) -> Result<Session, String> {
    session_opts(src, true)
}

/// `fuse = false`: DirectML grafik birleştirmesi kapalı (büyük ağlar için).
pub fn session_opts(src: Src, fuse: bool) -> Result<Session, String> {
    let env = env()?;
    let open = |gpu: bool| -> Result<Session, String> {
        let mut b = builder(env, gpu, fuse)?;
        match &src {
            Src::Bytes(m) => b.commit_from_memory(m).map_err(|e| e.to_string()),
            Src::File(p) => b.commit_from_file(p).map_err(|e| e.to_string()),
        }
    };
    if gpu_allowed() {
        match open(true) {
            Ok(s) => return Ok(s),
            Err(e) => carlui_core::warn!("DirectML açılamadı, işlemciye geçiliyor: {e}"),
        }
    }
    open(false)
}

/// Yalnızca işlemcide oturum (ekran kartında çalıştırma bellek vb. yüzünden
/// başarısız olursa yedek olarak).
pub fn session_cpu(src: Src) -> Result<Session, String> {
    let mut b = builder(env()?, false, true)?;
    match src {
        Src::Bytes(m) => b.commit_from_memory(m).map_err(|e| e.to_string()),
        Src::File(p) => b.commit_from_file(p).map_err(|e| e.to_string()),
    }
}
