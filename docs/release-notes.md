## Türkçe

**CarlUI 1.8.1: Çökme düzeltmesi, daha akıcı Ayarlar ve Windows 10 için yuvarlak pencere köşeleri (deneysel).**

**Yenilikler**
- **Yuvarlak pencere köşeleri (deneysel, yalnız Windows 10):** Bütün uygulamaların pencerelerine Windows 11'deki gibi yumuşak köşe verir. Varsayılan kapalıdır; **Ayarlar → Ekranlar ve pencereler**'den açılır ve yönetici izni ister. Açmadan önce aşağıdaki uyarıyı oku.
- **Sığmayan yazılar:** Ada, yazı sığmadığında hızla genişleyip sonra eski boyuna dönüyor. Arama sonucu, bildirim ve indirme gibi yerlerde uzun yazı alt satıra iniyor.
- **Ctrl+A:** CarlUI uygulamalarındaki metin kutularında yazının tamamını seçer.
- **Carl Dosyalar:** Boş alana sağ tıklayınca çıkan "Yeni" menüsünden klasör, metin belgesi, zengin metin belgesi ve bit eşlem resmi oluşturulabiliyor.
- **Fareyi sallayınca büyüyen imleç:** Salladıkça büyümeye devam ediyor; eski sınır kalktı.
- **Vault düğmesi:** Uygulamalarda çıkan "Vault" düğmesini kapatan ayarın adı ve açıklaması netleşti (**Ayarlar → Araçlar**).

**Değişen davranış**
- **Win+X:** Artık Windows'un kendi menüsünü açıyor. Ekrandan metin seçmeyi kullanıyorsan **Ayarlar → Araçlar**'dan yeniden aç.

**Düzeltmeler**
- **Kapanırken çökme:** Carl Dosyalar, Ayarlar ve diğer CarlUI pencerelerinin kapatılırken çökebilmesi giderildi.
- **Ayarlar:** Sayfa geçişleri ve kaydırma daha akıcı.
- **Ses kaydırıcısı:** Tepsi panelinde ses hızlı sağa sola çekilince takılmaması için ses artık arka planda ayarlanıyor.
- **Açık tema:** Pencere, yan sütun ve kartlar birbirinden daha iyi ayrılıyor.
- **Köşeler:** Minimal dock görünümünde ada, dock ve tepsi biraz daha yuvarlak.
- **Tepsi:** Windows'un tepsisinde olup CarlUI'de görünmeyen simgeler için Windows'un kendi listesi de okunuyor.
- **4:3 oyunlar:** Oyun ekran çözünürlüğünü daraltınca pencereler yandaki ekrana taşmıyor; çözünürlük dönünce yerlerine dönüyor.
- **Alt+Tab:** CarlUI'nin kendisi listede görünmüyor.

> **Yuvarlak köşeler için uyarı:** Bu ayar, Windows'un pencereleri çizen parçasına (DWM) küçük bir ek yükler. Hile korumaları bunu hile sanıp hesabını yasaklayabilir: Valorant gibi oyunlardan önce ayarı kapat ve bilgisayarı yeniden başlat. Hile koruması çalışırken yüklenmez. Ekran bir an kararabilir; DWM çökerse ayar kendini kapatır. Şimdilik yalnızca tek bir Windows 10 bileşen sürümünde çalışır (uDWM.dll 10.0.19041.3758); seninki farklıysa Ayarlar "desteklenmiyor" yazar. Antivirüsler yanlış alarm verebilir.

---

## English

**CarlUI 1.8.1: A crash fix, smoother Settings and rounded window corners for Windows 10 (experimental).**

**New**
- **Rounded window corners (experimental, Windows 10 only):** Gives every app's windows soft corners like on Windows 11. Off by default; turn it on in **Settings → Displays and windows** (asks for admin rights). Read the warning below first.
- **Text that doesn't fit:** The island quickly widens for long text, then returns to its size. Long text in search results, notifications and downloads wraps onto the next line.
- **Ctrl+A:** Selects all the text in text boxes across CarlUI apps.
- **Carl Files:** Right-click an empty area and use "New" to create a folder, text document, rich text document or bitmap image.
- **Shake to enlarge the cursor:** It keeps growing as you shake; the old limit is gone.
- **Vault button:** The setting that turns off the "Vault" button in apps has a clearer name and description (**Settings → Tools**).

**Changed**
- **Win+X:** Now opens Windows' own menu. If you use it to select text on the screen, turn that back on in **Settings → Tools**.

**Fixes**
- **Crash on close:** Carl Files, Settings and other CarlUI windows could crash while closing.
- **Settings:** Page changes and scrolling are smoother.
- **Volume slider:** Volume is now set in the background, so dragging the slider quickly in the tray panel should no longer stutter.
- **Light theme:** Windows, side columns and cards are easier to tell apart.
- **Corners:** With the Minimal dock, the island, dock and tray are slightly rounder.
- **Tray:** Windows' own tray list is now read too, for icons that showed in Windows but not in CarlUI.
- **4:3 games:** Windows no longer spill onto the next screen when a game narrows the resolution, and they return to their places afterwards.
- **Alt+Tab:** CarlUI itself no longer appears in the list.

> **Warning about rounded corners:** This setting loads a small add-on into the part of Windows that draws windows (DWM). Anti-cheats may mistake it for a cheat and ban your account: turn it off and restart the PC before games like Valorant. It never loads while an anti-cheat is running. The screen may flicker; if DWM crashes, the setting turns itself off. For now it works with a single Windows 10 component version (uDWM.dll 10.0.19041.3758); if yours differs, Settings says "not supported". Antivirus tools may raise a false alarm.
