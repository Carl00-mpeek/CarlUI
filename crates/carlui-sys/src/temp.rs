//! CPU sıcaklığı. Intel'de sıcaklık çekirdeğin kendi model kayıtlarında (MSR),
//! AMD Zen'de SMN üzerinden okunan Tctl kaydında durur; ikisi de ancak
//! çekirdek sürücüsüyle okunur.
//! Burada imzalı, açık kaynak PawnIO sürücüsü kullanılır (LibreHardwareMonitor
//! ve FanControl'ün de kullandığı); eski WinRing0 gibi Windows'un engellediği
//! bir sürücü kullanılmaz.
//!
//! Okumayı yönetici olarak çalışan `carlui-sensors.exe` yapar ve sonucu
//! paylaşılan belleğe yazar; ada ve görev yöneticisi yetkisiz olarak oradan
//! okur (`read`).
//!
//! PawnIO isteğe bağlıdır. O yoksa `read` sürücü gerektirmeyen yollara düşer,
//! sırasıyla:
//! 1. `hwinfo`: HWiNFO çalışıyorsa onun paylaşılan belleği (doğru, AMD'de de).
//! 2. `acpi`: Windows'un ACPI ısı bölgesi sayacı (yaklaşık; sabit değer
//!    yazan anakartlarda kendiliğinden devre dışı kalır).
//!
//! Hiçbiri yoksa `None` döner, arayüz "—" gösterir.

use std::mem::size_of;
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Security::{Authorization::*, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES},
        System::{
            LibraryLoader::{GetProcAddress, LoadLibraryW},
            Memory::*,
            SystemInformation::GetTickCount64,
            Threading::{CreateMutexW, GetCurrentThread, ReleaseMutex, SetThreadAffinityMask, WaitForSingleObject},
        },
    },
};

mod acpi;
mod hwinfo;

pub const SHARED_NAME: PCWSTR = w!("Local\\CarlUI.Temps");
const MAGIC: u32 = 0x4341_5254;
const MAX: usize = 64;

/// Sıcaklığın nereden geldiği; arayüz doğruluğunu buna göre anlatır.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    /// CarlUI Sensors + PawnIO: çekirdeğin kendi kaydı (en doğru).
    #[default]
    Msr,
    /// HWiNFO'nun paylaşılan belleği (doğru; HWiNFO açık olmalı).
    Hwinfo,
    /// ACPI ısı bölgesi (yaklaşık; çekirdek değil, anakart/dizüstü algılayıcısı).
    Acpi,
}

#[derive(Clone, Debug, Default)]
pub struct Temps {
    pub package: f32,
    /// Fiziksel çekirdek başına (çekirdek numarası sırasıyla). ACPI'de boş.
    pub cores: Vec<f32>,
    pub source: Source,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Shared {
    magic: u32,
    count: u32,
    tick: u64,
    package: f32,
    cores: [f32; MAX],
}

/// PawnIO kurucusunun kitaplığı: `%ProgramFiles%\PawnIO\PawnIOLib.dll`
/// (Windows farklı bir sürücüye kuruluysa da doğru yer).
pub fn pawnio_dll() -> std::path::PathBuf {
    let pf = std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles")).filter(|s| !s.is_empty()).unwrap_or_else(|| r"C:\Program Files".into());
    std::path::PathBuf::from(pf).join(r"PawnIO\PawnIOLib.dll")
}

/// PawnIO kurulu mu? Kitaplık yerindeyse ya da sürücü hizmeti kayıtlıysa
/// (kurucu ile ayarlar aynı yanıtı versin diye ikisi de sayılır).
pub fn driver_installed() -> bool {
    use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ};
    if pawnio_dll().exists() {
        return true;
    }
    let mut k = HKEY::default();
    unsafe {
        let ok = RegOpenKeyExW(HKEY_LOCAL_MACHINE, w!(r"SYSTEM\CurrentControlSet\Services\PawnIO"), 0, KEY_READ, &mut k).is_ok();
        if ok {
            let _ = RegCloseKey(k);
        }
        ok
    }
}

