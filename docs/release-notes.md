## Türkçe

**CarlUI 1.6.5: yönetici penceresi öndeyken çalışan dock ve sağdan kesilmeyen ada.**

**Düzeltmeler**
- **Dock:** yönetici olarak çalışan bir pencere (ör. bir kurulum programı) öndeyken dock simgelerine tıklamak işe yaramıyordu; artık çalışıyor.
- **Win+1…9 ve Win+V:** yönetici penceresi öndeyken de çalışıyor. Bunun için Ayarlar'da "Yönetici uygulamalarında da çalış" açık olmalı.
- **Ada:** "Tam ekran pencerede yukarı saklan" açıkken bir indirme ada saklıyken biterse, ada geri geldiğinde sağ kenarı kesik görünüyordu. Düzeltildi.

---

## English

**CarlUI 1.6.5: a dock that works while an admin window is in front, and an island that is no longer cut off on the right.**

**Fixes**
- **Dock:** clicking dock icons did nothing while a window running as admin (e.g. an installer) was in front; it now works.
- **Win+1…9 and Win+V:** these now also work while an admin window is in front. "Work over admin apps too" must be on in Settings.
- **Island:** with "Hide over maximized windows" on, if a download finished while the island was hidden, its right edge was cut off when it came back. Fixed.
