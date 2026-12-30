

<p align="center">
  <a href="README.md"><img src="https://img.shields.io/badge/English-1f2128?style=for-the-badge" alt="English"></a>
  <a href="README.tr.md"><img src="https://img.shields.io/badge/T%C3%BCrk%C3%A7e-3E8BFF?style=for-the-badge" alt="Türkçe"></a>
</p>

<h1 align="center">CarlUI</h1>

<p align="center">
  Windows 10 ve 11 için Rust ile yazılmış, hafif ve hızlı bir masaüstü kabuğu.<br>
  Yüzen dock, üstte saat/bildirim/medya adası, arama, pano geçmişi, kontrol merkezi,<br>
  Carl Vault parola kasası ve yerel yapay zekâ.
</p>

<p align="center">
  <a href="https://github.com/Carl00-mpeek/CarlUI/releases/latest"><img src="https://img.shields.io/github/v/release/Carl00-mpeek/CarlUI?style=flat-square&label=s%C3%BCr%C3%BCm&color=3E8BFF" alt="Sürüm"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-3E8BFF?style=flat-square" alt="Windows 10 | 11">
  <img src="https://img.shields.io/badge/Rust-orange?style=flat-square" alt="Rust">
  <a href="LICENSE"><img src="https://img.shields.io/badge/lisans-MIT-green?style=flat-square" alt="MIT"></a>
</p>

<p align="center">
  <a href="https://github.com/Carl00-mpeek/CarlUI/releases/latest"><b>⬇ CarlUI-Setup.exe indir</b></a>
  &nbsp;·&nbsp; yönetici izni gerekmez &nbsp;·&nbsp; ücretsiz ve açık kaynak
</p>

<p align="center">
  <a href="https://buymeacoffee.com/carl00"><img src="https://img.shields.io/badge/Bana%20bir%20kahve%20%C4%B1smarla-FFDD00?style=for-the-badge&logo=buymeacoffee&logoColor=black" alt="Bana bir kahve ısmarla"></a>
</p>



https://github.com/user-attachments/assets/32ac0719-0703-4333-b002-407c6ebbbc30



## Neler var?

- **Dock:** Sabitlenmiş ve açık uygulamalar, canlı pencere önizlemeleri,
  sürükle-bırak, otomatik gizleme, Win+1…9, Geri Dönüşüm Kutusu.
- **Canlı dock:** Dock'ta küçük piksel hayvanlar yaşar (kedi, köpek, fare,
  sincap, kertenkele, örümcek, yılan, yunus; bazıları farklı renklerde); yağmur,
  kar, gece, bulut ve akvaryum sahneleri var. Sahne seçtiğin şehrin gerçek
  havasını da izleyebilir (veri: Open-Meteo.com, CC BY 4.0) ve bildirim
  kartlarının arkasında da görünür. Hayvan tepki de verir: müzikle dans eder,
  bildirimde kulak kabartır, boş kalınca uyur, sevince kalp çıkarır. Çok hafiftir;
  tam ekran oyunda ve pilde durur.
- **Fotoğraftan hayvan:** Bir fotoğraf seç, bilgisayarındaki yapay zekâ özneyi
  kesip piksel hayvana çevirsin. Fotoğraf bilgisayarından çıkmaz.
