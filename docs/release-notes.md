## Türkçe

**CarlUI 1.5.8: Carl Fotoğraflar şarkı da çalar; CarlUI yeni kurulmuş Windows'ta da açılır.**

**Değişiklikler**
- **Şarkılar:** Carl Fotoğraflar MP3, WAV, FLAC, M4A, AAC ve WMA dosyalarını çalar. Şarkının kapak resmi varsa o gösterilir, yoksa nota simgesi ve şarkının adı. Kurucu bu türleri de "Birlikte aç" listesine ekler.
- **Ses çıkışı yoksa:** hoparlör ya da ses kartı bulunamayınca "codec eksik" yerine bunu söyleyen bir uyarı çıkar.
- **Yeni Windows'ta açılma:** C çalışma zamanı artık exe'lerin içinde. `VCRUNTIME140.dll` olmayan, yeni kurulmuş Windows'ta da kurucu ve CarlUI açılır; Visual C++ Redistributable kurmak gerekmez.
- **Düzeltme:** hoş geldin penceresinde "CarlUI'ye" yazım hatası "CarlUI'a" oldu.

---

## English

**CarlUI 1.5.8: Carl Photos plays songs too; CarlUI starts on a freshly installed Windows.**

**Changes**
- **Songs:** Carl Photos plays MP3, WAV, FLAC, M4A, AAC and WMA files. It shows the song's cover art if it has one, otherwise a music note and the song's name. The installer adds these types to "Open with" as well.
- **No audio output:** when no speakers or sound card are found, a warning says so instead of "codec may be missing".
- **Starts on a new Windows:** the C runtime is now built into the exe files. The installer and CarlUI start on a freshly installed Windows without `VCRUNTIME140.dll`; there is no need to install the Visual C++ Redistributable.