/// İşlemci üreticisi; AMD'de aile ve model (sıcaklık kaydının yeri buna bağlı).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vendor {
    Intel,
    Amd { family: u32, model: u32 },
    Other,
}

pub fn vendor() -> Vendor {
    #[allow(unused_unsafe)]
    let (id, sig) = unsafe { (std::arch::x86_64::__cpuid(0), std::arch::x86_64::__cpuid(1).eax) };
    match (id.ebx, id.edx, id.ecx) {
        (0x756E_6547, 0x4965_6E69, 0x6C65_746E) => Vendor::Intel, // "GenuineIntel"
        (0x6874_7541, 0x6974_6E65, 0x444D_4163) => {
            // "AuthenticAMD"; aile 0xF ise genişletilmiş aile/model eklenir.
            let base = (sig >> 8) & 0xF;
            let (family, model) = if base == 0xF { (base + ((sig >> 20) & 0xFF), ((sig >> 4) & 0xF) | ((sig >> 12) & 0xF0)) } else { (base, (sig >> 4) & 0xF) };
            Vendor::Amd { family, model }
        }
        _ => Vendor::Other,
    }
}

/// Okuyucu bu işlemciyi biliyor mu? Intel (MSR) ya da AMD Zen 1–5
/// (aile 17h–1Ah, AMDFamily17 modülü).
pub fn supported() -> bool {
    match vendor() {
        Vendor::Intel => true,
        Vendor::Amd { family, .. } => (0x17..=0x1A).contains(&family),
        Vendor::Other => false,
    }
}

/// İşlemcinin adı (cpuid 8000_0002–4), ör. "AMD Ryzen 7 2700X Eight-Core Processor".
pub fn cpu_name() -> String {
    let mut b = Vec::with_capacity(48);
    for leaf in 0x8000_0002u32..=0x8000_0004 {
        #[allow(unused_unsafe)]
        let r = unsafe { std::arch::x86_64::__cpuid(leaf) };
        for v in [r.eax, r.ebx, r.ecx, r.edx] {
            b.extend_from_slice(&v.to_le_bytes());
        }
    }
    String::from_utf8_lossy(&b).trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string()
}

/// En iyi kaynaktan son ölçüm: CarlUI Sensors → HWiNFO → ACPI ısı bölgesi.
pub fn read() -> Option<Temps> {
    reader().or_else(hwinfo::read).or_else(acpi::read)
}

/// Yalnızca CarlUI Sensors'ın (PawnIO) ölçümü var mı: okuyucu çalışıyor mu?
pub fn reader_live() -> bool {
    reader().is_some()
}

/// Paylaşılan bellekten son ölçüm (5 sn'den eskiyse yok sayılır).
fn reader() -> Option<Temps> {
    unsafe {
        let h = OpenFileMappingW(FILE_MAP_READ.0, false, SHARED_NAME).ok()?;
        let v = MapViewOfFile(h, FILE_MAP_READ, 0, 0, size_of::<Shared>());
        let out = if v.Value.is_null() {
            None
        } else {
            // SAFETY: görünüm size_of::<Shared>() bayt istendi (eşleme daha küçükse
            // MapViewOfFile başarısız olur, null döner); görünüm sayfa hizalı.
            // Shared repr(C) ve yalnızca tam sayı/f32 alanlı: başka bir süreç ne
            // yazmış olursa olsun her bayt dizilimi geçerli. count aşağıda MAX'a
            // kırpılıyor, magic ve tick ayrıca denetleniyor.
            let s = *(v.Value as *const Shared);
            let _ = UnmapViewOfFile(v);
            (s.magic == MAGIC && GetTickCount64().saturating_sub(s.tick) < 5000 && s.package > 0.0)
                .then(|| Temps { package: s.package, cores: s.cores[..(s.count as usize).min(MAX)].to_vec(), source: Source::Msr })
        };
        let _ = CloseHandle(h);
        out
    }
}

/// Yönetici tarafı: ölçümü paylaşılan belleğe yazar.
pub struct Publisher {
    map: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}

