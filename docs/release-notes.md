## Türkçe

**CarlUI 1.3.7: Windows 10'da cam artık arkasını anında izliyor.**

**Yeni**
- Dönüştürücüde JPEG XL (.jxl) artık FFmpeg'siz. .jxl dosyaları doğrudan açılıyor. .jxl'e dönüştürünce resmi libjxl kodlayıcısı ilk seferde bir kez indiriliyor (yaklaşık 2 MB, FFmpeg'in 250 MB'ı yerine). JPG → JXL kayıpsız: kalite hiç düşmeden dosya yaklaşık %20 küçülüyor.
- Yeni CarlUI Fotoğraflar: hafif bir resim ve video görüntüleyici. Windows Fotoğraflar'ın açamadığı DDS ve JPEG XL dahil yaygın biçimleri açıyor; klasördeki diğer resimler arasında gezilebiliyor. Kurulum onu "Birlikte aç" listesine ekliyor, seçtiğiniz varsayılan görüntüleyiciyi ezmiyor.
- Kasa: artık birden çok Gmail hesabı bağlanabiliyor. E-posta kodları kurulumu, Google Cloud'da doğru sayfaları açan adım adım bir rehberle geliyor; indirilen istemci JSON dosyası doğrudan seçilebiliyor.
- Tarayıcı eklentisi 1.8.3: kasa kilitliyken kod kutusunda "Carl Vault kilitli" yazıyor, basınca kasa açılıyor.

**Düzeltmeler**
- Windows 10'da dock, ada ve tray panelinin bulanıklığı arkadaki pencere değişince eski görüntüde takılı kalıyordu (ör. kapanan pencerenin rengi camda kalıyordu). Artık Windows 11'deki gibi anında güncelleniyor; altından geçen pencereyi de akıcı biçimde izliyor.
- Windows 10'da Ayarlar, Görev Yöneticisi, Kasa, Office ve Kurulum pencereleri, sağ tık menüleri ve dock klasör ızgarası artık Windows 11'deki gibi arkasını bulanık gösteren cam görünümünde (önceden düz renkliydi). Başlık çubuğu ve kenarlar da pencereyle tek parça görünüyor.
- Windows 10'da arka plan silme ve kalite artırma, "Ekran kartını kullan" açıkken bile işlemcide çalışıyordu (Windows'un kendi DirectML'i eski kalıyordu). Gereken DirectML artık motorla birlikte bir kerelik indiriliyor (yaklaşık 9 MB); işler ekran kartında, çok daha hızlı.
- Fare tıklama efekti tam ekran uygulamalarda ve oyunlarda da görünüyor; animasyon ekran hızında ve daha yumuşak.
- Dock: yardımcı süreçle sabitlenmiş uygulamalar (ör. Steam'in steamwebhelper.exe'si; tıklanınca hiçbir şey açmıyordu) asıl kısayola düzeltiliyor.
- Kasa, bazı sitelerin (ör. Roblox) e-posta kodunu etiketli metin yüzünden bulamıyordu.

---

## English

**CarlUI 1.3.7: On Windows 10 the glass now follows what's behind it instantly.**

**New**
- JPEG XL (.jxl) in the converter no longer needs FFmpeg. .jxl files open directly. Converting to .jxl downloads the official libjxl encoder once, the first time (about 2 MB, instead of FFmpeg's 250 MB). JPG → JXL is lossless: the file gets about 20% smaller with no quality loss.
- New CarlUI Photos: a lightweight image and video viewer. It opens common formats, including DDS and JPEG XL that Windows Photos can't, and lets you browse the other images in the folder. Setup adds it to "Open with" without overriding the default viewer you chose.
- Vault: several Gmail accounts can now be linked. Email-code setup comes with a step-by-step guide that opens the right Google Cloud pages, and the downloaded client JSON file can be picked directly.
- Browser extension 1.8.3: while the vault is locked, the code box says "Carl Vault locked" and opens the vault when pressed.

**Fixes**
- On Windows 10 the blur behind the dock, island and tray panel got stuck on an old image when the window behind changed (e.g. a closed window's color stayed on the glass). It now updates instantly, and follows a window moving underneath smoothly, like on Windows 11.
- On Windows 10 the Settings, Task Manager, Vault, Office and Setup windows, the right-click menus and the dock folder grid now use blurred glass like on Windows 11 (they were solid before). The title bar and edges now look like one piece with the window.
- On Windows 10 background removal and upscaling ran on the CPU even with "Use the graphics card" on (Windows' own DirectML was too old). The required DirectML is now downloaded once with the engine (about 9 MB), so they run on the GPU, much faster.
- The mouse click effect now also shows in fullscreen apps and games, and animates at the display's refresh rate, more smoothly.
- Dock: apps pinned through a helper process (e.g. Steam's steamwebhelper.exe, which opened nothing when clicked) are fixed to point at the real shortcut.
- The vault couldn't find the email code from some sites (e.g. Roblox) because of tagged text.