- **Ada:** Üst ortada saat; bildirimler, çalan şarkı (kapak, ilerleme,
  uygulamaya özel ses, Spotify'da beğenilenlere ekleme), indirme ilerlemesi: dosya adı, boyut, hız ve kalan
  süre (her biri Ayarlar'dan kapatılabilir). Başka programların (Steam, Epic,
  torrent…) indirmeleri de görünür: internet ve disk kullanımından tahmin
  edilir, Steam'de oyunun adı ve ilerlemesi de gelir. Windows 10'da ses göstergesi,
  şarkı çalarken medya düğmeleriyle birlikte, Windows'un kendi ses ekranının yerine geçer.
- **Arama:** Windows tuşu ya da Ctrl+Space. Uygulamalar, dosyalar, hesap
  makinesi, birim/döviz çevirisi, web ve yapay zekâ kısayolları.
- **Win menüsü:** Sabitlenmiş uygulamalar, klasörler, güç düğmeleri.
- **Pano geçmişi (Win+V):** Metin ve resimler, arama, sabitleme, yerinde
  düzenleme, şifreleri gizleme ve kendiliğinden silme. Tam ekran oyunda da
  oyunu küçültmeden açılır.
- **Kontrol merkezi:** Tepsi ikonları, ses (çıkış aygıtı ve uygulama başına
  ses), Wi-Fi (kabloyla bağlıyken Ethernet), Bluetooth, parlaklık (her monitöre ayrı kaydırıcı).
- **Uyarılar:** CPU, GPU ya da SSD belirlediğin sıcaklığı geçince veya bir
  sürücü dolmak üzereyken bildirim gelir. Sınırlar **Ayarlar → Ada ve
  bildirimler → Uyarılar** bölümünde.
- **Oyun modu:** Tam ekranda arayüz çekilir, modüller uyku moduna geçer,
  bildirimler oyundan sonra gösterilir. Şarkı ya da ses değişince ada kısa süre
  görünür.
- **Carl Office (ücretsiz):** Excel, Word, PowerPoint ve PDF dosyalarını
  açar ve düzenler; ayrı bir ofis programı ya da abonelik gerekmez.
  - **Excel (xlsx, xls, csv):** Hücre düzenleme, Türkçe formüller (TOPLA,
    EĞER, DÜŞEYARA…), sayı/tarih/para biçimleri, renkler.
  - **Word (docx):** Sayfa görünümünde yazma, kalın/italik, renk, hizalama,
    başlık biçemleri.
  - **PowerPoint (pptx):** Slayt ekleme, çoğaltma, silme ve taşıma, metin
    kutuları, tam ekran sunum (F5).
  - **PDF:** Sayfa döndürme, silme, taşıma, PDF birleştirme, sayfayı ayrı
    kaydetme, sayfaya metin yazma.
  - Kaydederken dokunmadığın her şey (grafik, makro, resim…) olduğu gibi
    kalır. Arka planda çalışmaz; kurucuda isteğe bağlıdır.
- **Carl Vault (Ctrl+Alt+P):** Şifreli parola ve 2FA kasası. Kasa yalnızca
  bu bilgisayarda durur, ana parolayla (Argon2id + XChaCha20-Poly1305)
  şifrelenir; hiçbir şey buluta gitmez.
  - Parola, e-posta, kart, not ve 2FA kayıtları; 2FA kodları kasada üretilir,
    tarayıcı eklentisi onları sitenin kod kutusuna kendiliğinden yazar.
  - Güçlü parola üretici ve güç göstergesi.
  - Tarayıcı eklentisiyle giriş sayfalarını doldurur (Ctrl+Shift+L), yeni
    girişte ya da parola değişince kaydetmeyi sorar, kayıt formunda güçlü
    parola önerir. Passkey de saklar.
  - E-posta kodları: Gmail bağlanırsa (Güvenlik sayfası, yalnızca okuma
    izni) site e-postana kod yollayınca kod kutusunun yanında "Vault: 123456"
    çıkar; basınca yazılır. Masaüstü uygulamalarında (Steam Guard, Epic…)
    adanın düğmesi "Kod 123456" olur ve kodu odaktaki kutuya yazar. Kurulum:
    eklentinin `KURULUM.md` dosyası.
  - Firefox'ta eklentilerin çalışamadığı Mozilla hesabı 2FA sayfası: sayfa
    adresi doğrulanınca aynı "Kod 123456" düğmesi kod kutusunun içinde çıkar.
  - Masaüstü uygulamalarında (Steam, Discord…) giriş ekranında "Vault"
    düğmesi çıkar; kayıt seçince giriş bilgisi yazılıp giriş yapılır. Kayıt
    bir dahaki sefer için o uygulamaya bağlanır. Oyunlarda görünmez.
  - İçe aktarma: Bitwarden, Chrome, Edge, Brave, Firefox, 1Password, LastPass,
    KeePass, Proton Pass, Dashlane, NordPass; 2FA için Aegis, 2FAS, andOTP,
    otpauth listeleri ve Google Authenticator aktarım QR'ı.
  - Yedek ve dışa aktarma (Ayarlar → Güvenlik, ana parola sorulur): ana
    parolayla ya da bir kez gösterilen güçlü bir parolayla şifrelenmiş
    `.carlvault` dosyası. İstenirse CSV ve JSON da seçilebilir; bunların
    şifresiz olduğu belirtilir. `.carlvault` yedeği İçe aktar'dan geri yüklenir.
  - Bir süre kullanılmayınca, uykuda ve Windows kilitlenince kendiliğinden
    kilitlenir.
  - **Windows Hello:** Yüz, parmak izi ya da PIN ile açılır. Kasanın Güvenlik
    sayfasından etkinleştirilir; anahtar bu bilgisayarın güvenlik yongasında
    kalır, ana parola her zaman çalışır. Hello kurulu değilse görünmez.
  - **Sızıntı denetimi (Güvenlik sayfası):** Parolaların Have I Been Pwned
    sızıntılarında geçip geçmediğine bakar. Yalnızca her parolanın SHA-1
    özetinin ilk 5 karakteri, yalnızca düğmeye basınca gönderilir; sızmış
    kayıtlar kaç kez görüldükleriyle listelenir.
- **Alan kaydı:** Ekran görüntüsü aracında alan seçip kayıt düğmesine bas
  (Ctrl+R). Alan, Durdur'a ya da **Ctrl+Alt+R**'ye basana dek sesiyle MP4
  olarak kaydedilir; sonuç GIF'e de çevrilebilir.
- **Dosya kilidi açıcı (Ctrl+Alt+U):** Bir dosyayı ya da klasörü hangi
  uygulamanın tuttuğunu gösterir; uygulamaya kapanmasını söyler ya da onayınla
  zorla kapatır. Tam Kaldırıcı'nın silemediği öğelerde de sunulur.
- **Pencere düzenleri (Ctrl+Alt+L):** Ekran çıkarılıp takılınca ya da uykudan
  sonra pencereleri eski yerlerine koyar. Dizilimleri "iş" ya da "oyun" diye
  kaydedip tek tıkla uygularsın; kapalı uygulamalar açılmaz.
- **Pencere yakalama bölgeleri (Shift + sürükle):** Pencereyi sürüklerken
  Shift'e basılı tutunca o ekranda bölgeler belirir; bırakınca pencere
  vurgulanan bölgeye oturur. Ctrl+Shift bölgeleri birleştirir. Düzenler:
  otomatik, yarım, üçte bir, odak, ızgara ya da `config.toml`'da kendi listen.
- **Görev Yöneticisi:** Süreçler uygulamaya göre gruplu (imzasız programlar
  önce); CPU, GPU, bellek, G/Ç ve yönetici olarak açılınca uygulama başına ağ
  hızı (Windows çekirdeğinin ağ olaylarından; hiçbir veri dışarı çıkmaz).
  Tüm başlangıç öğeleri. **Performans** sayfası Windows'taki gibi CPU, bellek,
  her disk, ağ ve GPU'yu küçük canlı grafiklerle tek ekranda gösterir;
  birine tıklayınca ayrıntısı açılır (çekirdek başına CPU, görülen en düşük ve
  en yüksek değerle sıcaklıklar, disk sağlığı, alma/gönderme hızı). Yetki
  isteyen süreçler için **Yönetici olarak çalıştır** düğmesi var.
- **Ekran görüntüsü (Alt+X):** Tüm monitörler donar; alan seç, çiz, yaz, sil,
  geri al, kopyala ya da kaydet. **Ctrl+T** seçimdeki yazıyı okuyup panoya
  koyar (OCR); seçimdeki QR kodu okunur, 2FA QR'ı tek düğmeyle Carl Vault'a
  gider. Tam ekran oyunda oyunu küçültmez. Bitince adada **Aç / Düzenle / Sil**
  düğmeli bildirim çıkar.
- **Dosya dönüştürücü (Win+Alt):** Seçili resim, video ve ses dosyalarını
  başka biçime çevirir; videodan GIF ya da ses çıkarır.
- **Carl Dosyalar:** İki panelli dosya yöneticisi; zip, rar ve 7z açar, zip
  oluşturur (tüm çekirdeklerle; zaten sıkışık dosyaları boşuna sıkıştırmaz).
  Zip'in içinden açılıp değiştirilen dosya zip'e geri kaydedilir. İstenirse
  masaüstünün ve Gezgin'in sağ tık menüsünden ZIP, 7z ya da RAR yapılır (RAR
  için WinRAR gerekir). Sol menü açık klasörün yerini gösterir. Boş alana sağ tıklayınca yeni klasör, metin belgesi ya da
  resim oluşturulur.
  Gezgin'den sürüklenen dosya, fare hangi klasörün ya da soldaki hızlı
  erişim öğesinin üstündeyse oraya gider; hedef vurgulanır (Ctrl kopyalar,
  Shift taşır). Adres çubuğuna tıklayınca yol yazılabilir (Tab tamamlar),
  sağ tıkla konum kopyalanır. Başka uygulamaların Aç/Kaydet pencerelerinde
  **Carl ile seç** ile dosya, klasör ya da kayıt yeri buradan seçilir.
