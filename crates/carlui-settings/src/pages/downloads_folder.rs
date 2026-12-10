//! "İndirme klasörü" satırı: geçerli yol, klasör seçici ve varsayılana
//! (Windows'un İndirilenler klasörü) dönüş.

use crate::{
    ui::{edit, Flow, P},
    App,
};
use carlui_ui::paint::R;

const BTN: f32 = 104.0;

pub fn paint(app: &App, p: &mut P, f: &mut Flow) {
    let d = &app.cfg.download;
    let custom = !d.folder.trim().is_empty();
    let path = d.base().map(|b| b.display().to_string()).unwrap_or_else(|| t!("İndirilenler", "Downloads").into());
    let r = f.row_sub(
        p,
        t!("İndirme klasörü", "Download folder"),
        t!(
            "Yeni indirmeler buraya iner; başlamış olanlar yerinde kalır. Klasöre ulaşılamazsa (ör. sürücü çıkarılmışsa) İndirilenler kullanılır.",
            "New downloads go here; ones already started stay where they are. If the folder can't be reached (e.g. the drive was removed), Downloads is used."
        ),
        &path,
        None,
        if custom { 2.0 * BTN + 24.0 } else { BTN + 16.0 },
    );
    let mut b = R::new(r.right() - 16.0 - BTN, r.y + (r.h - 32.0) / 2.0, BTN, 32.0);
    let pick = edit(|c| {
        let start = c.download.base();
        if let Some(dir) = super::folder_pick::pick(t!("İndirme klasörünü seç", "Choose the download folder"), start.as_deref()) {
            c.download.folder = dir.display().to_string();
        }
    });
    p.button(b, Some('\u{E838}'), t!("Seç", "Choose"), pick, true, false);
    if custom {
        b.x -= BTN + 8.0;
        p.button(b, Some('\u{E7A7}'), t!("Varsayılan", "Default"), edit(|c| c.download.folder.clear()), true, false);
    }
}
