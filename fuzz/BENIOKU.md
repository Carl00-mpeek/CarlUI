# Bulanıklaştırma (fuzz)

Dışarıdan gelen veriyi (dosyalar, e-postalar, başka süreçlerin mesajları)
okuyan ayrıştırıcılar için iki katman var.

## 1. Kararlı Rust'ta bozma testleri (`cargo test` ile, CI'da her gönderimde)

Örnek girdilerden binlerce bozuk girdi türetirler. Tohum sabit olduğu için
CI'da her seferinde aynı sonucu verirler.

| Yer | Kapsam |
| --- | --- |
| `crates/carlui-vault/tests/fuzz_smoke.rs` | Kasa: içe aktarma dosyaları, otpauth, `.carlvault` yedeği, site eşleştirme, e-posta kodu okuyucu (`mail`) |
| `crates/carlui-office/src/fuzz_smoke.rs` | Office: xlsx, xls, csv, docx, pptx, PDF; zip, XML, formül ve sayı biçimi. Zip içindeki XML parçaları ayrı ayrı bozulur |
| `crates/carlui-photos/src/fallback.rs` (`mutated_inputs_never_panic`) | Fotoğraflar: DDS ve JPEG XL yedek çözücüleri |
| `crates/carlui-tray/src/host.rs` (`random_bytes_never_panic`) | Tepsi: başka süreçlerden `WM_COPYDATA` ile gelen ikon mesajları |

Daha uzun tarama:

```powershell
$env:CARLUI_FUZZ_ROUNDS = "200000"
cargo test --workspace --release fuzz
```

## 2. Bu klasör (`fuzz/`): libFuzzer ile kapsam güdümlü bulanıklaştırma

Daha derin arar, ama nightly ister ve çalışma alanının dışında durur.

```powershell
rustup toolchain install nightly
cargo install cargo-fuzz
cargo +nightly fuzz run import -- -max_total_time=600
```

Hedefler:

- `import`: CSV/JSON/otpauth dosyaları
- `otp`: otpauth ve Google Authenticator adresleri
- `backup`: `.carlvault` yedeği
- `site`: otomatik doldurma ve passkey adres eşleştirmesi; yabancı alana passkey izni verilmediği de denetlenir
- `mail`: Gmail yanıtı, HTML gövde ve gönderen adresinden kod okuma
- `photos`: DDS ve JPEG XL çözücüleri; çıkan resmin boyut sınırına uyduğu da denetlenir
- `office_files`: Office dosyasının kendisi (zip, xls, PDF); her okuyucu aynı baytları dener
- `office_parts`: xlsx/docx/pptx içindeki XML parçaları; ilk bayt örnek dosyayı ve parçayı seçer, zip yeniden kurulur
- `office_text`: formül, XML, CSV, tarih ve sayı biçimi ayrıştırıcıları

Office hedefleri ve kararlı Rust'taki `fuzz_smoke` aynı örnekleri ve okuyucu
çağrılarını kullanır: `crates/carlui-office/src/fuzzing.rs`.

Windows'ta cargo-fuzz için MSVC ve AddressSanitizer gerekir (Visual Studio'nun
"C++ AddressSanitizer" bileşeni). MinGW `g++` ile libfuzzer-sys derlenmez. Sorun
çıkarsa WSL içinde de çalışır.

### CI'da haftalık tarama

`.github/workflows/fuzz.yml` her pazar (03:00 UTC) dokuz hedefin her birini
ayrı işte 10 dakika çalıştırır; Actions → Fuzz → "Run workflow" ile elle de
başlatılabilir ve süre seçilebilir. Bulunan girdiler önbellekte tutulur, yani
tarama hafta hafta derinleşir. CI temizleyicisiz çalışır
(`--sanitizer none`): runner'daki MSVC AddressSanitizer DLL'i Rust'ın
libFuzzer'ıyla uyumsuz. Panik, zaman aşımı ve bellek patlaması yine yakalanır.

Bir iş kırmızıysa: işin "Artifacts" bölümünden `fuzz-<hedef>` dosyasını indir,
`cargo +nightly fuzz run <hedef> <dosya>` ile yerelde tekrarla.

Bir çökme bulunursa girdiyi küçült (`cargo +nightly fuzz tmin <hedef> <dosya>`),
ilgili modüle birim testi olarak ekle, sonra düzelt.

## Bulunanlar

- `Totp::parse`, 10. baytı çok baytlı bir karakterin ortasına düşen girdide
  panikliyordu (kasa çöküyordu). Düzeltildi, birim testi eklendi.
- Office sayı biçimi: kapanmayan köşeli ayraçlı bir biçim (ör. `#,##0 [$TL`)
  Excel dosyasını açarken uygulamayı düşürüyordu. Tarih biçiminde de aynı
  hata vardı. Ayrıca eksi tarihte gün adı dizinin dışına taşıyordu. Düzeltildi,
  birim testi eklendi.
- Tepsi: başka bir süreçten gelen kısa ikon mesajı, gelen baytın dışından
  (~1 KB) okunuyordu. Artık yalnızca gelen kadarı okunuyor.
