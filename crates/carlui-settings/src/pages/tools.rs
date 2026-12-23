//! Araçlar sayfası: Dosyalar, ekran görüntüsü, metin genişletici, Carl Vault,
//! renk seçici ve görev yöneticisi. Araçların kısayolları Kısayollar sayfasında.

use crate::{
    input::Form,
    ui::{edit, Flow, P},
    Act, App,
};
use carlui_core::config::{ColorFormat, ExpandTrigger, ShotAction, ShotFormat};
use carlui_ui::paint::{Align, R, TEXT};

/// Aracın kısayolu ya da nereden atanacağı.
pub(super) fn key_hint(v: &str) -> String {
    if v.trim().is_empty() { t!("Kısayolu Kısayollar sayfasından atayın.", "Assign a shortcut on the Shortcuts page.").to_string() } else { t!(format!("Kısayol: {v}"), format!("Shortcut: {v}")) }
}

pub fn paint(app: &App, p: &mut P, f: &mut Flow) {
    let c = &app.cfg.tools;
    let sc = &app.cfg.shortcuts;

    f.section(p, t!("Dosyalar", "Files"));
    if carlui_core::paths::sibling_exe("carlui-files.exe").exists() {
        f.toggle_act(
            p,
            t!("Klasörleri Carl Dosyalar'da aç", "Open folders in Carl Files"),
            t!(
                "Klasörlere ve sürücülere çift tıklayınca Gezgin yerine Carl Dosyalar açılır. Yalnız bu kullanıcı için geçerlidir; kapatınca Gezgin eski hâline döner. Carl Dosyalar'daki “Gezgin'de aç” her zaman Gezgin'i açar.",
                "Double-clicking folders and drives opens Carl Files instead of Explorer. Applies to this user only; turning it off restores Explorer. “Open in Explorer” inside Carl Files always opens Explorer."
            ),
            "",
            carlui_core::folders::is_default(),
            Act::FilesDefault,
        );
        let on = carlui_core::folders::archives_default();
        let blocked = if on { carlui_core::folders::archives_blocked() } else { Vec::new() };
        let sub = if blocked.is_empty() {
            String::new()
        } else {
            let list = blocked.join(", ");
            t!(format!("{list} için Windows'ta başka bir uygulama seçili; Varsayılan uygulamalar'dan değiştirin."), format!("Another app is chosen in Windows for {list}; change it in Default apps."))
        };
        f.toggle_act(
            p,
            t!("Arşivleri Carl Dosyalar'da aç", "Open archives in Carl Files"),
            t!(
                "ZIP, RAR, 7z, TAR, GZ, BZ2 ve XZ dosyalarına çift tıklayınca Carl Dosyalar içlerini açar. Dosya simgeleri Windows'taki gibi kalır. Kapatınca önceki uygulama geri gelir.",
                "Double-clicking ZIP, RAR, 7z, TAR, GZ, BZ2 and XZ files opens them in Carl Files. File icons stay as in Windows. Turning it off restores the previous app."
            ),
            &sub,
            on,
            Act::ArchivesDefault,
        );
        f.toggle_act(
            p,
            t!("Sağ tık menüsünde sıkıştır", "Compress in the right-click menu"),
            t!(
                "Masaüstünde ve Gezgin'de dosya ya da klasöre sağ tıklayınca “Carl Dosyalar ile sıkıştır” çıkar: ZIP, 7z ve RAR. RAR için WinRAR kurulu olmalı.",
                "Right-clicking a file or folder on the desktop or in Explorer shows “Compress with Carl Files”: ZIP, 7z and RAR. RAR needs WinRAR installed."
            ),
            "",
            carlui_core::folders::compress_menu(),
            Act::CompressMenu,
        );
        f.toggle_sub(
            p,
            t!("Aç/Kaydet kutularında Carl ile seç", "Pick with Carl in Open/Save dialogs"),
            t!(
                "Herhangi bir uygulamada Aç ya da Kaydet kutusu açılınca sol altta bir düğme çıkar. Dosyayı Carl Dosyalar'da seçince kutuya yazılır ve onaylanır.",
                "When any app shows an Open or Save dialog, a button appears at its bottom left. Pick the file in Carl Files and it is filled into the dialog and confirmed."
            ),
            "",
            None,
            c.dialog_button,
            |c| c.tools.dialog_button ^= true,
        );
        f.toggle_sub(
            p,
            t!("Aç/Kaydet yerine doğrudan Carl Dosyalar", "Carl Files instead of Open/Save dialogs"),
            t!(
                "Bir uygulama Aç ya da Kaydet kutusu açınca kutu yerine doğrudan Carl Dosyalar gelir. Vazgeçerseniz kutu da kapanır; \"Windows kutusu\" ile kutuya dönebilirsiniz.",
                "When an app shows an Open or Save dialog, Carl Files opens instead. Cancelling closes the dialog too; \"Windows dialog\" brings the dialog back."
            ),
            "",
            None,
            c.dialog_direct,
            |c| c.tools.dialog_direct ^= true,
        );
    }
    f.toggle_sub(
        p,
        t!("Toplu yeniden adlandırma", "Batch rename"),
        &t!(format!("Gezgin'de dosyaları seçip kısayola basın ({}).", sc.rename), format!("Select files in Explorer and press the shortcut ({}).", sc.rename)),
        &key_hint(&sc.rename),
        None,
        c.rename_enabled,
        |c| c.tools.rename_enabled ^= true,
    );
    f.toggle_sub(p, t!("Disk analizörü", "Disk analyzer"), "", &key_hint(&sc.disk), None, c.disk_enabled, |c| c.tools.disk_enabled ^= true);
    if c.disk_enabled {
        let r = f.row(p, t!("Disk analizörünü aç", "Open the disk analyzer"), t!("Hangi klasörün ne kadar yer kapladığını gösterir.", "Shows how much space each folder takes."), 120.0);
        p.button(R::new(r.right() - 16.0 - 104.0, r.y + (r.h - 32.0) / 2.0, 104.0, 32.0), Some('\u{EDA2}'), t!("Aç", "Open"), Act::Tool("--disk"), true, false);
    }

    f.toggle_sub(
        p,
        t!("Dosya kilidi açıcı", "File unlocker"),
        &t!(format!("Gezgin'de öğeyi seçip kısayola basın ({}).", sc.unlock), format!("Select an item in Explorer and press the shortcut ({}).", sc.unlock)),
        &key_hint(&sc.unlock),
        None,
        c.unlock_enabled,
        |c| c.tools.unlock_enabled ^= true,
    );
    if c.unlock_enabled {
        let r = f.row(p, t!("Kilit açıcıyı aç", "Open the unlocker"), t!("Bir dosyayı hangi uygulamanın tuttuğunu gösterir, tek tıkla bıraktırır.", "Shows which app holds a file and makes it let go in one click."), 120.0);
        p.button(R::new(r.right() - 16.0 - 104.0, r.y + (r.h - 32.0) / 2.0, 104.0, 32.0), Some('\u{E785}'), t!("Aç", "Open"), Act::Tool("--unlock"), true, false);
    }

    f.section(p, t!("Ekran görüntüsü", "Screenshot"));
    let s = &app.cfg.shots;
    let sel = match s.action {
        ShotAction::Copy => 0,
        ShotAction::Save => 1,
        ShotAction::Both => 2,
    };
    f.choice(
        p,
        t!("Enter'a basınca", "When you press Enter"),
        t!("Özel tam ekran oyunlarda da bu yapılır. Ctrl+C kopyalar, Ctrl+S kaydeder.", "Also used in exclusive fullscreen games. Ctrl+C copies, Ctrl+S saves."),
        &[
            (t!("Kopyala", "Copy"), edit(|c| c.shots.action = ShotAction::Copy)),
            (t!("Kaydet", "Save"), edit(|c| c.shots.action = ShotAction::Save)),
            (t!("İkisi", "Both"), edit(|c| c.shots.action = ShotAction::Both)),
        ],
        sel,
        84.0,
    );
    let sel = if s.format == ShotFormat::Jpg { 1 } else { 0 };
    f.choice(
        p,
        t!("Dosya biçimi", "File format"),
        t!("JPG daha küçüktür; PNG kayıpsızdır. Panoya her zaman PNG gider.", "JPG is smaller; PNG is lossless. The clipboard always gets PNG."),
        &[("PNG", edit(|c| c.shots.format = ShotFormat::Png)), ("JPG", edit(|c| c.shots.format = ShotFormat::Jpg))],
        sel,
        72.0,
    );
    f.toggle(
        p,
        t!("Tam ekranda da alan seç (deneysel)", "Select an area in fullscreen too (experimental)"),
        t!(
            "Kapalıyken tam ekran oyunda ekranın tamamı alınır. Açıkken alan seçme ekranı oyunun üstünde açılır. Seçim ekranının görünemediği oyunlarda yine bütün ekran alınır; alanı sonra bildirimdeki \"Düzenle\" ile seçersin.",
            "When off, fullscreen games capture the whole screen. When on, the area picker opens over the game. In games where the picker cannot be shown, the whole screen is still captured; choose the area later with \"Edit\" in the notification."
        ),
        s.select_in_fullscreen,
        |c| c.shots.select_in_fullscreen ^= true,
    );
    f.toggle(
        p,
        t!("Seçince hemen kopyala", "Copy as soon as you select"),
        t!(
            "Alanı seçip bıraktığın an görüntü panoya gider; çizim araçları açılmaz. Win+X'i etkilemez.",
            "The image goes to the clipboard as soon as you release the selection; the drawing tools don't open. Doesn't affect Win+X."
        ),
        s.copy_on_select,
        |c| c.shots.copy_on_select ^= true,
    );
    f.toggle(
        p,
        t!("Win+X: ekrandaki yazıyı seç", "Win+X: select text on screen"),
        t!(
            "Ekrandaki yazılar okunur; sürükleyerek seçip Ctrl+C ile kopyala. Windows'un Win+X menüsünün yerine geçer.",
            "Text on screen is recognized; drag to select it and press Ctrl+C to copy. Replaces Windows' Win+X menu."
        ),
        s.text_select,
        |c| c.shots.text_select ^= true,
    );
    let ext = if s.format == ShotFormat::Jpg { "jpg" } else { "png" };
    let sample = format!("{}.{ext}", s.file_name("2026-11-05", "14.30.00"));
    // Örnek dosya adı ve kayıt klasörü canlı değer: kartta görünür.
    let r = f.row_sub(p, t!("Dosya adı şablonu", "File name template"), "", &t!(format!("Örnek: {sample}"), format!("Example: {sample}")), None, 120.0);
    p.button(R::new(r.right() - 16.0 - 104.0, r.y + (r.h - 32.0) / 2.0, 104.0, 32.0), Some('\u{E70F}'), t!("Değiştir", "Change"), Act::Input(9), app.input.is_none(), false);
    super::form::draw(app, p, f, Form::ShotName, &[(t!("Şablon — {tarih} ve {saat} yerine konur; boş bırakılırsa varsayılan", "Template — {date} and {time} are filled in; leave empty for the default"), t!("Ekran görüntüsü {tarih} {saat}", "Screenshot {date} {time}"))]);
    let r = f.row_sub(p, t!("Alan kaydı klasörü", "Area recording folder"), "", &app.cfg.record.folder().display().to_string(), None, 120.0);
    p.button(R::new(r.right() - 16.0 - 104.0, r.y + (r.h - 32.0) / 2.0, 104.0, 32.0), Some('\u{E838}'), t!("Aç", "Open"), Act::RecordFolder, true, false);

    expander(app, p, f);
    super::vault::paint(app, p, f);

    f.section(p, t!("Renk seçici ve görev yöneticisi", "Color picker and task manager"));
    let sel = match c.color_format {
        ColorFormat::Hex => 0,
        ColorFormat::Rgb => 1,
        ColorFormat::Hsl => 2,
    };
    // Atanmış kısayol (ya da nereden atanacağı) kartta görünür kalır.
    f.choice_sub(
        p,
        t!("Renk seçicinin kopyaladığı biçim", "Format the color picker copies"),
        "",
        &key_hint(&sc.color_picker),
        &[("HEX", edit(|c| c.tools.color_format = ColorFormat::Hex)), ("RGB", edit(|c| c.tools.color_format = ColorFormat::Rgb)), ("HSL", edit(|c| c.tools.color_format = ColorFormat::Hsl))],
        sel,
        72.0,
    );
    let sel = if app.cfg.taskmgr.history_secs >= 120 { 1 } else { 0 };
    f.choice(
        p,
        t!("Görev yöneticisi grafik geçmişi", "Task manager graph history"),
        t!("CPU, bellek, disk ve GPU grafiklerinin gösterdiği süre.", "How far back the CPU, memory, disk and GPU graphs go."),
        &[(t!("60 sn", "60 s"), edit(|c| c.taskmgr.history_secs = 60)), (t!("5 dk", "5 min"), edit(|c| c.taskmgr.history_secs = 300))],
        sel,
        80.0,
    );
}

