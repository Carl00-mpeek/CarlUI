## Türkçe

**CarlUI 1.5.1: 2FA kodunu kendiliğinden girme, yuvarlak pencere köşeleri.**

**Yeni**
- **2FA kodu otomatik:** Kasadaki bir kayıtta 2FA anahtarı (TOTP) varsa, o siteye ya da uygulamaya giriş yaparken kod kutusunun yanında "Vault: 123456" çıkar. Basınca o anki kod yazılır; Gmail beklenmez, kod panoya konmaz. Aynı sitede birden çok 2FA'lı hesap varsa az önce giriş bilgisi verilen hesabın kodu seçilir.
- **Pencere köşeleri ve kenar boşluğu (Windows 10):** Ayarlar → Araçlar → Köşeler ve boşluk. Köşe yarıçapı 0-20 px, uygulamaya özel yarıçap ve hariç tutma listesi; ekran kenarına boşluk bırakılabilir. Kapanışta ve onarımda her şey eski haline döner.

**Güvenlik**
- Kasa anahtarları artık kilitli bellekte tutulur; sayfa dosyasına ya da çökme dökümüne düşmez.
- Office dosya okuyucusu bozuk dosyalara karşı sınandı; tarih biçiminde bir taşma düzeltildi.

---

## English

**CarlUI 1.5.1: Automatic 2FA codes, rounded window corners.**

**New**
- **Automatic 2FA codes:** if a vault item has a 2FA key (TOTP), "Vault: 123456" shows up next to the code box when you sign in to that site or app. Clicking it types the current code; no waiting for Gmail, and the code never touches the clipboard. If a site has several accounts with 2FA, the code of the account you just filled is used.
- **Window corners and screen gap (Windows 10):** Settings → Tools → Corners and gaps. Corner radius 0-20 px, per-app radius and an exclusion list; a gap can be left around the screen edges. Everything is restored on exit and repair.

**Security**
- Vault keys are now kept in locked memory, so they never end up in the page file or a crash dump.
- The Office file reader was fuzz-tested against broken files; an overflow in date formatting was fixed.
