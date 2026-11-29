## Türkçe

**CarlUI 1.3.7: Windows 10'da cam artık arkasını anında izliyor.**

**Düzeltmeler**
- Windows 10'da dock, ada ve tray panelinin bulanıklığı arkadaki pencere değişince eski görüntüde takılı kalıyordu (ör. kapanan pencerenin rengi camda kalıyordu). Artık Windows 11'deki gibi anında güncelleniyor; altından geçen pencereyi de akıcı biçimde izliyor.
- Windows 10'da Ayarlar, Görev Yöneticisi, Kasa, Office ve Kurulum pencereleri, sağ tık menüleri ve dock klasör ızgarası artık Windows 11'deki gibi arkasını bulanık gösteren cam görünümünde (önceden düz renkliydi). Başlık çubuğu ve kenarlar da pencereyle tek parça görünüyor.
- Windows 10'da arka plan silme ve kalite artırma, "Ekran kartını kullan" açıkken bile işlemcide çalışıyordu (Windows'un kendi DirectML'i eski kalıyordu). Gereken DirectML artık motorla birlikte bir kerelik indiriliyor (yaklaşık 9 MB); işler ekran kartında, çok daha hızlı.
- Fare tıklama efekti tam ekran uygulamalarda ve oyunlarda da görünüyor.

---

## English

**CarlUI 1.3.7: On Windows 10 the glass now follows what's behind it instantly.**

**Fixes**
- On Windows 10 the blur behind the dock, island and tray panel got stuck on an old image when the window behind changed (e.g. a closed window's color stayed on the glass). It now updates instantly, and follows a window moving underneath smoothly, like on Windows 11.
- On Windows 10 the Settings, Task Manager, Vault, Office and Setup windows, the right-click menus and the dock folder grid now use blurred glass like on Windows 11 (they were solid before). The title bar and edges now look like one piece with the window.
- On Windows 10 background removal and upscaling ran on the CPU even with "Use the graphics card" on (Windows' own DirectML was too old). The required DirectML is now downloaded once with the engine (about 9 MB), so they run on the GPU, much faster.
- The mouse click effect now also shows in fullscreen apps and games.