- **Küçük araçlar:**
  - **Metin genişletici:** `;adres` gibi bir kısaltma yazınca yerine uzun
    metin gelir; seçtiğin uygulamalarda (oyun, terminal) çalışmaz.
  - **Renk seçici**, **toplu yeniden adlandırma (Ctrl+Shift+R)** ve
    **disk analizörü** (hangi klasör ne kadar yer kaplıyor).
- **İndirme yöneticisi:** Aramaya bağlantı yapıştırıp "İndir" de (ya da
  `indir <adres>` yaz); dosya İndirilenler'e iner, adada yüzde ve hız görünür.
  Duraklat / sürdür / iptal.
- **Playlist Aktarıcı:** Çalma listelerini Spotify, YouTube, Apple Music, Deezer
  ve iTunes arasında aktarır; iki listeyi eşitli tutabilir (birine eklenen
  şarkı ötekine de eklenir). Herkese açık listeler hesapsız okunur; Spotify ve
  YouTube'a yazmak için hesabını bağlarsın.
- **Görünüm:** Açık / koyu / sistem teması, vurgu rengi, cam yoğunluğu, köşe
  yuvarlaklığı, animasyon hızı ve isteğe bağlı **CarlUI imleci** (kapatınca
  Windows'un imleci geri gelir).
- **Hazır görünümler:** Tek tıkla tema; kendi görünümünü `.carllook` dosyası
  olarak dışa / içe aktarabilirsin. İstediğin vurgu rengini seç ya da duvar
  kâğıdından al, **Hareketi azalt**'ı aç.
- **Ayarlar:** Hepsi tek pencerede, anında uygulanır; ayarları tek bir dosyaya
  dışa / içe aktarabilirsin. Küçük ekranlarda (1366×768) da yazılar kesilmez.
  Uzun açıklamalar küçük "i" düğmelerinin arkasında; ilk açılışta kısa bir
  karşılama yol gösterir.
- **Kısayollar:** Hepsi **Ayarlar → Kısayollar** sayfasından değiştirilebilir
  (aşağıdaki tabloya bak).
- **Türkçe ve İngilizce arayüz:** Windows'un görüntü diline uyar; **Ayarlar →
  Genel → Dil** bölümünden değiştirilebilir.

### Kısayollar

| Kısayol | Ne yapar |
|---|---|
| Windows tuşu / Ctrl+Space | Win menüsü / arama |
| Win+1…9 | Dock'taki 1.–9. uygulamayı açar |
| Win+V | Pano geçmişi |
| Alt+X | Ekran görüntüsü (seçimde Ctrl+T: yazıyı kopyala, Ctrl+Shift+T: çevir) |
| Win+Alt | Dosya dönüştürücü |
| Ctrl+Alt+P | Carl Vault |
| Ctrl+Shift+R | Toplu yeniden adlandırma |
| Ctrl+Alt+R | Alan kaydını durdur |
| Ctrl+Alt+U | Dosya kilidi açıcı |
| Ctrl+Alt+L | Pencere düzenleri |
| Ctrl+Alt+S | Seçili metni sesli oku |
| Ctrl+Alt+D | Dikte |
| Ctrl+Alt+A (basılı tut) | Sesli asistan |

Renk seçici ve disk analizörü için kısayol yok; istersen Ayarlar'dan atarsın.
Her kısayol bir fare tuşu da olabilir (orta, geri, ileri).

### Arama komutları

- `yt`, `chatgpt`, `claude`, `grok`, `gemini`, `wp` yazınca ilgili site ya da
  uygulama açılır; ardından metin yazarsan orada arar / sorar. `@` hepsini
  listeler. `wp ad mesaj` kişinin WhatsApp sohbetini mesaj hazır açar.
- `/lock`, `/restart`, `/shutdown`: kilitle, yeniden başlat, kapat.
- `:gül`, `:kalp`… emoji kopyalar. `>` açık pencereleri, `son` son açılan
  dosyaları listeler.
- `wifi kapat`, `bluetooth aç`, `ses 30`, `sessiz`, `parlaklık 70`,
  `karanlık mod`: hızlı ayarlar.
- `not süt al` satırı `%APPDATA%\CarlUI\notes.md` dosyasına ekler; `notlar`
  son notları, `notlar süt` içinde "süt" geçenleri listeler (Enter kopyalar).
- **Eklentiler:** `%APPDATA%\CarlUI\plugins` içindeki her `.toml` dosyası bir
  arama kelimesi ekler. Adres şablonu açar
  (`url = "https://github.com/search?q={q}"`), program çalıştırır (`run` +
  `args`) ya da bir betiğin çıktı satırlarını listeler
  (`başlık|alt yazı|hedef`). Değişiklik yeniden başlatmadan geçerli olur.

### Yapay zekâ

Hepsi bilgisayarında çalışır, hiçbir şey buluta gitmez. Ayarlar **Ayarlar →
Yapay zekâ** sayfasında.

- **Ses stüdyosu:** Metni sese çevir (WAV/MP3 kaydet) ya da konuşmanı veya bir
  ses/video dosyasını yazıya dök (TXT ya da SRT altyazı).
- **Sesli okuma (Ctrl+Alt+S):** Seçili metni, yoksa panodakini okur; yeniden
  basınca susar. Türkçe metin Türkçe sesle, İngilizce metin İngilizce sesle
  okunur.
- **Dikte (Ctrl+Alt+D):** Konuş, söylediklerin imlecin olduğu yere yazılsın.
- **Sesli asistan (Ctrl+Alt+A):** Kısayolu basılı tut, komutu söyle, bırak:
  "YouTube'u aç", "sesi 30 yap", "YouTube'da lofi ara". Aramanın yaptığı
  her şeyi sesle yapar. Sürekli dinlemez; kurucuda ve Ayarlar'da isteğe bağlı.
  - **Akıllı asistan (isteğe bağlı, 2,5 GB):** Bilgisayarında çalışan küçük bir
    dil modeli uzun cümleleri anlar: "Discord ve Steam'i 1. ekranda bölerek
    ayarla", "Spotify'ın sesini 20 yap", "Spotify'da lofi aç". **Ayarlar →
    Yapay zekâ → Akıllı asistan** bölümünden indirilir. Oradan açılır; yalnızca
    kısayol basılıyken çalışır, komut bitince kapanır. İşlemci ya da (çok daha
    hızlı) ekran kartı seçilebilir; tam ekran oyunda, izin verilmedikçe model açılmaz.
- **Ekran çevirisi:** Ekran görüntüsü aracında alan seçip **Ctrl+Shift+T**'ye
  bas; ekrandaki İngilizce yazı Türkçeye (ya da tersi) çevrilip panoya konur.
- **Arka plan silme** ve **Resim kalite artırma:** Bulanık ya da küçük
  fotoğrafları 2-4 kat netleştirir. İkisi de dosya dönüştürücünün "Yapay zekâ"
  bölümünde ("Arka planı sil", "Kaliteyi artır").

**Modeller:** Kurucuda model yok. Ses stüdyosunda **Küçük / Orta / Büyük**
listesinden istediğini seçip indirirsin; her modelde boyut, lisans ve önerilen
sistem yazar, bilgisayarın önerilenin altındaysa turuncu uyarı çıkar. Modeller
yalnızca resmi kaynağından iner ve SHA-256 ile doğrulanır. Ekran kartı varsa
(DirectML) çok daha hızlı çalışır, yoksa işlemci kullanılır. Türkçe ses (Piper
dfki) ticari olmayan lisanslıdır: kişisel kullanım serbest, para kazanılan
işlerde (reklam, ücretli seslendirme) kullanılamaz; indirmeden önce bu açıkça
sorulur.

## Kurulum

**Gereksinim:** Windows 10 veya Windows 11, 64 bit. Windows
10'da her şey çalışır; yalnızca görünüm biraz farklıdır: cam bulanıklığı yerine
düz, hafif saydam bir katman kullanılır, diğer uygulamaların pencere köşeleri
yuvarlanmaz (deneysel, varsayılan kapalı bir ayar bunları desteklenen tek Windows 10
sürümünde, Windows'un sağ tık menüsüyle birlikte yuvarlar; önce hile korumalarıyla ilgili uyarısını oku), Windows
11 yazı tipleri yoksa simgeler Segoe MDL2 Assets, metinler Segoe UI ile
gösterilir.

1. [Releases](https://github.com/Carl00-mpeek/CarlUI/releases/latest) sayfasından `CarlUI-Setup.exe` dosyasını indir.
2. Çalıştır, **Kur**'a bas. Yönetici izni gerekmez; CarlUI
   `%LOCALAPPDATA%\Programs\CarlUI` klasörüne kurulur, Başlat menüsüne eklenir
   ve oturum açılınca kendiliğinden başlar.

**"Windows bilgisayarınızı korudu" uyarısı:** Kurucu imzasız olduğu için
SmartScreen bu uyarıyı gösterir. **Ek bilgi → Yine de çalıştır** ile devam
edebilirsin. Bazı antivirüsler de yanlış alarm verebilir: CarlUI görev
çubuğunu gizler, klavye kısayollarını yakalamak için klavye kancası kullanır ve
isteğe bağlı sıcaklık okuyucu yönetici olarak çalışır. Bunların hepsi yalnızca
bu bilgisayarda olur. CarlUI veri toplamaz; yalnızca senin istediğin işlerde
(döviz kuru, çeviri, web araması, indirmeler, günlük sürüm denetimi) internete
bağlanır. Kaynak kodun tamamı bu depoda.

Önceki bir kurucunun (Kasım 2026) [VirusTotal taraması](https://www.virustotal.com/gui/file/3563d3310a40bc053c981eb4d83b9694dc96d62a26b3439e282ff4ace31e3597)
sonucunda 71 antivirüsten 68'i temiz buldu, Microsoft Defender da temiz
buldu. Yalnızca ESET'in genel "Kryptik" tahmini, Bkav ve SecureAge
işaretledi; üçü de imzasız kurucularda sık görülen yanlış alarm türleri. İndirdiğin dosyanın
SHA-256 değerini Releases sayfasındakiyle karşılaştırabilirsin.

### İsteğe bağlı parçalar

- **CPU sıcaklığı:** Intel ve AMD Ryzen/EPYC (Zen 1–5) işlemcilerde en doğru
  değer isteğe bağlı [PawnIO](https://pawnio.eu) sürücüsüyle okunur. Kurucuda
  "CPU sıcaklığı (PawnIO)" işaretlenirse PawnIO'nun resmî kurucusu (sabit
  sürüm, SHA-256 denetimli) indirilir, kurulum onun penceresinden tamamlanır;
  AMD'de AMDFamily17 modülü de indirilir. Bir kez yönetici izni ister.
  PawnIO'yu sonradan kurarsan ada haber verir, tıklayınca **Ayarlar → Ada ve bildirimler →
  CPU sıcaklığı okuyucusu → Kur** açılır. Sürücü
  yoksa CarlUI sıcaklığı, "Shared Memory Support" açıkken çalışan
  [HWiNFO](https://www.hwinfo.com)'dan (Intel ve AMD), o da yoksa Windows'un
  ACPI ısı bölgesinden okur (yaklaşık, daha çok dizüstülerde işe yarar;
  anakart sabit bir değer yazıyorsa yok sayılır). Hiçbiri yoksa "—" görünür.
- **Tarayıcı eklentisi:** Tarayıcıda başlayan indirmeleri adaya taşır
  ve giriş sayfalarını Carl Vault kasasından doldurur.
  Firefox: [Firefox eklenti mağazasından](https://addons.mozilla.org/tr/firefox/addon/carlui/)
  kur. Chrome / Edge: `%LOCALAPPDATA%\Programs\CarlUI\extension\carlui-downloads`
  klasöründe gelir; eklentiler sayfasında geliştirici modunu açıp **Paketlenmemiş
  öğe yükle** ile bu klasörü seç. Ayrıntı: **Ayarlar → İndirmeler → Tarayıcı
  eklentisi**.
- **Duvar kâğıdı:** Kurucuda "CarlUI duvar kâğıdı" seçeneği. Dosya
  [assets/wallpaper/carlui.png](assets/wallpaper/carlui.png); kurucuda küçük
  resmin üstüne gelince önizlemesi açılır.

### Güncelleme

CarlUI günde bir kez GitHub'da yeni sürüm olup olmadığına bakar; varsa adada
bildirim çıkar. Sen tıklamadıkça hiçbir şey olmaz. Tıklayınca CarlUI yeni
kurucuyu indirir, SHA-256 değerini sürümdekiyle karşılaştırır, sessizce kurar
ve yeniden başlar. Ayarların korunur. Bir sorun çıkarsa bildirim sürüm
sayfasına yönlendirir, oradan elle güncelleyebilirsin. Denetim **Ayarlar →
Güncelleme** sayfasından kapatılabilir.

### Kaldırma

**Windows Ayarları → Uygulamalar → Yüklü uygulamalar** listesinden ya da Başlat menüsündeki **CarlUI'yi
kaldır** kısayolundan. Görev çubuğu geri gelir, kurulan dosyalar Geri Dönüşüm
Kutusu'na taşınır. Ayarların kalmasını ya da silinmesini sen seçersin.

**Acil durum:** Görev çubuğu bir şekilde geri gelmezse:

```powershell
& "$env:LOCALAPPDATA\Programs\CarlUI\carlui.exe" --restore-taskbar
```

## Ayarlar ve veriler

| Ne | Nerede |
|---|---|
| Program | `%LOCALAPPDATA%\Programs\CarlUI\` |
| Ayarlar | `%APPDATA%\CarlUI\config.toml` (Ayarlar penceresinden değiştirilir, anında uygulanır) |
| Pano geçmişi, önbellek | `%LOCALAPPDATA%\CarlUI\` |
| Carl Vault kasası | `%APPDATA%\CarlUI\vault\vault.json` (ana parolayla şifreli) |
| Alan kayıtları | `Videolar\CarlUI\` (`config.toml` içinde `[record] folder` ile değişir) |
| Yapay zekâ modelleri | `%LOCALAPPDATA%\CarlUI\models\` (Ses stüdyosundan silinebilir) |
| Loglar | `%LOCALAPPDATA%\CarlUI\logs\` (7 gün saklanır) |

## Kaynaktan derleme

Gerekenler: [Rust](https://rustup.rs) ve Visual Studio Build Tools (C++).

```powershell
cargo build --release
.\target\release\carlui.exe          # çalıştır
.\target\release\carlui.exe --quit   # kapat
```

Tek dosyalık kurucuyu üretmek için:

```powershell
powershell -ExecutionPolicy Bypass -File tools\build-setup.ps1   # → dist\CarlUI-Setup.exe
```

Mimari: her modül (dock, tepsi, ada, Win menüsü…) ayrı bir süreçtir; biri
çökerse ana süreç onu yeniden başlatır. Modüller adlandırılmış kanal üzerinden
konuşur. Arayüz metinleri kodda iki dilde yan yana durur:
`t!("Kapat", "Close")`. Ayrıntılı geliştirme notları ve test adımları:
[docs/GELISTIRME-NOTLARI.md](docs/GELISTIRME-NOTLARI.md).

## Kod imzalama

Windows kurucusunun [SignPath.io](https://about.signpath.io) üzerinden,
[SignPath Foundation](https://signpath.org) sertifikasıyla ücretsiz
imzalanması için başvuru yapıldı.

- Yalnızca bu depodaki koddan [Release iş akışıyla](.github/workflows/release.yml)
  derlenen `CarlUI-Setup.exe` imzalanır; kişisel bilgisayarda derlenen hiçbir
  şey imzalanmaz.
- Kodu yazan, inceleyen ve onaylayan: [Carl00-mpeek](https://github.com/Carl00-mpeek)
  (tek geliştirici). Her sürüm elle onaylanır.

### Gizlilik

CarlUI veri toplamaz, telemetri içermez. Yalnızca senin istediğin işlerde
(döviz kuru, çeviri, web araması, kasa sızıntı denetimi, bağladıysan Gmail'deki
kodlar, indirmeler, model indirme) ve günlük
güncelleme denetiminde (GitHub API) internete bağlanır; denetim **Ayarlar →
Güncelleme** sayfasından kapatılabilir. Yapay zekâ özellikleri
tamamen bilgisayarında çalışır; ses, metin ve görüntülerin hiçbir yere
gönderilmez.

## Lisans

MIT © 2026 Demhat Dayan. Ayrıntı: [LICENSE](LICENSE). Üçüncü taraf parçalar
(PawnIO IntelMSR modülü — LGPL-2.1, Rust kütüphaneleri, isteğe bağlı yapay
zekâ modelleri ve lisansları) için:
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

Hata ve öneriler için [Issues](https://github.com/Carl00-mpeek/CarlUI/issues)
sayfasını kullanabilirsin. İletişim: maildemhat@gmail.com
