//! Ağ: fiziksel bağdaştırıcıların (Wi-Fi, Ethernet) toplam alınan baytı.
//! Sanal bağdaştırıcılar (Hyper-V, VPN tüneli, geri döngü) sayılmaz; yoksa
//! aynı trafik iki kez sayılırdı.

use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;

/// Açılıştan beri alınan toplam bayt (yalnızca farkı anlamlıdır).
pub fn rx_total() -> u64 {
    unsafe {
        let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut t).is_err() || t.is_null() {
            return 0;
        }
        let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
        // HardwareInterface, bit alanının ilk bitidir.
        let sum = rows.iter().filter(|r| r.OperStatus == IfOperStatusUp && r.InterfaceAndOperStatusFlags._bitfield & 1 != 0).map(|r| r.InOctets).sum();
        FreeMibTable(t as _);
        sum
    }
}

/// Fiziksel bağdaştırıcıların toplamı ve en çok trafik geçen bağdaştırıcının
/// adı (görev yöneticisinin "Ağ" görünümü için).
#[derive(Clone, Debug, Default)]
pub struct Link {
    /// Bağdaştırıcının Windows'taki adı ("Ethernet", "Wi-Fi").
    pub name: String,
    /// Donanım açıklaması ("Realtek PCIe GbE Family Controller").
    pub desc: String,
    pub wifi: bool,
    pub rx: u64,
    pub tx: u64,
    /// Bağlantı hızı (bit/sn), bilinmiyorsa 0.
    pub link_bps: u64,
    /// Bağlı fiziksel bağdaştırıcı var mı.
    pub up: bool,
}

pub fn link() -> Link {
    unsafe {
        let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut t).is_err() || t.is_null() {
            return Link::default();
        }
        let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
        let mut out = Link::default();
        let mut best = 0u64;
        for r in rows.iter().filter(|r| r.OperStatus == IfOperStatusUp && r.InterfaceAndOperStatusFlags._bitfield & 1 != 0) {
            out.rx += r.InOctets;
            out.tx += r.OutOctets;
            let traffic = r.InOctets + r.OutOctets;
            if !out.up || traffic > best {
                best = traffic;
                out.up = true;
                out.name = wide(&r.Alias);
                out.desc = wide(&r.Description);
                // IF_TYPE_IEEE80211 = 71.
                out.wifi = r.Type == 71;
                out.link_bps = r.ReceiveLinkSpeed.min(r.TransmitLinkSpeed);
            }
        }
        FreeMibTable(t as _);
        out
    }
}

fn wide(s: &[u16]) -> String {
    let n = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..n])
}
