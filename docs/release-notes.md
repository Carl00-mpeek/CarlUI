## Türkçe

**CarlUI 1.8.2: Adada medya düğmeli ses göstergesi, daha akıcı ses çubukları ve renkli Carl Dosyalar menüsü.**

**Yenilikler**
- **Ses göstergesi:** Windows 10'da ses değişince Windows'un kendi ses ekranı gizlenir, gösterge adada çıkar. Şarkı çalıyorsa kapak, şarkı adı ve medya düğmeleri de görünür. **Ayarlar → Ada ve bildirimler**'deki "Ses göstergesi" kapalıysa Windows'unki görünmeye devam eder.
- **Carl Dosyalar, sol menü:** Açık klasörün yerini ve alt klasörlerini gösteriyor; simgeler artık renkli.
- **Yuvarlak köşeler (deneysel, yalnız Windows 10):** Ayar açıkken Windows'un sağ tık menüsü, masaüstünde ve Gezgin'de menüdeki seçili satır ile Evet/Hayır gibi düğmeler de yuvarlanıyor.

**Değişen davranış**
- **CarlUI'nin sağ tık menüleri:** Windows 10'da Windows menüsüyle aynı renkte; seçili satır mavi yerine gri.

**Düzeltmeler**
- **Ses çubukları:** Adadaki çubuk ses değiştikçe takılmadan kayıyor; tepsi panelindeki kaydırıcı tıklanan yere ışınlanmak yerine yumuşakça gidiyor.
- **Güncelleme:** Yuvarlak köşeler açıksa güncelleme onun dosyalarını da yeniler ve bunun için yönetici izni ister. İzin vermezsen köşeler eski sürümde kalır; ayarı kapatıp açman yeterli.

> **Yuvarlak köşeler için uyarı:** Bu ayar varsayılan kapalıdır. Windows'un pencereleri çizen parçasına (DWM) ve artık Gezgin'e de küçük birer ek yükler. Hile korumaları bunu hile sanıp hesabını yasaklayabilir: Valorant gibi oyunlardan önce ayarı kapat ve bilgisayarı yeniden başlat. Hile koruması çalışırken yüklenmez. Şimdilik yalnızca tek bir Windows 10 bileşen sürümünde çalışır (uDWM.dll 10.0.19041.3758). Antivirüsler yanlış alarm verebilir.

---

## English

**CarlUI 1.8.2: A volume indicator with media buttons on the island, smoother volume bars and a colorful Carl Files side menu.**

**New**
- **Volume indicator:** On Windows 10, Windows' own volume display is hidden when the volume changes and the island shows it instead. If a song is playing, you also get its cover, title and media buttons. If "Volume indicator" is off in **Settings → Island and notifications**, Windows' own display still appears.
- **Carl Files side menu:** Shows where the open folder is, along with its subfolders; the icons are now in color.
- **Rounded corners (experimental, Windows 10 only):** With the setting on, Windows' right-click menu is rounded too. On the desktop and in Explorer, so are the selected menu row and buttons such as Yes and No.

**Changed**
- **CarlUI's right-click menus:** On Windows 10 they now match the color of Windows' menu, and the selected row is gray instead of blue.

**Fixes**
- **Volume bars:** The bar on the island glides as the volume changes, and the tray panel slider moves smoothly to where you click instead of jumping.
- **Updates:** If rounded corners are on, updating also renews their files and asks for admin rights. If you decline, they stay on the old version; turn the setting off and on again.

> **Warning about rounded corners:** This setting is off by default. It loads a small add-on into the part of Windows that draws windows (DWM), and now another into Explorer. Anti-cheats may mistake it for a cheat and ban your account: turn it off and restart the PC before games like Valorant. It never loads while an anti-cheat is running. For now it works with a single Windows 10 component version (uDWM.dll 10.0.19041.3758). Antivirus tools may raise a false alarm.
