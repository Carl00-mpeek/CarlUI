# CarlUI tarayıcı eklentisi (isteğe bağlı)

Tek eklenti iki iş yapar: tarayıcı indirmelerini CarlUI adasına gönderir ve
giriş sayfalarını Carl Vault kasasından doldurur.

Eklenti kurulmazsa CarlUI yine çalışır. Bu durumda tarayıcı indirmeleri
İndirilenler klasörü izlenerek adada görünür; yüzde gösterilmez, yalnızca
boyut görünür.

## Carl Vault ile doldurma
- Giriş sayfasında eklentinin düğmesine basın (ya da **Ctrl+Shift+L**; tuşu
  tarayıcının eklenti kısayolları sayfasından değiştirebilirsiniz).
- Açılan listede bu siteye ait kayıtlar görünür (yalnızca ad ve kullanıcı
  adı). Birini seçince kullanıcı adı ve parola sayfaya yazılır.
- Bir kaydın listede görünmesi için kasadaki kayıtta bu sitenin adresi
  (ör. `https://github.com`) bir **Adres** alanında olmalıdır.
- Eşleme sıkıdır: `github.com` kaydı `gist.github.com`'a da uyar, ama
  `githuh.com` ya da `github.com.baska-site.com` gibi benzer adreslere asla
  uymaz. https kaydı http sayfaya verilmez.
- Kasa yalnızca açıkken ve tarayıcı öndeyken yanıt verir; kasa kilitliyse
  eklenti "Carl Vault'u aç" düğmesi gösterir. Eklenti parolayı saklamaz.
- **Sayfa içi düğme:** Giriş kutusunun sağında mor bir **Carl Vault** düğmesi
  çıkar. Kasa açıkken bu düğme yalnızca kasada kaydı olan sitelerde görünür.
  Kasa kilitliyken hangi sitede kayıt olduğu bilinemez; düğme her giriş
  sayfasında çıkar.
  - Kasa açıksa: basınca bilgiler yazılır. Siteye ait birden çok kayıt varsa
    önce bir liste açılır.
  - Kasa kilitli ya da kapalıysa: Carl Vault penceresi öne gelir. Ana parolayı
    orada yazın; sayfaya yazmayın, çünkü sayfa kendi kutularına basılan tuşları
    okuyabilir. Kilit açılınca tarayıcıya dönülür ve bilgiler kendiliğinden
    yazılır (2 dk bekler).
- **Yeni girişi kaydetme (1.3.0):** Bir siteye kayıt olunca ya da kasada
  olmayan bir hesapla giriş yapınca sağ üstte "Carl Vault'a kaydedilsin mi?"
  çıkar. **Kaydet**'e basmadan hiçbir şey kaydedilmez. Parola değişmişse
  "Güncelle" sorulur. Kasada aynısı varsa hiçbir şey sorulmaz. Kasa kilitliyse
  yalnızca kayıt formlarında sorulur, "Aç ve kaydet" ile kilit açılınca yazılır.
  Şeritte kaydın kasada hangi adla görüneceği sorulur (önerilen: site adı, ör.
  "Roblox"); istediğin adı yazabilirsin. Kullanıcı adı ve parola beklerken yalnızca eklentinin belleğinde durur (en
  çok 3 dk), sayfaya geri verilmez.
- **Güçlü parola önerisi:** Kayıt ya da parola değiştirme formunda yeni parola
  kutusuna tıklayınca altında bir öneri çıkar (20 karakter; site sınır koyduysa
  ona uyar). ↻ başka öneri verir, "Sembol" kapatılabilir, **Kullan** parola ve
  "tekrar" kutularına yazar. Parola bu bilgisayarda üretilir.
- Ayarlar → Carl Vault → "Tarayıcıda doldurma" ile tamamen kapatılabilir
  (sayfa içi düğme ve kaydetme sorusu da kaybolur).
