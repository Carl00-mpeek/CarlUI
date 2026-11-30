//! Yapay zekâ ile arka plan silme: etkin katman arka planda bir iş
//! parçacığında işlenir (gerekirse önce ONNX çalışma zamanı ve model iner),
//! sonuç hazır olunca pencereye haber verilir ve katmana uygulanır.

use carlui_ai::{
    catalog::{self, Feature, Model},
    rmbg::Remover,
    runtime, store, Image,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::PostMessageW,
};

/// Ayarlar → Yapay zekâ → "Arka plan silme"de seçili model. O kurulu değilse
/// ama ayarlardan başka bir arka plan modeli indirildiyse o kullanılır; hiçbiri
/// yoksa seçili model indirilir (ve ayarlarda da indirilmiş görünür).
pub fn model() -> &'static Model {
    let chosen = catalog::chosen(&carlui_core::config::load().ai, Feature::Background);
    if store::installed(chosen) {
        return chosen;
    }
    catalog::of(Feature::Background).find(|m| store::installed(m)).unwrap_or(chosen)
}

/// İndirilmesi gereken bayt (0 = hazır).
pub fn missing_bytes(m: &Model) -> u64 {
    runtime::missing_bytes() + store::missing(m)
}

pub fn ready(m: &Model) -> bool {
    runtime::complete() && store::installed(m)
}

pub fn mb(n: u64) -> String {
    if n >= 1_000_000_000 {
        format!("{:.1} GB", n as f64 / 1e9)
    } else {
        format!("{} MB", (n as f64 / 1e6).ceil() as u64)
    }
}

#[derive(Default)]
pub struct State {
    /// Kısa durum: "Model indiriliyor", "Arka plan siliniyor"...
    pub stage: String,
    pub frac: f32,
    pub result: Option<Result<Vec<u8>, String>>,
}

pub struct Job {
    pub layer: u64,
    /// İş başladığında katmanın sürümü: bu arada katman değiştiyse sonuç yine
    /// uygulanır ama geri alınabilir bir adım olarak.
    pub w: u32,
    pub h: u32,
    pub cancel: Arc<AtomicBool>,
    pub state: Arc<Mutex<State>>,
}

impl Job {
    pub fn start(hwnd: HWND, layer: u64, w: u32, h: u32, px: Arc<Vec<u8>>) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(State::default()));
        let (c, s) = (cancel.clone(), state.clone());
        let hw = hwnd.0 as isize;
        std::thread::spawn(move || {
            let wake = || unsafe {
                let _ = PostMessageW(HWND(hw as _), carlui_ui::view::WM_APP_TICK, WPARAM(0), LPARAM(0));
            };
            let set = |stage: &str, f: f32| {
                if let Ok(mut g) = s.lock() {
                    g.stage = stage.to_string();
                    g.frac = f;
                }
                wake();
            };
            let r = run(&c, &set, w, h, &px);
            if let Ok(mut g) = s.lock() {
                g.result = Some(r);
            }
            wake();
        });
        Self { layer, w, h, cancel, state }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn run(cancel: &AtomicBool, set: &dyn Fn(&str, f32), w: u32, h: u32, px: &[u8]) -> Result<Vec<u8>, String> {
    let m = model();
    if !runtime::complete() {
        let st = t!("Yapay zekâ altyapısı indiriliyor", "Downloading the AI runtime");
        set(st, 0.0);
        runtime::install(cancel, &|f| set(st, f))?;
    }
    if !store::installed(m) {
        let st = t!("Model indiriliyor", "Downloading the model");
        set(st, 0.0);
        store::install(m, cancel, &|f| set(st, f))?;
    }
    let onnx = store::find(&store::dir(m), "model.onnx").ok_or_else(|| t!("Model dosyası bulunamadı", "Model file not found").to_string())?;
    let st = t!("Arka plan siliniyor", "Removing the background");
    set(st, 0.0);
    let mut r = Remover::open(&onnx)?;
    let out = r.remove(&Image { w, h, bgra: px.to_vec() }, cancel, &|f| set(st, f))?;
    if out.w != w || out.h != h {
        return Err(t!("Beklenmeyen sonuç boyutu", "Unexpected result size").into());
    }
    Ok(out.bgra)
}
