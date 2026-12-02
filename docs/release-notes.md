## Türkçe

**CarlUI 1.5.2: Carl Dosyalar dosya yöneticisi, pürüzsüz pencere köşeleri (deneysel).**

**Yeni**
- **Carl Dosyalar:** Yan yana iki panelli dosya yöneticisi. Sürükleyince taşır, Ctrl ile sürükleyince kopyalar; F2 ad değiştir, F5 kopyala, F6 taşı, F7 yeni klasör, Del Geri Dönüşüm Kutusu'na gönderir. Büyük kopyalamalarda ilerleme çubuğu ve iptal (yarım kalan dosya silinir). Bu klasörde ya da her yerde arama. Başlatıcıda "dosyalar" yazınca açılır.
- **Arşivler:** zip, rar ve 7z içine klasör gibi girilir; dışarı sürüklenen dosyalar çıkarılır, zip'e dosya eklenebilir. Çıkarırken klasör dışına yazma, ayrılmış adlar (CON, NUL…), ad ters çeviren görünmez karakterler, bağlantılar ve zip bombası engellenir; boş alan denetlenir. İnternetten inen arşivlerin "internetten indirildi" işareti çıkan dosyalara da geçer; çalıştırılabilir ve `fatura.pdf.exe` gibi çift uzantılı dosyalarda uyarı çıkar.
- **Köşeler → Gelişmiş kip (deneysel):** Windows 11 gibi dört köşesi eşit, kenarı yumuşatılmış pencere köşeleri. Yönetici izni ister; yönetici değilken kendiliğinden Güvenli kipe döner. Henüz yönetici olarak uçtan uca sınanmadı.

**Düzeltmeler**
- Köşeler açıkken CarlUI Ayarlar penceresi sürüklenemiyordu; CarlUI'nin kendi pencereleri artık köşelemenin dışında.

---

## English

**CarlUI 1.5.2: Carl Files file manager, smooth window corners (experimental).**

**New**
- **Carl Files:** a dual-pane file manager. Drag to move, Ctrl+drag to copy; F2 rename, F5 copy, F6 move, F7 new folder, Del sends to the Recycle Bin. Progress bar and cancel for large copies (the partial file is removed). Search in this folder or everywhere. Type "files" in the launcher to open it.
- **Archives:** browse into zip, rar and 7z like folders; files dragged out are extracted, and files can be added to zip. Extraction blocks writing outside the target folder, reserved names (CON, NUL…), invisible name-reversing characters, links and zip bombs, and checks free space. The "downloaded from the internet" mark carries over to extracted files; executables and double extensions like `invoice.pdf.exe` show a warning.
- **Corners → Advanced mode (experimental):** Windows 11-style corners, equal on all four sides and anti-aliased. Needs administrator rights; falls back to Safe mode otherwise. Not yet tested end to end as administrator.

**Fixes**
- With corners on, the CarlUI Settings window could not be dragged; CarlUI's own windows are now excluded from corner rounding.
