## Türkçe

**CarlUI 1.7.5: 2FA kodları sitelere kendiliğinden yazılıyor.**

**Yenilikler**
- **Otomatik 2FA:** Anahtarı Carl Vault'ta olan 2FA kodu, sitenin boş kod kutusuna kendiliğinden yazılıyor. QR'dan eklediğin, adresi olmayan 2FA kaydı da aynı addaki giriş kaydıyla eşleşiyor. İstersen 2FA kaydının yeni **Adres** alanına siteyi yazabilirsin.
- **Mozilla hesabı:** Firefox'un eklenti çalıştırmadığı accounts.firefox.com sayfasında kod kutusunun içinde CarlUI'nin kendi **Kod** düğmesi çıkıyor; basınca kod yazılıyor.

**Düzeltmeler**
- **Spotify:** Altı ayrı kutulu kod ekranı tanınıyor, yalnızca HTML olarak gelen e-postadaki kod da bulunuyor.
- **Steam ve Discord:** Vault düğmesi artık QR kodun üstüne gelmiyor, parola kutusunun içinde duruyor.
- **Vault ve Kod düğmeleri:** Adında "giriş" ya da "2FA" geçen sohbet ve belgelerde yanlışlıkla çıkmıyor.

Otomatik 2FA ve Spotify düzeltmesi için tarayıcı eklentisinin 1.9.0 sürümü gerekir. Chrome ve Edge'de CarlUI'yi güncelledikten sonra eklentiler sayfasında CarlUI eklentisini yeniden yükle. Firefox'ta 1.9.0 eklenti mağazasına gelince geçerli olur.

---

## English

**CarlUI 1.7.5: 2FA codes are typed into websites for you.**

**New**
- **Automatic 2FA:** When the key is in Carl Vault, the 2FA code is typed into the site's empty code box for you. A 2FA item added from a QR code, with no address, is matched to the sign-in item with the same name. You can also enter the site in the 2FA item's new **Website** field.
- **Mozilla account:** Firefox doesn't run extensions on accounts.firefox.com, so CarlUI shows its own **Code** button inside the code box there. Click it to type the code.

**Fixed**
- **Spotify:** The code screen with six separate boxes is recognized, and codes in HTML-only emails are found.
- **Steam and Discord:** The Vault button no longer covers the QR code; it sits inside the password box.
- **Vault and Code buttons:** They no longer appear by mistake in chats and documents with words like "sign in" or "2FA" in the title.

Automatic 2FA and the Spotify code screen need version 1.9.0 of the browser extension. In Chrome and Edge, update CarlUI, then reload the CarlUI extension on the extensions page. In Firefox, this applies once 1.9.0 reaches the add-on store.