fn expander(app: &App, p: &mut P, f: &mut Flow) {
    let c = &app.cfg.tools;
    f.section(p, t!("Metin genişletici", "Text expander"));
    f.toggle(
        p,
        t!("Kısaltmaları aç", "Expand abbreviations"),
        t!("Bir kısaltma yazınca yerine metni yazılır. {tarih}, {saat}, {pano} kullanılabilir.", "Typing an abbreviation replaces it with its text. {date}, {time}, {clipboard} can be used."),
        c.expander,
        |c| c.tools.expander ^= true,
    );
    if !c.expander {
        return;
    }
    let sel = if c.expand_on == ExpandTrigger::Delimiter { 1 } else { 0 };
    f.choice(
        p,
        t!("Ne zaman açılsın", "When to expand"),
        t!("Boşluk/Tab seçilirse kısaltma ancak ardından o tuşa basınca açılır; kelime içinde yanlışlıkla tetiklenmez.", "With Space/Tab, an abbreviation expands only when you press that key after it, so it won't fire by accident mid-word."),
        &[(t!("Hemen", "Immediately"), edit(|c| c.tools.expand_on = ExpandTrigger::Immediate)), (t!("Boşluk/Tab", "Space/Tab"), edit(|c| c.tools.expand_on = ExpandTrigger::Delimiter))],
        sel,
        96.0,
    );
    super::applist::draw(
        app,
        p,
        f,
        &c.expand_excluded,
        |c| &mut c.tools.expand_excluded,
        Form::ExpandApp,
        8,
        t!("Çalışmayacağı uygulamalar", "Apps where it's off"),
        t!("Bu uygulamalar öndeyken kısaltmalar açılmaz (ör. terminal, oyun).", "Abbreviations don't expand while these apps are in front (e.g. terminals, games)."),
        t!("exe adı, ör. cs2.exe", "exe name, e.g. cs2.exe"),
    );
    for (i, s) in c.snippets.iter().enumerate() {
        // Kısaltmanın metni kayıtlı veri: kartta görünür.
        let r = f.row_sub(p, &s.key, "", &s.text.replace('\n', " ⏎ "), None, 60.0);
        let del = R::new(r.right() - 12.0 - 32.0, r.y + (r.h - 32.0) / 2.0, 32.0, 32.0);
        if p.hover(del) {
            p.row(del, 1.0);
        }
        p.glyph('\u{E74D}', del, 13.0, TEXT, 0.75);
        p.hit(
            del,
            edit(move |c| {
                if i < c.tools.snippets.len() {
                    c.tools.snippets.remove(i);
                }
            }),
        );
    }
    f.flush(p);
    if c.snippets.is_empty() {
        p.text(t!("Henüz kısaltma yok.", "No abbreviations yet."), R::new(f.x + 4.0, f.y, f.w, 24.0), 12.5, false, TEXT, 0.5, Align::Left);
        f.y += 28.0;
    }
    let r = f.row(p, t!("Kısaltma ekle", "Add abbreviation"), t!("Aynı kısaltma yeniden eklenirse metni güncellenir.", "Adding the same abbreviation again updates its text."), 120.0);
    p.button(R::new(r.right() - 16.0 - 104.0, r.y + (r.h - 32.0) / 2.0, 104.0, 32.0), Some('\u{E710}'), t!("Ekle", "Add"), Act::Input(5), app.input.is_none(), false);
    super::form::draw(app, p, f, Form::Snippet, &[(t!("Kısaltma", "Abbreviation"), t!("ör. ;adres", "e.g. ;addr")), (t!("Metin", "Text"), t!("ör. Atatürk Cad. No 1, İstanbul — Ctrl+V çok satırlı metni de yapıştırır", "e.g. 1 Main St, Springfield — Ctrl+V also pastes multi-line text"))]);
}
