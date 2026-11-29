## Türkçe

**CarlUI 1.3.8: CPU sıcaklığı artık AMD'de de okunuyor, PawnIO kurulumdan tek tıkla geliyor.**

**Yeni**
- CPU sıcaklığı AMD Ryzen/EPYC (Zen 1–5) işlemcilerde de PawnIO ile okunuyor (önceden yalnızca Intel). Eski 1600X/1700X/1800X/2700X ve Threadripper 1000/2000 modellerinin sıcaklık kaydırması düzeltiliyor.
- Kurulumdaki "CPU sıcaklığı (PawnIO)" seçeneği PawnIO kurulu değilken de seçilebiliyor. İşaretlenirse PawnIO'nun resmî kurucusu (sabit sürüm, SHA-256 denetimli) indirilip açılıyor; AMD'de gereken modül de indiriliyor. İsteğe bağlı, varsayılan kapalı.
- PawnIO CarlUI'den sonra kurulursa ada bunu fark edip bir kez haber veriyor; tıklayınca Ayarlar'daki CPU sıcaklığı satırı açılıyor. Oradaki "Kur" düğmesi PawnIO yoksa onu da indirip kuruyor, pencere bu sırada donmuyor.
- Kaldırıcı dağınık Windows izlerini de buluyor: dosya türleri ve "Birlikte aç" kayıtları, kabuk eklentileri, MuiCache, uyumluluk kayıtları ve güvenlik duvarı kuralları. Belgeler altındaki uygulama klasörleri listeleniyor ama kişisel veri olabileceği için kendiliğinden seçilmiyor.

**Düzeltmeler**
- Kurucu ile Ayarlar PawnIO'nun kurulu olup olmadığına farklı yerlerden bakıyordu; sonradan kurulan PawnIO bu yüzden bazen görünmüyordu. Artık ikisi aynı ölçütü kullanıyor.
- Office: kapanmayan "[" içeren sayı biçimli (ör. "#,##0 [$TL") Excel dosyaları açılırken Office çöküyordu; eksi tarihlerde gün adı taşıyordu.
- Fotoğraflar: resim silindikten sonra ya da şerit kayarken küçük resim listesi çökebiliyordu. DDS/JPEG XL başlığındaki boyut artık bellek ayrılmadan önce sınırlanıyor.
- Tepsi: uygulamalardan gelen simge iletisi artık yalnızca gönderilen bayt kadar okunuyor (önceden fazlası okunabiliyordu).
- Kaldırıcı, benzer adlı başka bir klasörün kaydını (ör. C:\Tools\CarlUI2) CarlUI'nin sanıp silebiliyordu.
- Kararlılık: her gönderimde testler ve clippy çalışıyor, sürüm testler geçmeden derlenmiyor; haftalık bozma (fuzz) taraması eklendi.

---

## English

**CarlUI 1.3.8: CPU temperature now works on AMD too, and PawnIO comes from setup in one click.**

**New**
- CPU temperature is now read with PawnIO on AMD Ryzen/EPYC (Zen 1–5) too (Intel only before). The temperature offset of the older 1600X/1700X/1800X/2700X and Threadripper 1000/2000 models is corrected.
- The "CPU temperature (PawnIO)" option in setup can be ticked even when PawnIO isn't installed. If ticked, PawnIO's official installer (pinned version, SHA-256 checked) is downloaded and opened; on AMD the needed module is downloaded too. Optional, off by default.
- If PawnIO is installed after CarlUI, the island notices and tells you once; clicking opens the CPU temperature row in Settings. Its "Set up" button also downloads and installs PawnIO if it's missing, without freezing the window.
- The uninstaller also finds scattered Windows traces: file types and "Open with" entries, shell extensions, MuiCache, compatibility entries and firewall rules. App folders under Documents are listed but not selected automatically, since they may hold personal data.

**Fixes**
- Setup and Settings checked for PawnIO in different places, so a later PawnIO install sometimes went unnoticed. Both now use the same check.
- Office: Excel files with a number format containing an unclosed "[" (e.g. "#,##0 [$TL") crashed Office when opened; negative dates overflowed the day name.
- Photos: the thumbnail strip could crash after deleting an image or while scrolling. The size in DDS/JPEG XL headers is now limited before memory is allocated.
- Tray: icon messages from apps are now read only up to the bytes actually sent (more could be read before).
- The uninstaller could mistake a similarly named folder's entry (e.g. C:\Tools\CarlUI2) for CarlUI's and delete it.
- Stability: tests and clippy run on every push, a release isn't built unless tests pass, and a weekly fuzz scan was added.