impl Publisher {
    pub fn new() -> Option<Self> {
        unsafe {
            // Yetkisiz süreçler okuyabilsin: herkes okur, bütünlük etiketi düşük.
            let mut sd = PSECURITY_DESCRIPTOR::default();
            ConvertStringSecurityDescriptorToSecurityDescriptorW(w!("D:(A;;GR;;;WD)(A;;GA;;;BA)(A;;GA;;;SY)S:(ML;;NW;;;LW)"), SDDL_REVISION_1, &mut sd, None).ok()?;
            let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
            let map = CreateFileMappingW(INVALID_HANDLE_VALUE, Some(&sa), PAGE_READWRITE, 0, size_of::<Shared>() as u32, SHARED_NAME);
            let _ = LocalFree(HLOCAL(sd.0));
            let map = map.ok()?;
            let view = MapViewOfFile(map, FILE_MAP_WRITE, 0, 0, size_of::<Shared>());
            if view.Value.is_null() {
                let _ = CloseHandle(map);
                return None;
            }
            Some(Self { map, view })
        }
    }

    pub fn publish(&self, t: &Temps) {
        let mut s = Shared { magic: MAGIC, count: t.cores.len().min(MAX) as u32, tick: unsafe { GetTickCount64() }, package: t.package, cores: [0.0; MAX] };
        s.cores[..s.count as usize].copy_from_slice(&t.cores[..s.count as usize]);
        // SAFETY: view, `new` içinde size_of::<Shared>() bayt yazılabilir olarak
        // eşlendi ve null olmadığı denetlendi; Drop'a kadar eşli kalır.
        unsafe {
            std::ptr::write_volatile(self.view.Value as *mut Shared, s);
        }
    }
}

impl Drop for Publisher {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.map);
        }
    }
}

type PioOpen = unsafe extern "system" fn(*mut HANDLE) -> HRESULT;
type PioLoad = unsafe extern "system" fn(HANDLE, *const u8, usize) -> HRESULT;
type PioExec = unsafe extern "system" fn(HANDLE, PCSTR, *const u64, usize, *mut u64, usize, *mut usize) -> HRESULT;

/// PawnIO sürücüsüyle doğrudan okuyucu (yönetici gerekir). Intel'de IntelMSR
/// modülüyle çekirdek MSR'leri, AMD'de AMDFamily17 modülüyle SMN üzerinden
/// Tctl/Tdie kaydı okunur.
pub struct Msr {
    h: HANDLE,
    exec: PioExec,
    kind: Kind,
}

enum Kind {
    Intel {
        tjmax: f32,
        /// Fiziksel çekirdek başına okunacak mantıksal işlemci.
        probes: Vec<u32>,
    },
    Amd {
        /// Tctl'den Tdie'ye geçiş (bazı eski Ryzen/Threadripper'larda eksi).
        offset: f32,
        /// Başka araçlarla (LibreHardwareMonitor, FanControl…) PCI erişimini
        /// paylaşan ortak kilit; SMN okuması iki adımlı olduğundan gerekli.
        pci: HANDLE,
    },
}

// SAFETY: HANDLE'lar yalnızca çekirdek nesnesi numarası; PawnIO tanıtıcısı ve
// muteks iş parçacığına bağlı değil (muteks her okumada alınıp aynı iş
// parçacığında bırakılıyor). `exec` düz bir fonksiyon işaretçisi. Msr Sync
// değil, aynı anda iki iş parçacığından çağrılmaz.
unsafe impl Send for Msr {}

const IA32_THERM_STATUS: u64 = 0x19C;
const IA32_PACKAGE_THERM_STATUS: u64 = 0x1B1;
const MSR_TEMPERATURE_TARGET: u64 = 0x1A2;
/// AMD 17h+ SMN adresi: THM_TCON_CUR_TMP (Tctl).
const AMD_TCTL: u64 = 0x0005_9800;

/// THM_TCON_CUR_TMP'yi °C'ye çevirir (LibreHardwareMonitor Amd17Cpu ile aynı):
/// 31:21 bitleri 0,125 °C adımlı; aralık seçimi bitliyse −49 °C kaydırılmış.
pub fn amd_tctl(raw: u32) -> f32 {
    let t = (raw >> 21) as f32 * 0.125;
    if raw & 0x8_0000 != 0 || raw & 0x3_0000 == 0x3_0000 {
        t - 49.0
    } else {
        t
    }
}

