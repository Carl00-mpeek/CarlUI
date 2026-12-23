//! Ada ve bildirimler: adanın yeri ve görünümü, saat, medya, sistem göstergesi,
//! bildirimler, uyarılar.

use crate::{
    ui::{edit, Flow, P},
    App,
};
use crate::input::Form;
use carlui_core::config::{ClockMode, DateFormat, HourFormat, IslandStyle, NotifySound};
use carlui_ui::paint::R;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CMONITORS};

pub fn paint(app: &App, p: &mut P, f: &mut Flow) {
    let cfg = &app.cfg;
    f.section(p, t!("Ada", "Island"));
    let sel = match cfg.island.style {
        IslandStyle::Pill => 0,
        IslandStyle::Notch => 1,
        IslandStyle::Card => 2,
    };
    f.choice(
        p,
        t!("Görünüm", "Style"),
        t!("Hap: üstte yüzen yuvarlak ada. Çentik: ekranın üst kenarına yapışık, alt köşeleri yuvarlak. Kart: yüzen, köşeleri az yuvarlak.", "Pill: a rounded island floating at the top. Notch: attached to the top edge with rounded bottom corners. Card: floating with slightly rounded corners."),
        &[
            (t!("Hap", "Pill"), edit(|c| c.island.style = IslandStyle::Pill)),
            (t!("Çentik", "Notch"), edit(|c| c.island.style = IslandStyle::Notch)),
            (t!("Kart", "Card"), edit(|c| c.island.style = IslandStyle::Card)),
        ],
        sel,
        90.0,
    );
    let n = unsafe { GetSystemMetrics(SM_CMONITORS) }.clamp(1, 4) as u32;
    if n > 1 {
        let names: Vec<String> = (0..n).map(|i| if i == 0 { t!("Ana", "Main").to_string() } else { format!("{}.", i + 1) }).collect();
        let items: Vec<(&str, crate::Act)> = names.iter().enumerate().map(|(i, s)| (s.as_str(), edit(move |c| c.general.top_monitor = i as u32))).collect();
        f.choice(p, t!("Adanın monitörü", "Island monitor"), t!("Üstteki ada ve bildirimler bu monitörde görünür.", "The top island and notifications appear on this monitor."), &items, cfg.general.top_monitor.min(n - 1) as usize, 70.0);
    }
    f.slider(p, t!("Üst kenardan uzaklık", "Distance from top edge"), "", cfg.island.top_margin, 0.0, 40.0, 1.0, |v| format!("{v:.0} px"), |c, v| c.island.top_margin = v);
    f.slider(p, t!("Açılma gecikmesi", "Open delay"), t!("Fare adanın üstünde bu kadar kalınca genişler.", "Expands after the mouse rests on the island this long."), cfg.stats.hover_ms as f32, 100.0, 1500.0, 50.0, |v| format!("{v:.0} ms"), |c, v| c.stats.hover_ms = v as u32);
    f.toggle(p, t!("Tam ekran pencerede yukarı saklan", "Hide over maximized windows"), t!("Fare üst kenara gelince geri çıkar.", "Comes back when the mouse reaches the top edge."), cfg.island.hide_over_maximized, |c| c.island.hide_over_maximized ^= true);
    let scene_sel = match (cfg.notify.notif_scene, cfg.notify.scene_always) {
        (false, _) => 0,
        (true, false) => 1,
        (true, true) => 2,
    };
    f.choice(
        p,
        t!("Adada sahne efekti", "Scene effect on the island"),
        t!("Dock'ta seçili sahne (yağmur, kar, gece, bulut) adada da görünür. Her zaman: saatin ve medya çubuğunun arkasında da; tam ekranda durur.", "The scene chosen for the dock (rain, snow, night, clouds) also shows on the island. Always: behind the clock and media bar too; stops in full screen."),
        &[
            (t!("Kapalı", "Off"), edit(|c| c.notify.notif_scene = false)),
            (t!("Bildirimde", "Notifications"), edit(|c| {
                c.notify.notif_scene = true;
                c.notify.scene_always = false;
            })),
            (t!("Her zaman", "Always"), edit(|c| {
                c.notify.notif_scene = true;
                c.notify.scene_always = true;
            })),
        ],
        scene_sel,
        96.0,
    );

    f.section(p, t!("Saat ve tarih", "Clock and date"));
    let sel = match cfg.clock.mode {
        ClockMode::Always => 0,
        ClockMode::WhenAppActive => 1,
        ClockMode::Never => 2,
    };
    f.choice(
        p,
        t!("Saat", "Clock"),
        t!("Gizli: ada yalnızca bildirim ya da medya varken görünür.", "Hidden: the island only appears for notifications or media."),
        &[
            (t!("Her zaman", "Always"), edit(|c| c.clock.mode = ClockMode::Always)),
            (t!("Uygulamada", "In apps"), edit(|c| c.clock.mode = ClockMode::WhenAppActive)),
            (t!("Gizli", "Hidden"), edit(|c| c.clock.mode = ClockMode::Never)),
        ],
        sel,
        104.0,
    );
    let sel = match cfg.clock.hour {
        HourFormat::H24 => 0,
        HourFormat::H12 => 1,
        HourFormat::H12Plain => 2,
    };
    f.choice(
        p,
        t!("Saat biçimi", "Time format"),
        t!("24 saat: 15:47. 12 saat: 3:47 PM. ÖÖ/ÖS'siz: 3:47.", "24-hour: 15:47. 12-hour: 3:47 PM. No AM/PM: 3:47."),
        &[
            (t!("24 saat", "24-hour"), edit(|c| c.clock.hour = HourFormat::H24)),
            (t!("12 saat", "12-hour"), edit(|c| c.clock.hour = HourFormat::H12)),
            (t!("ÖÖ/ÖS'siz", "No AM/PM"), edit(|c| c.clock.hour = HourFormat::H12Plain)),
        ],
        sel,
        104.0,
    );
    const FORMATS: [DateFormat; 6] = [DateFormat::Long, DateFormat::Full, DateFormat::Short, DateFormat::Numeric, DateFormat::Iso, DateFormat::Hidden];
    let names = [t!("Uzun", "Long"), t!("Tam", "Full"), t!("Kısa", "Short"), t!("Sayı", "Numeric"), "ISO", t!("Gizli", "Hidden")];
    let pos = |d: DateFormat| FORMATS.iter().position(|x| *x == d).unwrap_or(0);
    let items: Vec<_> = FORMATS.iter().zip(names).map(|(d, n)| (n, { let d = *d; edit(move |c| c.clock.date = d) })).collect();
    f.choice(
        p,
        t!("Tarih", "Date"),
        t!("Saate tıklayınca görünen tarih. Uzun: 9 Kasım Pazartesi. Tam: 9 Kasım 2026 Pazartesi. Kısa: Pzt 09.11. Sayı: 09.11.2026. ISO: 2026-11-09.", "The date shown when you click the clock. Long: Monday, November 9. Full: Monday, November 9, 2026. Short: Mon 11/09. Numeric: 11/09/2026. ISO: 2026-11-09."),
        &items,
        pos(cfg.clock.date),
        66.0,
    );
    let items: Vec<_> = FORMATS.iter().zip(names).map(|(d, n)| (n, { let d = *d; edit(move |c| c.clock.hub_date = d) })).collect();
    f.choice(
        p,
        t!("Açılan kısımda tarih", "Date in the hub"),
        t!("Fare adanın üstüne gelince açılan kısımdaki tarih.", "The date in the panel that opens when you hover the island."),
        &items,
        pos(cfg.clock.hub_date),
        66.0,
    );

    f.section(p, t!("Medya ve ses", "Media and volume"));
    f.toggle(p, t!("Medya çubuğu", "Media bar"), t!("Çalan şarkı ve oynatma düğmeleri.", "Now playing and playback buttons."), cfg.notify.media_bar, |c| c.notify.media_bar ^= true);
    f.toggle(p, t!("Ses göstergesi", "Volume indicator"), t!("Ses değişince adada görünür, şarkı çalıyorsa düğmeleriyle birlikte. Windows'un kendi ses ekranı gizlenir.", "Shows on the island when the volume changes, with media buttons if a song is playing. Windows' own volume display is hidden."), cfg.notify.volume_osd, |c| c.notify.volume_osd ^= true);
    f.toggle(p, t!("Kapak rengini al", "Match cover color"), t!("Şarkı/video çalarken ada kapağın rengine bürünür.", "While music or video plays, the island takes the cover art's color."), cfg.island.media_tint, |c| c.island.media_tint ^= true);
    f.toggle(
        p,
        t!("Şarkı sözleri", "Lyrics"),
        t!(
            "Spotify ve Soloist çalarken medya panelinde sözler şarkıyla birlikte akar. Sözler LRCLIB'den gelir; istekte yalnızca şarkı adı, sanatçı ve süre gider.",
            "While Spotify or Soloist plays, lyrics scroll along with the song in the media panel. Lyrics come from LRCLIB; only the title, artist and length are sent."
        ),
        cfg.island.lyrics,
        |c| c.island.lyrics ^= true,
    );
    if cfg.island.lyrics {
        f.toggle(p, t!("Kapalı adada söz satırı", "Lyric line on the island"), t!("Söz varken adada saatin yerine o anki satır görünür.", "While lyrics exist, the island shows the current line in place of the clock."), cfg.island.lyric_line, |c| c.island.lyric_line ^= true);
    }
    f.toggle(
        p,
        t!("Kapak rengini her yerde kullan", "Cover color everywhere"),
        t!("Çalan uygulamanın dock'taki noktası ve tepsideki ses çubukları da kapağın rengini alır.", "The playing app's dot on the dock and the tray's volume bars also take the cover color."),
        cfg.island.tint_everywhere,
        |c| c.island.tint_everywhere ^= true,
    );
    f.toggle(
        p,
        t!("Medya kısayolları", "Media shortcuts"),
        t!("Ctrl+Alt+→/←: sonraki/önceki, Ctrl+Alt+↓: oynat/duraklat, Ctrl+Alt+↑: karıştır. Oyundayken çalışmaz.", "Ctrl+Alt+→/←: next/previous, Ctrl+Alt+↓: play/pause, Ctrl+Alt+↑: shuffle. Off while gaming."),
        cfg.island.media_keys,
        |c| c.island.media_keys ^= true,
    );

    f.section(p, t!("Sistem göstergesi", "System stats"));
    f.toggle(p, t!("CPU sıcaklığı", "CPU temperature"), "", cfg.stats.cpu_temp, |c| c.stats.cpu_temp ^= true);
    super::sensors::paint(app, p, f);
    f.toggle(p, t!("GPU sıcaklığı", "GPU temperature"), "", cfg.stats.gpu_temp, |c| c.stats.gpu_temp ^= true);
    f.toggle(p, t!("RAM kullanımı", "RAM usage"), "", cfg.stats.ram, |c| c.stats.ram ^= true);
    f.toggle(
        p,
        t!("Mikrofon ve kamera kullanımı", "Microphone and camera use"),
        t!("Mikrofonu ya da kamerayı kullanan uygulama açılan kısımda görünür.", "The app using the microphone or camera shows in the panel that opens."),
        cfg.stats.privacy,
        |c| c.stats.privacy ^= true,
    );

    f.section(p, t!("Bildirimler", "Notifications"));
    f.toggle(p, t!("Bildirimleri adada göster", "Show notifications on the island"), "", cfg.notify.enabled, |c| c.notify.enabled ^= true);
    f.slider(p, t!("Ekranda kalma süresi", "Time on screen"), "", cfg.notify.duration_ms as f32, 1000.0, 10000.0, 250.0, |v| t!(format!("{:.1} sn", v / 1000.0).replace('.', ","), format!("{:.1} s", v / 1000.0)), |c, v| c.notify.duration_ms = v as u32);
    f.toggle(p, t!("Tam ekran pencerede de göster", "Also show over maximized windows"), "", cfg.notify.over_maximized, |c| c.notify.over_maximized ^= true);
    f.toggle(p, t!("Windows bildirim balonlarını gizle", "Hide Windows notification banners"), t!("Bildirimler yalnızca adada görünür; Bildirim Merkezi'ne yine düşer.", "Notifications only show on the island; they still reach the Notification Center."), cfg.notify.hide_windows_banners, |c| c.notify.hide_windows_banners ^= true);
    let sel = match cfg.notify.sound {
        NotifySound::Windows => 0,
        NotifySound::Silent => 1,
        NotifySound::File => 2,
    };
    f.choice(
        p,
        t!("Bildirim sesi", "Notification sound"),
        t!("Sessiz ve Dosya, Windows'un bildirim seslerini kapatır; ada kapanınca geri açılır.", "Silent and File turn off Windows notification sounds; they come back when the island closes."),
        &[
            ("Windows", edit(|c| c.notify.sound = NotifySound::Windows)),
            (t!("Sessiz", "Silent"), edit(|c| c.notify.sound = NotifySound::Silent)),
            (t!("Dosya", "File"), edit(|c| c.notify.sound = NotifySound::File)),
        ],
        sel,
        84.0,
    );
    if cfg.notify.sound == NotifySound::File {
        let name = std::path::Path::new(&cfg.notify.sound_file).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let desc = if name.is_empty() { t!("Dosya seçilmedi; Windows'un bildirim sesi çalar.", "No file chosen; the Windows notification sound plays.").to_string() } else { name };
        // Seçili dosya (ya da seçilmediği) durum bilgisi: kartta görünür.
        let r = f.row_sub(p, t!("Ses dosyası (.wav)", "Sound file (.wav)"), "", &desc, None, 120.0);
        p.button(
            R::new(r.right() - 16.0 - 104.0, r.y + (r.h - 32.0) / 2.0, 104.0, 32.0),
            Some('\u{E8E5}'),
            t!("Seç", "Choose"),
            edit(|c| {
                if let Some(path) = super::backup::pick_wav() {
                    c.notify.sound_file = path;
                }
            }),
            true,
            false,
        );
    }
    super::applist::draw(
        app,
        p,
        f,
        &cfg.notify.blocked_apps,
        |c| &mut c.notify.blocked_apps,
        Form::NotifyApp,
        6,
        t!("Engellenen uygulamalar", "Blocked apps"),
        t!("Bu uygulamaların bildirimleri adada görünmez (bildirimdeki uygulama adı).", "Notifications from these apps don't show on the island (the app name shown in the notification)."),
        t!("ör. Discord", "e.g. Discord"),
    );

    // Sınır aşılınca adada bildirim (bkz. carlui-island/src/alerts.rs).
    f.section(p, t!("Uyarılar", "Alerts"));
    let a = &cfg.alerts;
    let deg = |v: f32| format!("{v:.0} °C");
    // Gereksinim (CarlUI Sensors) kartta görünür kalır.
    f.toggle_sub(p, t!("CPU ısınınca", "When the CPU gets hot"), "", t!("CPU sıcaklığı CarlUI Sensors, HWiNFO ya da ACPI ısı bölgesinden okunur; okunamazsa uyarı gelmez.", "CPU temperature comes from CarlUI Sensors, HWiNFO or the ACPI thermal zone; no alert if none is available."), None, a.cpu, |c| c.alerts.cpu ^= true);
    if a.cpu {
        f.slider(p, t!("CPU sınırı", "CPU limit"), "", a.cpu_temp as f32, 60.0, 105.0, 1.0, deg, |c, v| c.alerts.cpu_temp = v as u32);
    }
    f.toggle(p, t!("GPU ısınınca", "When the GPU gets hot"), "", a.gpu, |c| c.alerts.gpu ^= true);
    if a.gpu {
        f.slider(p, t!("GPU sınırı", "GPU limit"), "", a.gpu_temp as f32, 60.0, 100.0, 1.0, deg, |c, v| c.alerts.gpu_temp = v as u32);
    }
    f.toggle(p, t!("SSD / disk ısınınca", "When an SSD or disk gets hot"), "", a.disk, |c| c.alerts.disk ^= true);
    if a.disk {
        f.slider(p, t!("Disk sınırı", "Disk limit"), "", a.disk_temp as f32, 40.0, 90.0, 1.0, deg, |c, v| c.alerts.disk_temp = v as u32);
    }
    f.toggle(p, t!("Disk dolmak üzereyken", "When a drive is almost full"), t!("C:, D: … sürücülerinden biri bu kadar boş alana inince.", "When any drive (C:, D: …) drops to this much free space."), a.space, |c| c.alerts.space ^= true);
    if a.space {
        f.slider(p, t!("Boş alan sınırı", "Free space limit"), "", a.space_pct as f32, 1.0, 30.0, 1.0, carlui_core::lang::pct, |c, v| c.alerts.space_pct = v as u32);
    }
}