- Eklenti güncellenince Chromium tabanlı tarayıcılarda (Chrome, Edge, Helium)
  uzantılar sayfasında CarlUI kartındaki ↻ (yeniden yükle) düğmesine basın.
- Not: Bilgisayarda kötü amaçlı bir program çalışıyorsa, kasa açıkken hiçbir
  parola yöneticisi tam koruma sağlayamaz.

## Passkey (Carl Vault)
- Bir site passkey oluşturmak istediğinde Carl Vault öne gelir ve "Passkey
  kaydedilsin mi?" diye sorar. **Passkey kaydet** derseniz anahtar kasada
  şifreli saklanır (kasa kilitliyse önce kilidi açarsınız). Aynı site ve
  kullanıcı adıyla kayıt varsa passkey ona eklenir, yoksa yeni giriş kaydı açılır.
- Girişte site passkey isterse kasa bu siteye ait passkey'leri listeler;
  **Giriş yap** ile imzalanır. Kasada bu siteye passkey yoksa hiçbir şey
  sorulmaz.
- **Tarayıcıya bırak**, Carl Vault'un kapalı olması ya da sitenin desteklenmeyen
  bir algoritma istemesi durumunda tarayıcının kendi passkey penceresi açılır.
- Sitenin hangi adrese ait olduğu sayfanın söylediğine göre değil, tarayıcının
  bildirdiği sekme adresine göre denetlenir; yalnızca https (ya da localhost).
- Listede passkey'i olan kayıtlarda mor **Passkey** etiketi görünür; kaydı
  düzenlerken passkey'i kaldırabilirsiniz.

## E-posta kodları (Gmail)
Site girişte e-postana kod yollayınca kod kutusunun yanında **Vault: 123456**
çıkar; basınca kod yazılır. Kod kendiliğinden yazılmaz.

- Kasa açık olmalı. Kilitliyse düğme **Carl Vault kilitli** der; basınca kasa
  öne gelir, kilidi açınca kod çıkar.
- Yalnızca kod kutusu görünürken ve son 15 dakikada gelen postalara bakılır.
  Gmail'e yalnızca okuma izniyle bağlanılır; posta içeriği kaydedilmez, bağlantı
  anahtarı kasanın içinde şifreli durur.
- Birden çok kod varsa önce sayfanın sitesinden gelen, sonra en yeni gösterilir.
  Düğmenin üzerine gelince gönderen görünür.
- **Masaüstü uygulamaları (Steam, Epic…):** Adanın **Vault** düğmesiyle giriş
  yaptıktan sonra 4 dakika, ya da pencere başlığı kod istiyorsa ("Steam Guard",
  "Doğrulama"…) ada kasaya kod sorar. Kod gelince düğme **Kod 123456** olur;
  önce kod kutusuna tıkla, sonra düğmeye bas, kod harf harf yazılır. Uygulamanın
  sitesinden gelen posta (Steam → steampowered.com) öne alınır. Ayarlar → Carl
  Vault → "Uygulamalarda doldurma" kapalıysa çıkmaz. Kasa kapalıyken ada kasayı
  açmaz.

**Bir kez kurulum (yaklaşık 5 dakika).** Google, Gmail'i okuyan her uygulamanın
kendi OAuth istemcisi olmasını ister; bu istemci senin Google hesabında olur:

1. https://console.cloud.google.com adresinde yeni bir proje oluştur.
2. **API'ler ve Hizmetler → Kitaplık**'ta **Gmail API**'yi bul, **Etkinleştir**'e bas.
3. **OAuth izin ekranı**'nda (Google Auth Platform) kullanıcı türü **Harici**
   seç, uygulama adı ve e-posta adresini gir.
4. **Kitle (Audience)** bölümünde **Uygulamayı yayınla**'ya bas (**Yayında /
   In production**). Test modunda kalırsa Google bağlantıyı 7 günde bir düşürür.
   Uygulama doğrulanmamış kalır; bu yalnızca senin kullanımın için sorun değildir.