/// Tctl ile gerçek kalıp sıcaklığı (Tdie) arasındaki fark; yalnızca AMD'nin
/// belgelediği eski modellerde sıfır değil.
pub fn amd_offset(name: &str) -> f32 {
    if ["1600X", "1700X", "1800X"].iter().any(|m| name.contains(m)) {
        -20.0
    } else if ["Threadripper 19", "Threadripper 29"].iter().any(|m| name.contains(m)) {
        -27.0
    } else if name.contains("2700X") {
        -10.0
    } else {
        0.0
    }
}

impl Msr {
    /// `intel`: IntelMSR.bin; `amd`: AMDFamily17.bin (yoksa AMD'de hata döner).
    /// Modüller PawnIO'nun imzalı modülleri, sürücü imzayı kendisi denetler.
    pub fn open(intel: &[u8], amd: Option<&[u8]>) -> std::result::Result<Self, String> {
        let v = vendor();
        let module = match v {
            Vendor::Intel => intel,
            Vendor::Amd { family, .. } if (0x17..=0x1A).contains(&family) => amd.ok_or_else(|| t!("AMD modülü (AMDFamily17.bin) yok; kurulumu yeniden çalıştırın", "AMD module (AMDFamily17.bin) missing; run the setup again").to_string())?,
            _ => return Err(t!("Bu işlemci desteklenmiyor", "This CPU isn't supported").into()),
        };
        unsafe {
            let lib = LoadLibraryW(&HSTRING::from(pawnio_dll().as_os_str())).map_err(|_| t!("PawnIO kurulu değil", "PawnIO is not installed").to_string())?;
            let get = |n: PCSTR| GetProcAddress(lib, n).ok_or_else(|| "PawnIOLib eksik".to_string());
            // SAFETY: imzalar PawnIOLib.h ile aynı (stdcall/"system", HRESULT
            // döner). `lib` hiç serbest bırakılmıyor, işaretçiler süreç boyunca geçerli.
            let open: PioOpen = std::mem::transmute(get(s!("pawnio_open"))?);
            let load: PioLoad = std::mem::transmute(get(s!("pawnio_load"))?);
            let exec: PioExec = std::mem::transmute(get(s!("pawnio_execute"))?);
            let mut h = HANDLE::default();
            open(&mut h).ok().map_err(|e| format!("PawnIO açılamadı: {e}"))?;
            if let Err(e) = load(h, module.as_ptr(), module.len()).ok() {
                let _ = CloseHandle(h);
                return Err(format!("PawnIO modülü yüklenemedi: {e}"));
            }
            let kind = if v == Vendor::Intel {
                let mut probes: Vec<(u32, u32)> = crate::cpu::Cpu::new().kinds().iter().enumerate().map(|(i, k)| (k.0, i as u32)).collect();
                probes.sort();
                probes.dedup_by_key(|p| p.0);
                Kind::Intel { tjmax: 100.0, probes: probes.into_iter().map(|p| p.1).collect() }
            } else {
                let pci = CreateMutexW(None, false, w!("Global\\Access_PCI")).unwrap_or_default();
                Kind::Amd { offset: amd_offset(&cpu_name()), pci }
            };
            let mut me = Self { h, exec, kind };
            if matches!(me.kind, Kind::Intel { .. }) {
                if let Some(t) = me.call("ioctl_read_msr", MSR_TEMPERATURE_TARGET).map(|v| ((v >> 16) & 0xFF) as f32).filter(|t| (60.0..=130.0).contains(t)) {
                    if let Kind::Intel { tjmax, .. } = &mut me.kind {
                        *tjmax = t;
                    }
                }
            }
            Ok(me)
        }
    }

    /// Modülde tek girdili, tek çıktılı bir işlev çağırır.
    fn call(&self, f: &str, arg: u64) -> Option<u64> {
        let name = std::ffi::CString::new(f).ok()?;
        let mut out = 0u64;
        let mut n = 0usize;
        unsafe { (self.exec)(self.h, PCSTR(name.as_ptr() as _), &arg, 1, &mut out, 1, &mut n).ok().ok().map(|_| out) }
    }

