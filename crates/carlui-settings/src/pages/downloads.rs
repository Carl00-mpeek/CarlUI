//! İndirmeler: indirme yöneticisi (bağlantı, önceden indirme, klasörler),
//! adadaki indirme göstergesi ve tarayıcı eklentisi.

use crate::{
    ui::{edit, Flow, P},
    App,
};

pub fn paint(app: &App, p: &mut P, f: &mut Flow) {
    let cfg = &app.cfg;
    f.section(p, t!("İndirme yöneticisi", "Download manager"));
    f.toggle(
        p,
        t!("Bağlantıdan indir", "Download from a link"),
        t!("Aramaya dosya bağlantısı yapıştırınca ya da \"indir <adres>\" yazınca dosya iner; yüzde ve hız adada görünür. Tarayıcı indirmeleri için aşağıdaki eklentiye bakın.", "Paste a file link into the search or type \"download <address>\" to download it; progress and speed show on the island. For browser downloads, see the extension below."),
        cfg.launcher.download_manager,
        |c| c.launcher.download_manager ^= true,
    );
    let conns = [8, 16, 32, 64].iter().position(|&n| n == cfg.download.connections).unwrap_or(1);
    f.choice(
        p,
        t!("Bağlantı sayısı", "Connections"),
        t!("Dosya bu kadar parçada iner. 16 önerilir; sunucu kabul etmezse kendiliğinden 8'e iner.", "The file downloads in this many parts. 16 is recommended; drops to 8 by itself if the server refuses."),
        &[
            ("8", edit(|c| c.download.connections = 8)),
            ("16", edit(|c| c.download.connections = 16)),
            ("32", edit(|c| c.download.connections = 32)),
            ("64", edit(|c| c.download.connections = 64)),
        ],
        conns,
        56.0,
    );
    super::downloads_folder::paint(app, p, f);
    f.toggle(p, t!("Önceden indir", "Start early"), t!("Kart açılır açılmaz arka planda inmeye başlar.", "Starts downloading in the background as soon as the card opens."), cfg.download.early, |c| c.download.early ^= true);
    f.toggle(p, t!("Türe göre klasörle", "Sort by type"), t!("Video, Müzik, Belgeler… klasörlerine ayırır.", "Sorts into Video, Music, Documents… folders."), cfg.download.sort, |c| c.download.sort ^= true);
    f.toggle(p, t!("Bitince pencere aç", "Window when done"), t!("Aç / Klasörü aç düğmeleri olan küçük pencere.", "Small window with Open / Show in folder."), cfg.download.done_window, |c| c.download.done_window ^= true);

    f.section(p, t!("İndirme göstergesi", "Download indicator"));
    f.toggle(p, t!("Dosya adı", "File name"), "", cfg.download.name, |c| c.download.name ^= true);
    f.toggle(p, t!("Yüzde", "Percentage"), "", cfg.download.percent, |c| c.download.percent ^= true);
    f.toggle(p, t!("İnen / toplam boyut", "Downloaded / total size"), "", cfg.download.size, |c| c.download.size ^= true);
    f.toggle(p, t!("Hız", "Speed"), "", cfg.download.speed, |c| c.download.speed ^= true);
    f.toggle(p, t!("Kalan süre", "Time left"), "", cfg.download.eta, |c| c.download.eta ^= true);
    f.toggle(
        p,
        t!("Diğer programların indirmeleri", "Downloads from other apps"),
        t!("Steam, Epic, torrent… İnternet ve disk kullanımından tahmin edilir; dosya adı ve yüzde görünmez.", "Steam, Epic, torrents… Estimated from network and disk use; no file name or percentage."),
        cfg.download.others,
        |c| c.download.others ^= true,
    );
    super::extension::paint(p, f);
}
