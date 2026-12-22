//! Hile koruması çalışıyor mu? Çalışırken DWM'ye dokunmak hesabın
//! yasaklanmasına yol açabilir; okunamayan hizmet çalışıyor sayılır.

use windows::{
    core::*,
    Win32::{Foundation::*, System::Services::*},
};

#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub enum Guard {
    None,
    Vanguard,
    Other(&'static str),
}

const VANGUARD: [&str; 2] = ["vgk", "vgc"];
const OTHERS: [&str; 7] = ["EasyAntiCheat", "EasyAntiCheat_EOS", "BEService", "BEDaisy", "FACEIT", "FACEITService", "ESEADriver2"];

pub fn running() -> Guard {
    unsafe {
        let Ok(m) = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) else { return Guard::Other("hizmet yöneticisi okunamadı") };
        // Başkası önce: Vanguard'ın kapanmasını beklemek yalnız o tekse anlamlı.
        let g = if let Some(n) = OTHERS.into_iter().find(|n| active(m, n)) {
            Guard::Other(n)
        } else if VANGUARD.into_iter().any(|n| active(m, n)) {
            Guard::Vanguard
        } else {
            Guard::None
        };
        let _ = CloseServiceHandle(m);
        g
    }
}

unsafe fn active(m: SC_HANDLE, name: &str) -> bool {
    let h = match OpenServiceW(m, &HSTRING::from(name), SERVICE_QUERY_STATUS) {
        Ok(h) => h,
        Err(e) => return e.code() != ERROR_SERVICE_DOES_NOT_EXIST.to_hresult(),
    };
    let mut st = SERVICE_STATUS::default();
    let on = QueryServiceStatus(h, &mut st).is_err() || st.dwCurrentState != SERVICE_STOPPED;
    let _ = CloseServiceHandle(h);
    on
}