    fn on_cpu(&self, cpu: u32, msr: u64) -> Option<u64> {
        unsafe {
            let th = GetCurrentThread();
            let old = SetThreadAffinityMask(th, 1usize << cpu);
            let v = self.call("ioctl_read_msr", msr);
            if old != 0 {
                SetThreadAffinityMask(th, old);
            }
            v
        }
    }

    /// SMN kaydı, ortak PCI kilidi tutularak (kilit 0,5 sn'de alınamazsa okunmaz).
    fn smn(&self, pci: HANDLE, reg: u64) -> Option<u32> {
        if pci.is_invalid() {
            return self.call("ioctl_read_smn", reg).map(|v| v as u32);
        }
        unsafe {
            let w = WaitForSingleObject(pci, 500);
            if w != WAIT_OBJECT_0 && w != WAIT_ABANDONED {
                return None;
            }
            let v = self.call("ioctl_read_smn", reg);
            let _ = ReleaseMutex(pci);
            v.map(|v| v as u32)
        }
    }

    pub fn read(&self) -> Option<Temps> {
        match &self.kind {
            Kind::Intel { tjmax, probes } => {
                // Bit 31: okuma geçerli; 22:16 TjMax'a uzaklık.
                let decode = |v: u64| (v & (1 << 31) != 0).then_some(tjmax - ((v >> 16) & 0x7F) as f32);
                let cores: Vec<f32> = probes.iter().map(|&c| self.on_cpu(c, IA32_THERM_STATUS).and_then(decode).unwrap_or(0.0)).collect();
                let package = self.on_cpu(0, IA32_PACKAGE_THERM_STATUS).and_then(decode).unwrap_or_else(|| cores.iter().copied().fold(0.0, f32::max));
                (package > 0.0).then_some(Temps { package, cores, source: Source::Msr })
            }
            Kind::Amd { offset, pci } => {
                // Kilit kısa süre başkasındaysa bir kez daha denenir.
                let raw = self.smn(*pci, AMD_TCTL).or_else(|| self.smn(*pci, AMD_TCTL))?;
                let package = amd_tctl(raw) + offset;
                // AMD çekirdek başına sıcaklık vermiyor (yalnızca kalıp/CCD); liste boş.
                (package > 0.0 && package < 125.0).then_some(Temps { package, cores: Vec::new(), source: Source::Msr })
            }
        }
    }
}

impl Drop for Msr {
    fn drop(&mut self) {
        unsafe {
            if let Kind::Amd { pci, .. } = &self.kind {
                if !pci.is_invalid() {
                    let _ = CloseHandle(*pci);
                }
            }
            let _ = CloseHandle(self.h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amd_decode() {
        // 45,0 °C: 360 × 0,125, kaydırma yok.
        assert_eq!(amd_tctl(360 << 21), 45.0);
        // Aralık seçimi (bit 19): −49.
        assert_eq!(amd_tctl((760 << 21) | 0x8_0000), 46.0);
        // 17:16 ikisi birden: −49.
        assert_eq!(amd_tctl((760 << 21) | 0x3_0000), 46.0);
        assert_eq!(amd_tctl((760 << 21) | 0x1_0000), 95.0);
    }

    #[test]
    fn amd_offsets() {
        assert_eq!(amd_offset("AMD Ryzen 7 1700X Eight-Core Processor"), -20.0);
        assert_eq!(amd_offset("AMD Ryzen Threadripper 1950X 16-Core Processor"), -27.0);
        assert_eq!(amd_offset("AMD Ryzen 7 2700X Eight-Core Processor"), -10.0);
        assert_eq!(amd_offset("AMD Ryzen 7 5800X3D 8-Core Processor"), 0.0);
        assert_eq!(amd_offset("AMD Ryzen 7 1700 Eight-Core Processor"), 0.0);
    }

    #[test]
    fn this_cpu_has_a_name() {
        // Hangi makinede çalışırsa çalışsın boş olmamalı, sonu NUL olmamalı.
        let n = cpu_name();
        assert!(!n.is_empty() && !n.ends_with('\0'), "{n:?}");
    }
}
