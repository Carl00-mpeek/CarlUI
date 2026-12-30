## Türkçe

**CarlUI 1.8.3: Playlist Aktarıcı, dock'ta Discord düğmeleri ve oyundan çıkarmayan ekran görüntüsü.**

**Yenilikler**
- **Playlist Aktarıcı:** Çalma listelerini Spotify, YouTube, Apple Music, Deezer ve iTunes arasında aktarır. Kaynağı, hedefi ve listeyi tek ekranda seçersin; yeni liste açabilir ya da var olan bir listene ekleyebilirsin.
  - **Eşitli tut:** Bir listeye eklenen şarkı ötekine de eklenir. CarlUI çalışırken saatte bir denetlenir; silinen şarkılar taşınmaz.
  - **Hesapsız:** Herkese açık listeler yalnızca bağlantısıyla okunur. Listeye yazmak için Spotify ya da YouTube hesabını bağlaman gerekir.
- **Dock'ta Discord:** Discord önizlemesinde mikrofon, kulaklık ve ekran paylaşma düğmeleri var. Yalnızca yeni Discord uygulamasında görünür.

**Düzeltmeler**
- **Ekran görüntüsü:** Artık oyunun odağını almıyor. Gerçek tam ekran oyunda düzenleyici görünemiyorsa bütün ekran kaydedilir; alanı bildirimdeki **Düzenle** ile seçersin.
- **Ses tuşları:** Windows'un ses kutusu artık hiç açılmıyor, göstergeyi doğrudan ada gösteriyor.
- **Tam ekrandan çıkış:** Ada 5 saniye beklemeden geri geliyor.
- **Windows ölçeği:** Ölçek değişince ada, pano paneli, görüntüleyici ve tepsi paneli yeni boyuta geçiyor.

> **Playlist Aktarıcı'nın sınırları:** Bu ilk sürüm; Apple Music hesabına yazma ve gerçek bir iTunes kitaplığı henüz denenmedi. YouTube hesabı için kendi Google istemcin gerekir ve Google günde yaklaşık 200 şarkı eklemeye izin verir. Apple Music hesabına yazmak ücretli geliştirici anahtarı ister. Deezer'a yazılamaz: orada şarkı bağlantılarından bir sayfa hazırlanır. YouTube çok sık aramada bir süre durdurabilir; bulunan şarkılar saklanır ve sonra kaldığı yerden sürer.

---

## English

**CarlUI 1.8.3: Playlist Converter, Discord buttons on the dock and screenshots that don't pull you out of your game.**

**New**
- **Playlist Converter:** Moves playlists between Spotify, YouTube, Apple Music, Deezer and iTunes. Pick the source, target and playlist on one screen; create a new playlist or add to one you already have.
  - **Keep in sync:** A song added to one playlist is added to the other. It checks hourly while CarlUI is running; removed songs aren't copied.
  - **Without an account:** Public playlists can be read from just their link. To write to a playlist, connect your Spotify or YouTube account.
- **Discord on the dock:** The Discord preview has microphone, headphone and screen share buttons. They only appear with the new Discord app.

**Fixes**
- **Screenshots:** They no longer take focus from your game. If the editor can't be shown over a true fullscreen game, the whole screen is saved and you pick the area with **Edit** in the notification.
- **Volume keys:** Windows' volume box no longer opens at all; the island shows the indicator directly.
- **Leaving fullscreen:** The island comes back without the 5-second wait.
- **Windows scaling:** When the scale changes, the island, clipboard panel, viewer and tray panel switch to the new size.

> **Playlist Converter limits:** This is its first version; writing to an Apple Music account and a real iTunes library haven't been tested yet. A YouTube account needs your own Google client, and Google allows about 200 added songs a day. Writing to Apple Music needs a paid developer key. Deezer can't be written to: you get a page of song links instead. YouTube may pause searching after too many requests; the songs found are saved and it continues later.
