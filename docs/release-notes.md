## Türkçe

**CarlUI 1.3.5: Carl Vault e-postana gelen doğrulama kodlarını Gmail'den bulup tek tıkla yazıyor: tarayıcıda ve Steam, Epic gibi masaüstü uygulamalarında.**

**Yeni**
- **E-posta kodları (Gmail):** Carl Vault → Güvenlik → "E-posta kodları (Gmail)" bölümünden Gmail hesabını bağlayabilirsin. Bağlantı yalnızca okuma izniyle kurulur. Bağlantı anahtarı kasanın içinde şifreli durur, posta içeriği kaydedilmez. Kurulum adımları eklentinin KURULUM.md dosyasında.
- **Tarayıcıda (eklenti 1.8.0):** Bir site girişte e-postana kod yollayınca kod kutusunun yanında **Vault: 123456** düğmesi çıkar; basınca kod yazılır. Birden çok kod varsa önce sayfanın sitesinden gelen, sonra en yeni kod seçilir. Kasa kilitliyse düğme kasayı öne getirir.
- **Masaüstü uygulamalarında:** Adanın **Vault** düğmesiyle giriş yaptıktan sonra 4 dakika boyunca ya da pencere başlığı kod istiyorsa ("Steam Guard", "Doğrulama"…) ada kasaya kod sorar. Kod gelince düğme **Kod 123456** olur. Önce kod kutusuna tıkla, sonra düğmeye bas. Uygulamanın kendi sitesinden gelen posta öne alınır (Steam → steampowered.com).
- Kod hiçbir zaman kendiliğinden yazılmaz. Yalnızca son 15 dakikada gelen postalara bakılır. Kasa kapalıyken ada kasayı açmaz.
- **Tıklama animasyonu:** Tıklayınca imleç (ok ya da bağlantı eli) bir an küçülüp geri büyür. Tıklanan nokta kaymaz. Ayarlar → İmleç → "Tıklama animasyonu" ile kapatılabilir.

**Kurulum notu**
- Chromium tabanlı tarayıcılarda eklenti güncellenince uzantılar sayfasında CarlUI kartındaki ↻ düğmesine bas.

---

## English

**CarlUI 1.3.5: Carl Vault finds verification codes sent to your email in Gmail and types them with one click, in the browser and in desktop apps like Steam and Epic.**

**New**
- **Email codes (Gmail):** Connect your Gmail account in Carl Vault → Security → "Email codes (Gmail)". The connection uses read-only access. The connection key is stored encrypted inside the vault, and no mail content is saved. Setup steps are in the extension's KURULUM.md.
- **In the browser (extension 1.8.0):** When a site emails you a sign-in code, a **Vault: 123456** button appears next to the code box; click it to type the code. If there are several codes, the one from the page's own site comes first, then the newest. If the vault is locked, the button brings the vault to the front.
- **In desktop apps:** The island asks the vault for a code for 4 minutes after you sign in with its **Vault** button, or while the window title asks for a code ("Steam Guard", "Verification"…). When a code arrives the button turns into **Code 123456**. Click the code box first, then the button. Mail from the app's own site comes first (Steam → steampowered.com).
- A code is never typed on its own. Only mail from the last 15 minutes is checked. The island doesn't open the vault when it's closed.
- **Click animation:** When you click, the pointer (arrow or link hand) briefly shrinks and springs back. The clicked point doesn't move. Turn it off in Settings → Cursor → "Click animation".

**Setup note**
- In Chromium-based browsers, press ↻ on the CarlUI card on the extensions page after the extension updates.