5. **İstemciler → İstemci oluştur**, tür **Masaüstü uygulaması**. Çıkan
   **İstemci kimliği** ve **İstemci sırrı**'nı kopyala.
6. Carl Vault → **Güvenlik → E-posta kodları (Gmail)** bölümüne ikisini yapıştır,
   **Gmail'i bağla**'ya bas. Tarayıcıda hesabını seç. "Google bu uygulamayı
   doğrulamadı" uyarısında **Gelişmiş → (uygulama adı) sayfasına git**'e bas,
   Gmail okuma iznini onayla. Sekme "Gmail bağlandı" deyince kapatabilirsin.

Bağlantıyı **Bağlantıyı kaldır** ile silersin; izin Google tarafında da geri
alınır. Ayarlar → Carl Vault → "Tarayıcıda doldurma" kapalıysa kod düğmesi de
çıkmaz.

## İndirmeler: ne yapar?
- **İndirme yöneticisi açıkken:** Tarayıcıda bir indirme başlayınca tarayıcıdaki
  indirme hemen iptal edilir; onay vermeden hiçbir şey inmez. Ada aşağı doğru
  "İndirme bilgisi" kartıyla açılır ve dosya adı, boyutu, kaynağı ve kayıt yeri
  görünür. Kart siz karar verene dek bekler; tam ekrandayken çıkınca açılır. Dört
  seçenek vardır:
  - **İndir:** CarlUI indirir; yüzde ve hız adada görünür.
  - **Farklı kaydet…:** Önce kayıt yeri seçilir.
  - **Tarayıcıya bırak:** İndirme tarayıcıda baştan başlar. Tek kullanımlık
    bağlantılarda ya da form gönderip dosya üreten sitelerde bu çalışmayabilir.
  - **İptal:** Hiçbir şey inmez.
- **İndirme yöneticisi kapalıyken** (Ayarlar → Arama): Eklenti hiçbir indirmeye
  karışmaz. Yalnızca tarayıcının kendi indirmelerinin yüzdesini ve hızını adaya
  bildirir.
- **CarlUI çalışmıyorken:** Hiçbir şey yapmaz.

Eklenti yalnızca bu bilgisayardaki `127.0.0.1:47321` adresiyle konuşur.
Oturum isteyen indirmeler (ör. Google Drive) CarlUI'dan da inebilsin diye o
sitenin çerezleri yalnızca bu yerel adrese, yalnızca o indirme için gönderilir.

## Kurulum
**Chrome / Edge / Brave / Opera**
1. Adres çubuğuna `chrome://extensions` yazın (Edge'de `edge://extensions`).
2. **Geliştirici modu**nu açın.
3. **Paketlenmemiş öğe yükle** düğmesine basın ve bu klasörü seçin:
   `extension\carlui-downloads`

**Firefox**
1. `about:debugging#/runtime/this-firefox` adresini açın.
2. **Geçici Eklenti Yükle** düğmesine basın ve bu klasördeki `manifest.json`
   dosyasını seçin.
3. Firefox kapanınca bu yükleme silinir. Kalıcı kurulum için eklentinin
   imzalanması gerekir (aşağıda).

**Firefox — kalıcı kurulum (imzalı)**
1. https://addons.mozilla.org/developers/ adresinde Mozilla hesabıyla oturum açın.
2. **Yeni Eklenti Gönder** → dağıtım olarak **Kendim (On your own)** seçin.
   Eklenti mağazada listelenmez; yalnızca imzalanır.
3. `extension\carlui-downloads-1.1.0.zip` dosyasını yükleyin. Otomatik
   denetimden geçince imzalı `.xpi` birkaç dakika içinde indirilebilir.
4. Firefox'ta `about:addons` → dişli → **Dosyadan eklenti yükle…** ile `.xpi`
   dosyasını seçin. Bu kurulum kalıcıdır.
