//! İndirme kartındaki ayar düğmesi: bağlantı sayısı menüsü (8 / 16 / 32 / 64).
//! Seçim ayara yazılır ve arka planda inen dosyaya hemen uygulanır.

use crate::*;
use carlui_ui::glassmenu::{self, Icon, Row};

pub(crate) const CHOICES: [u32; 4] = [8, 16, 32, 64];

impl App {
    pub(crate) fn offer_gear(&mut self) {
        let now = self.cfg.download.connections;
        let mut rows = vec![Row::Header(t!("Bağlantı sayısı", "Connections").into())];
        rows.extend(CHOICES.iter().enumerate().map(|(id, &n)| Row::Item {
            id,
            text: label(n),
            icon: if n == now { Icon::Glyph('\u{E73E}', None) } else { Icon::None },
        }));
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let Some(n) = glassmenu::run_popup(self.island.hwnd, rows, None, (pt.x, pt.y)).and_then(|i| CHOICES.get(i).copied()) else { return };
        info!("indirme bağlantı sayısı: {n}");
        self.cfg.download.connections = n;
        let _ = carlui_core::config::update(move |c| c.download.connections = n);
        if let Some(o) = self.offers.front() {
            dlman::early_conns(o.job, n as usize);
        }
        self.refresh(true);
    }
}

/// "16 (önerilen)": sunucu kabul etmezse motor kendiliğinden 8'e iner.
fn label(n: u32) -> String {
    if n == 16 {
        t!("16 (önerilen)".to_string(), "16 (recommended)".to_string())
    } else {
        n.to_string()
    }
}
