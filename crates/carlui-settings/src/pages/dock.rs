//! Dock: boyut, konum, gizlenme davranışı, gösterilecekler ve sağ tık menüsü.

use crate::{
    ui::{edit, Flow, P},
    App,
};
use carlui_core::config::{DockBehavior, DockPosition, TaskbarSize, STACK_PRESETS};

pub fn paint(app: &App, p: &mut P, f: &mut Flow) {
    let c = &app.cfg.dock;
    f.section(p, t!("Boyut ve konum", "Size and position"));
    let pos = match c.position {
        DockPosition::Bottom => 0,
        DockPosition::Left => 1,
        DockPosition::Right => 2,
    };
    f.choice(
        p,
        t!("Konum", "Position"),
        t!("Dock ekranın hangi kenarında dursun.", "Which screen edge the dock sits on."),
        &[
            (t!("Alt", "Bottom"), edit(|c| c.dock.position = DockPosition::Bottom)),
            (t!("Sol", "Left"), edit(|c| c.dock.position = DockPosition::Left)),
            (t!("Sağ", "Right"), edit(|c| c.dock.position = DockPosition::Right)),
        ],
        pos,
        80.0,
    );
    let style = match (c.taskbar, c.taskbar_size) {
        (false, _) => 0,
        (true, TaskbarSize::Compact) => 1,
        (true, TaskbarSize::Full) => 2,
    };
    f.choice(
        p,
        t!("Görünüm", "Style"),
        t!("Minimal: yüzen dock. Compact: ortada görev çubuğu, sağda ağ, ses, pil ve saat. Full: kenardan kenara görev çubuğu. Compact ve Full yalnızca altta.", "Minimal: floating dock. Compact: centered taskbar with network, volume, battery and clock. Full: edge-to-edge taskbar. Compact and Full are bottom only."),
        &[
            ("Minimal", edit(|c| c.dock.taskbar = false)),
            (
                "Compact",
                edit(|c| {
                    c.dock.taskbar = true;
                    c.dock.taskbar_size = TaskbarSize::Compact;
                }),
            ),
            (
                "Full",
                edit(|c| {
                    c.dock.taskbar = true;
                    c.dock.taskbar_size = TaskbarSize::Full;
                }),
            ),
        ],
        style,
        90.0,
    );
    f.slider(p, t!("Simge boyutu", "Icon size"), "", c.icon_size, 20.0, 64.0, 1.0, |v| format!("{v:.0} px"), |c, v| c.dock.icon_size = v);
    f.slider(p, t!("Kenardan uzaklık", "Distance from edge"), "", c.bottom_margin, 0.0, 60.0, 1.0, |v| format!("{v:.0} px"), |c, v| c.dock.bottom_margin = v);
    let sel = match c.behavior {
        DockBehavior::AlwaysVisible => 0,
        DockBehavior::Intellihide => 1,
        DockBehavior::AutoHide => 2,
    };
    f.choice(
        p,
        t!("Davranış", "Behavior"),
        t!("Akıllı gizle: bir pencere dock'un üstüne gelince çekilir.", "Smart hide: steps aside when a window covers the dock."),
        &[
            (t!("Her zaman", "Always"), edit(|c| c.dock.behavior = DockBehavior::AlwaysVisible)),
            (t!("Akıllı gizle", "Smart hide"), edit(|c| c.dock.behavior = DockBehavior::Intellihide)),
            (t!("Otomatik", "Auto hide"), edit(|c| c.dock.behavior = DockBehavior::AutoHide)),
        ],
        sel,
        110.0,
    );

    f.section(p, t!("Gösterilecekler", "Show on dock"));
    f.toggle(p, t!("Arama düğmesi", "Search button"), t!("Kapalıyken arama kısayolu ve Win tuşu yine çalışır.", "When off, the search shortcut and the Win key still work."), c.show_search, |c| c.dock.show_search ^= true);
    f.toggle(p, t!("Açık uygulamalar", "Running apps"), t!("Sabitlenmemiş açık uygulamalar da dock'ta görünür.", "Running apps that aren't pinned also appear on the dock."), c.show_running_apps, |c| c.dock.show_running_apps ^= true);
    f.toggle(p, t!("Geri Dönüşüm Kutusu", "Recycle Bin"), t!("Sağ tıkla boşaltılabilir; Windows onay sorar.", "Right-click to empty it; Windows asks to confirm."), c.recycle_bin, |c| c.dock.recycle_bin ^= true);

    f.toggle(
        p,
        t!("Bluetooth dock'ta", "Bluetooth on the dock"),
        t!("Compact/Full görünümde Bluetooth simgesi sağdaki durum alanında görünür. Kapalıyken ok panelinin içinde durur.", "In Compact/Full style the Bluetooth icon shows in the status area on the right. When off, it lives inside the arrow panel."),
        c.bluetooth_in_dock,
        |c| c.dock.bluetooth_in_dock ^= true,
    );

    f.toggle(
        p,
        t!("Pil sekmesi", "Battery tab"),
        t!("Saatin üstünde, dock'un arkasından çıkan küçük bir çıkıntı: tıklayınca şarjlı fare ve kulaklığın pil yüzdesi görünür. Cihaz yoksa görünmez.", "A small bump behind the dock, above the clock: click it to see the battery level of your wireless mouse and headset. Hidden when no device is found."),
        c.battery_tab,
        |c| c.dock.battery_tab ^= true,
    );
    if c.battery_tab {
        // Dock'un gördüğü cihazlar (son bilinen değerler dosyasından).
        let text = std::fs::read_to_string(carlui_core::paths::data_dir().join("battery.txt")).unwrap_or_default();
        let mut names: Vec<String> = text.lines().filter_map(|l| l.split('\t').next()).filter(|n| !n.is_empty()).map(String::from).collect();
        names.sort();
        names.dedup();
        for name in names {
            let on = !c.battery_hidden.contains(&name);
            f.toggle(p, &format!("    {name}"), t!("Pil panelinde göster.", "Show in the battery panel."), on, move |c| {
                if let Some(i) = c.dock.battery_hidden.iter().position(|n| *n == name) {
                    c.dock.battery_hidden.remove(i);
                } else {
                    c.dock.battery_hidden.push(name.clone());
                }
            });
        }
    }

    f.section(p, t!("Simgeler ve çizgiler", "Icons and lines"));
    f.toggle(p, t!("Uygulama adları", "App names"), t!("Simgenin üstüne gelince adı görünür.", "Shows the name when you hover an icon."), c.show_labels, |c| c.dock.show_labels ^= true);
    f.toggle(p, t!("Pencere önizlemeleri", "Window previews"), t!("Üstüne gelince açık pencerelerin küçük resmi.", "Thumbnails of open windows on hover."), c.show_previews, |c| c.dock.show_previews ^= true);
    f.toggle(p, t!("Bölme çizgileri", "Separators"), t!("Win logosu, uygulamalar ve klasörler arasındaki ince çizgiler.", "Thin lines between the Win logo, apps and folders."), c.separators, |c| c.dock.separators ^= true);
    f.toggle(
        p,
        t!("Çizgi göstergesi", "Line indicator"),
        t!("Açık uygulamanın altında nokta yerine çizgi: öndeyse vurgu renginde, arkadaysa sönük gri.", "A line instead of dots under running apps: accent when in front, dim gray in the background."),
        c.line_indicator,
        |c| c.dock.line_indicator ^= true,
    );

    f.section(p, t!("Klasör yığınları", "Folder stacks"));
    f.toggle(p, t!("İndirilenler yığını", "Downloads stack"), t!("Tıklayınca son indirilen dosyalar açılır.", "Click to see your latest downloads."), c.downloads_stack, |c| c.dock.downloads_stack ^= true);
    let quick_on = c.stacks.iter().any(|s| s.eq_ignore_ascii_case("quick"));
    f.toggle(
        p,
        t!("Hızlı Erişim", "Quick Access"),
        t!("Seçtiğin klasör ve uygulamalar tek simgede; sağ tıkla ekle, uygulamanın menüsünden de eklenir.", "Your chosen folders and apps in one icon; right-click to add, or from an app's menu."),
        quick_on,
        |c| {
            if c.dock.stacks.iter().any(|s| s.eq_ignore_ascii_case("quick")) {
                c.dock.stacks.retain(|s| !s.eq_ignore_ascii_case("quick"));
            } else {
                c.dock.stacks.insert(0, "quick".into());
            }
        },
    );
    let names = [t!("Masaüstü", "Desktop"), t!("Belgeler", "Documents"), t!("Resimler", "Pictures"), t!("Müzik", "Music"), t!("Videolar", "Videos")];
    for (key, name) in STACK_PRESETS.iter().zip(names) {
        let on = c.stacks.iter().any(|s| s.eq_ignore_ascii_case(key));
        let key = key.to_string();
        f.toggle(p, name, t!("Tıklayınca klasördeki en yeni dosyalar açılır.", "Click to see the newest files in the folder."), on, move |c| {
            if c.dock.stacks.iter().any(|s| s.eq_ignore_ascii_case(&key)) {
                c.dock.stacks.retain(|s| !s.eq_ignore_ascii_case(&key));
            } else {
                c.dock.stacks.push(key.clone());
            }
        });
    }

    f.section(p, t!("Sağ tık menüsü", "Right-click menu"));
    let accent = c.menu_accent.trim().to_lowercase();
    let custom = accent.trim_start_matches('#').len() == 6;
    let sel = match accent.as_str() {
        "off" | "kapalı" | "kapali" | "none" => 1,
        _ if custom => 2,
        _ => 0,
    };
    let mut items = vec![(t!("Vurgu rengi", "Accent"), edit(|c| c.dock.menu_accent = "system".into())), (t!("Renksiz", "No color"), edit(|c| c.dock.menu_accent = "off".into()))];
    if custom {
        let v = c.menu_accent.clone();
        items.push((t!("Özel", "Custom"), edit(move |c| c.dock.menu_accent = v.clone())));
    }
    f.choice(p, t!("Başlık rengi", "Header color"), t!("Menüdeki kategori başlıkları.", "Category headers in the menu."), &items, sel, 110.0);
    f.toggle(p, t!("Uygulama listeleri", "App lists"), t!("\"Sık ziyaret edilenler\", \"Son oynanan\" gibi listeler de görünür.", "Also shows lists like \"Frequent\" or \"Recently played\"."), c.menu_lists, |c| c.dock.menu_lists ^= true);

    f.section_info(
        p,
        t!("Çalışma alanları", "Workspaces"),
        t!("\"İş\", \"Oyun\" gibi gruplar: dock yalnızca seçili grubun uygulamalarını gösterir.", "Groups like \"Work\" and \"Games\": the dock shows only the chosen group's apps."),
    );
    f.toggle(
        p,
        t!("Çalışma alanlarını kullan", "Use workspaces"),
        t!(
            "Dock'un boş yerine sağ tıkla grup seç; bir uygulamaya sağ tıklayıp \"İş grubuna ekle\" de. Açık uygulamalar her grupta görünür.",
            "Right-click an empty spot on the dock to pick a group; right-click an app and choose \"Add to Work\". Running apps show in every group."
        ),
        c.workspaces,
        |c| c.dock.workspaces ^= true,
    );
    if c.workspaces && !c.groups.is_empty() {
        let mut items: Vec<(&str, crate::Act)> = vec![(t!("Tümü", "All"), edit(|c| c.dock.active_group.clear()))];
        for g in &c.groups {
            let name = g.name.clone();
            items.push((g.name.as_str(), edit(move |c| c.dock.active_group = name.clone())));
        }
        let sel = c.groups.iter().position(|g| g.name == c.active_group).map(|i| i + 1).unwrap_or(0);
        f.choice(p, t!("Etkin grup", "Active group"), "", &items, sel, 80.0);
    }

    f.section(p, t!("Ek dock'lar", "More docks"));
    f.toggle(p, t!("Diğer ekranlarda da dock", "Dock on other screens"), t!("Her ekranda o ekrandaki pencereleri gösteren ayrı bir dock.", "A separate dock on each screen with that screen's windows."), c.other_screens, |c| c.dock.other_screens ^= true);
    f.toggle(p, t!("Çark dock", "Radial dock"), t!("Kısayola basınca imlecin çevresinde uygulama halkası açılır; tuş Kısayollar sayfasından değişir.", "Press the shortcut for a ring of apps around the cursor; change the key on the Shortcuts page."), c.radial, |c| c.dock.radial ^= true);

    super::dock_live::paint(app, p, f);
}
