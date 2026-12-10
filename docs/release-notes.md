## Türkçe

**CarlUI 1.6.1: seçilebilen indirme klasörü, Google Drive'dan sorunsuz indirme, daha doğru ekolayzır ve Görev Yöneticisi'nde çalışan güç modu düğmeleri. Tarayıcı eklentisi 1.8.9.**

**Yenilik**
- **İndirme klasörü:** dosyaların ineceği klasör artık Ayarlar > İndirmeler'den seçilebiliyor. Türe göre klasörler seçilen yerin altında açılır. Klasöre ulaşılamazsa (ör. disk çıkarılmışsa) dosya İndirilenler'e iner.

**Düzeltmeler**
- **Google Drive:** büyük dosyalarda dosyanın yerine birkaç KB'lık onay sayfası kaydediliyordu. CarlUI artık bu sayfayı tanıyıp asıl dosyayı indiriyor; indiremezse indirmeyi tarayıcıya geri bırakıyor.
- **İptal ve sürdür:** yavaş sunucularda bu düğmeler 30 saniyeye kadar tepkisiz kalabiliyordu; artık hemen çalışıyor.
- **Ekolayzır:** artık yalnızca müziği ya da videoyu çalan uygulamanın (ör. Firefox, Spotify) sesi dinleniyor; Discord, oyun ve bildirim sesleri çubuklara karışmıyor. Şarkının sesi kısıkken de çubuklar tam oynuyor.
- **Görev Yöneticisi:** güç modu düğmeleri özel güç planlarında etkisizdi, artık güç planını değiştiriyor. Verimlilik modu durumu Windows 10'da da doğru okunuyor.

**Tarayıcı eklentisi 1.8.9**
- **Firefox'ta önce CarlUI:** indirme, tarayıcının listesine hiç düşmeden CarlUI'ye soruluyor. Daha önce gözden kaçan bazı dosya bağlantıları da yakalanıyor.

---

## English

**CarlUI 1.6.1: a download folder you can choose, downloads from Google Drive that work, a more accurate equalizer, and working power mode buttons in Task Manager. Browser extension 1.8.9.**

**New**
- **Download folder:** you can now choose where files are saved in Settings > Downloads. Type folders are created under the folder you pick. If it can't be reached (e.g. the drive was removed), the file goes to Downloads.

**Fixes**
- **Google Drive:** for large files, a confirmation page of a few KB was saved instead of the file. CarlUI now recognizes that page and downloads the real file; if it can't, it hands the download back to the browser.
- **Cancel and resume:** on slow servers these buttons could stay unresponsive for up to 30 seconds; they now work right away.
- **Equalizer:** it now listens only to the app playing music or video (e.g. Firefox, Spotify), so Discord, game and notification sounds no longer move the bars. The bars also move fully when the song is quiet.
- **Task Manager:** the power mode buttons had no effect on custom power plans; they now switch the power plan. Efficiency mode status is also read correctly on Windows 10.

**Browser extension 1.8.9**
- **CarlUI first in Firefox:** downloads are offered to CarlUI before they ever reach the browser's list. Some file links that used to be missed are now caught too.
