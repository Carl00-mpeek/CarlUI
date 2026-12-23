// E-posta kodu düğmesi. Sayfada tek kullanımlık kod kutusu görününce
// (autocomplete="one-time-code", "doğrulama kodu" gibi adlar ya da tek
// haneli kutu dizisi) arka plan birkaç saniyede bir Carl Vault'a sorar; kasa
// bağlı Gmail'de son dakikalarda gelen kodu bulursa kutunun yanında
// "Vault: 123456" çıkar. Sayfanın sitesine ait kayıtta 2FA anahtarı (TOTP)
// varsa kasa postayı beklemeden o anki kodu verir (`totp`); kod her
// soruşta tazelenir ve 2FA istediği belli olan boş kutuya kendiliğinden
// yazılır (bkz. `autoFill`). E-posta kodu yalnızca düğmeye basınca yazılır.
// Kasa kilitliyse "Carl Vault kilitli" çıkar; basınca kasa öne gelir.
// Düğme kapalı gölge DOM'dadır, sayfa içine erişemez.
// Başka siteden gömülü çerçevedeki (iframe) kod kutularına bilerek bakılmaz.

(() => {
  if (window.top !== window || window.__carlMailCode || location.hostname === "mail.google.com") return;
  window.__carlMailCode = true;

  const ask = (msg) =>
    new Promise((ok) => {
      try {
        if (globalThis.browser?.runtime) {
          browser.runtime.sendMessage(msg).then(ok, () => ok(null));
        } else {
          chrome.runtime.sendMessage(msg, (r) => ok(chrome.runtime.lastError ? null : r));
        }
      } catch {
        ok(null); // eklenti güncellendi/kapandı
      }
    });

  let lang = /^tr\b/i.test(navigator.language || "") ? "tr" : "en";
  const L = (tr, en) => (lang === "tr" ? tr : en);
  ask({ op: "lang" }).then((r) => {
    if (r && (r.lang === "tr" || r.lang === "en")) lang = r.lang;
  });

  const POLL_MS = 4000;
  const GIVE_UP_MS = 4 * 60 * 1000;
  // Kod kutusu görünmeden önce yollanmış postalar da sayılır (kasa da en çok 15 dk geriye bakar).
  const LOOKBACK_MS = 15 * 60 * 1000;

  const shown = (e) => e.getClientRects().length > 0 && getComputedStyle(e).visibility !== "hidden";
  const visible = (e) => !e.disabled && !e.readOnly && shown(e);
  const TYPES = ["text", "tel", "number", ""];
  const oneTime = (e) => /\bone-time-code\b/.test(e.autocomplete);

  // Kutunun adı. "mfaCode", "code_input" gibi bitişik adlar ayrı sözcükler
  // olarak da eklenir (ilk biçim durur: "e-mail" gibi kurallar ona bakar).
  function label(e) {
    const refs = (e.getAttribute("aria-labelledby") || "").split(/\s+/).filter(Boolean);
    const by = refs.map((id) => e.getRootNode().getElementById?.(id)?.textContent);
    const raw = rawLabel(e) + " " + plain([...by, e.title].join(" "));
    const words = raw.replace(/([a-z\d])([A-Z])/g, "$1 $2").replace(/([A-Z])([A-Z][a-z])/g, "$1 $2").replace(/[_\-[\].:]+/g, " ");
    return raw + " " + words;
  }
  // "İki", "GİRİŞ": düzenli ifadenin /i'si İ'yi i saymaz.
  const plain = (s) => s.replace(/İ/g, "i");
  const rawLabel = (e) => plain([e.name, e.id, e.placeholder, e.getAttribute("aria-label"), e.getAttribute("data-testid"), e.labels?.[0]?.textContent].join(" "));
  const CODE = /otp|one.?time|verif|doğrula|dogrula|onay ?kod|güvenlik ?kod|guvenlik ?kod|security.?code|sms.?code|e-?mail.?code|auth.?code|login.?code|giriş ?kod|\b2fa\b|\bmfa\b|passcode|\bpin\b|token|confirmation|\bcode\b|\bkod(u|unu)?\b/i;
  const NOT = /zip|postal|posta ?kod|promo|coupon|kupon|discount|indirim|captcha|card|kart|cvc|cvv|iban|search|ara\b|referral|davet|gift|hediye|country|ülke|area.?code|alan ?kod|\bdial\b|barcode|barkod|password|parola/i;
  // Bitişik adda yalnız "code", "pin" geçmesi yetmez ("lang_code"); kutunun
  // biçimi ya da çevresindeki yazı da kod istemeli.
  const WEAK = /\b(code|kod(u|unu)?|pin|token|2fa|mfa)\b/i;
  const PHONE = /phone|telefon|\btel\b/i;
  // "one-time password" kod kutusudur; "phone_otp" da öyle, ama "phone number" değil.
  function refused(l) {
    if (NOT.test(l.replace(/one.?time.?pass\w*|tek ?kullanımlık ?(şifre|parola)/gi, ""))) return true;
    return PHONE.test(l) && (!TOTP.test(l) || /number|numara/i.test(l));
  }

  // Kutunun biçimi tek başına kod kutusuna benziyor mu (6 haneli sayı).
  const OTHER = /user|kullanıcı|(first|last|full|sur).?name|\bisim|soyad|amount|tutar|quantity|adet|birth|doğum|\byear\b|\byıl\b|\bport\b/i;
  function shaped(e) {
    const max = e.maxLength;
    if (OTHER.test(label(e))) return false;
    if (max !== -1 && (max < 4 || max > 10)) return false;
    if (/\\d|\[0-9\]/.test(e.pattern) && /^[\d\s-]{4,9}$/.test(e.pattern.replace(/.*\{(\d+,)?([4-8])\}.*/, "0000$2"))) return true;
    if (/^([\d•·_xX#*○-]\s?){6,8}$/.test(e.placeholder.trim())) return true;
    return max !== -1 ? e.type !== "password" || e.inputMode === "numeric" : e.inputMode === "numeric" || e.type === "number";
  }

  // Çevresindeki yazı kod istiyor mu ("6 haneli kod", "verification code").
  const ASKS =
    /(\d|six|eight|four|altı|sekiz|dört)[ -]?(digit|hane|basamak)\S*\s(\S+\s){0,2}(code|kod)|(verification|security|log.?in|sign.?in|one.?time|authenticat\S*|confirmation|access|2fa|mfa) (code|passcode|password)|(doğrulama|güvenlik|onay|giriş|tek kullanımlık) (kod|şifre|parola)|authenticator|(two|2).?(factor|step)|\b2fa\b|(iki|çift) (faktör|adım|aşama)/i;

  // 2FA kodunun kendiliğinden yazılabileceği kutular: geniş CODE eşleşmesi
  // ("token adı", "pin"…) yetmez. E-posta/SMS/yedek kod isteyen kutu da olmaz.
  const TOTP = /otp|one.?time|\b2.?fa\b|\bmfa\b|two.?factor|(2|two).?step|authenticat(or|ion).?(app|code)|auth.?code|verif\w*.?(code|kod)|doğrulama ?kod|dogrulama ?kod|iki ?(faktör|adım|aşama)|güvenlik ?kod|security.?code|tek ?kullanımlık/i;
  const NOT_TOTP = /e-?mail|e-?posta|\bsms\b|backup|yedek|recovery|kurtarma/i;

  // "Enter the code we sent to …" gibi ekranlar e-posta/SMS kodu ister; kutunun
  // kendisinde bu yazmaz. "SMS ile gönder" gibi başka yol düğmeleri sayılmaz.
  const SENT = /\b(code|kod\w*)\b[^.!?]{0,60}(\bsent\b|gönder(di|ildi|ilen)|yolla(dı|ndı|nan))|(\bsent\b|gönder(di|ildi|ilen)|yolla(dı|ndı|nan))[^.!?]{0,80}\b(code|kod)|check your (e-?mail|inbox|phone)/i;
  const APP = /authenticat(or|ion).?app|doğrulama ?uygulama|kimlik ?doğrulayıcı/i;

  // Bu yazı varken doğrulayıcı uygulama kodu istenir; kod gönderildiği ya da
  // SMS/e-posta seçeneği yazıyorsa kendiliğinden yazılmaz, düğme çıkar.
  const AUTH = /authenticator|\bauthy\b|\b2.?fa\b|(two|2).?(factor|step)|(iki|çift) (faktör|adım|aşama)/i;

  // Üst öğe; açık gölge DOM'un dışına da çıkar.
  const parent = (e) => e.parentElement || e.getRootNode().host || null;

  // Kutuların çevresindeki yazı (başlık, açıklama).
  function around(box, max = 800) {
    let t = "";
    for (let e = parent(box), i = 0; e && i < 10; e = parent(e), i++) {
      const s = (e.innerText || "").trim();
      if (s.length > max) break;
      t = s;
    }
    return plain(t);
  }

  function wantsTotp(boxes, code) {
    if (boxes.some((b) => NOT_TOTP.test(label(b)))) return false;
    const near = around(boxes[0]);
    if (SENT.test(near) && !APP.test(near)) return false;
    if (boxes.length > 1) return sizes(boxes).reduce((a, n) => a + n, 0) === code.length;
    const l = label(boxes[0]);
    if (oneTime(boxes[0]) || TOTP.test(l)) return true;
    // Kutuda yalnızca "6 haneli kod" yazar, 2FA olduğunu çevresindeki yazı söyler
    // ("Check your authenticator app").
    const named = /\b(code|kod\w*)\b/i.test(l);
    if (APP.test(near)) return named || shaped(boxes[0]);
    return AUTH.test(near) && !NOT_TOTP.test(near) && (named || shaped(boxes[0]));
  }

  // Yanlış kod sayfayı yenilerse yazma döngüsüne girip hesabı kilitlemesin:
  // sekmede site başına 2 dakikada bir kez; arada düğme çıkar.
  const AUTO_KEY = "__carlVault2fa";
  const AUTO_GAP_MS = 2 * 60 * 1000;
  function autoAllowed() {
    try {
      if (Date.now() - Number(sessionStorage.getItem(AUTO_KEY) || 0) < AUTO_GAP_MS) return false;
      sessionStorage.setItem(AUTO_KEY, String(Date.now()));
      return true;
    } catch {
      return false; // depolama kapalı: sınır tutulamaz, düğme kalsın
    }
  }

  // Kullanıcı başka bir kutuya yazıyorsa odağı elinden alınmaz.
  function typingElsewhere(boxes) {
    let a = document.activeElement;
    while (a?.shadowRoot?.activeElement) a = a.shadowRoot.activeElement;
    return !!a && !boxes.includes(a) && (a.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(a.tagName)) && !!a.value;
  }

  function autoFill(boxes, r) {
    if (!r.totp || !r.same_site || boxes.some((b) => b.value || !b.isConnected || !shown(b)) || !visible(boxes[0])) return false;
    if (!wantsTotp(boxes, r.code) || typingElsewhere(boxes) || !autoAllowed()) return false;
    fill(boxes, r.code);
    return true;
  }

  // Bölünmüş kutular: 4–8 tane tek haneli kutu ya da iki yarım (3+3, 4+4),
  // yakın bir üst öğede. maxlength=1 yoksa (ör. Spotify; bazı siteler
  // yapıştırılabilsin diye hiç yazmaz ya da 6 yazar) kutular dar, eşit ve aynı
  // satırda olmalı, kod kutusu olduğu adından ya da çevresinden anlaşılmalı.
  // İlki doldurulana dek ötekileri kapalı tutan siteler için yalnız ilki açık olsa yeter.
  const ONE_MAX_W = 90;
  const width = (e) => e.getBoundingClientRect().width;
  const sizes = (boxes) => (boxes.length === 2 ? boxes.map((b) => b.maxLength) : boxes.map(() => 1));

  function sameRow(group) {
    const r = group[0].getBoundingClientRect();
    return group.every((e) => Math.abs(e.getBoundingClientRect().top - r.top) < r.height && Math.abs(width(e) - r.width) <= 4);
  }
  const asksCode = (group) => !group.some((e) => refused(label(e))) && (group.some((e) => oneTime(e) || TOTP.test(label(e))) || ASKS.test(around(group[0], 400)));

  function groupOf(cells, count, good) {
    for (const first of cells) {
      if (!visible(first)) continue;
      const ups = [];
      for (let up = parent(first), i = 0; up && i < 6; up = parent(up), i++) ups.push(up);
      for (const up of ups) {
        const group = cells.filter((e) => {
          for (let p = e; p; p = parent(p)) if (p === up) return true;
          return false;
        });
        if (group.length < count[0]) continue;
        if (group.length <= count[1] && group[0] === first && good(group)) return group;
        break;
      }
    }
    return null;
  }

  function digitBoxes(inputs) {
    const free = inputs.filter((e) => TYPES.includes(e.type) || e.type === "password");
    // Kod yapıştırılabilsin diye ilki 6, ötekiler 1 haneli olabilir.
    const mixed = (g) => g[0].maxLength === g.length && g.slice(1).every((e) => e.maxLength === 1) && sameRow(g);
    return (
      groupOf(free.filter((e) => e.maxLength === 1 || (e.maxLength <= 8 && e.maxLength >= 4 && width(e) <= ONE_MAX_W)), [4, 8], mixed) ||
      groupOf(free.filter((e) => e.maxLength === 1), [4, 8], () => true) ||
      groupOf(free.filter((e) => oneTime(e) && width(e) <= ONE_MAX_W), [4, 8], sameRow) ||
      groupOf(free.filter((e) => width(e) <= ONE_MAX_W && e.value.length <= 1), [4, 8], (g) => sameRow(g) && asksCode(g)) ||
      groupOf(free.filter((e) => e.maxLength === 3 || e.maxLength === 4), [2, 2], (g) => g[0].maxLength === g[1].maxLength && sameRow(g) && asksCode(g))
    );
  }

  // Sayfadaki kutular; web bileşenlerinin açık gölge DOM'undakiler de.
  const watched = new WeakSet();
  function allInputs(from = document, out = [], deep = 0) {
    out.push(...from.querySelectorAll("input"));
    if (deep > 5) return out;
    for (const e of from.querySelectorAll("*")) {
      if (!e.shadowRoot || !e.localName.includes("-")) continue;
      if (!watched.has(e.shadowRoot)) {
        watched.add(e.shadowRoot);
        watcher.observe(e.shadowRoot, WATCH);
      }
      allInputs(e.shadowRoot, out, deep + 1);
    }
    return out;
  }

  // `sure`: kod kutusu olduğu belli; değilse daha iyisi çıkınca ona geçilir.
  function findTarget() {
    const all = allInputs().filter((e) => shown(e) && !done.has(e));
    // Önce dizi: dizideki kutular da "one-time-code" olabilir, ilki tek kutu sanılmasın.
    const boxes = digitBoxes(all);
    if (boxes) return { boxes, sure: true };
    const inputs = all.filter(visible);
    const otp = inputs.find(oneTime);
    if (otp) return { boxes: [otp], sure: true };
    const texts = inputs.filter((e) => TYPES.includes(e.type) && !refused(label(e)));
    const fits = (e) => e.maxLength === -1 || (e.maxLength >= 4 && e.maxLength <= 10) || e.inputMode === "numeric";
    const asked = (e) => ASKS.test(around(e, 400));
    const sure =
      texts.find((e) => fits(e) && TOTP.test(label(e))) ||
      // Kodu parola gibi gizleyen kutu.
      inputs.find((e) => e.type === "password" && shaped(e) && TOTP.test(label(e)) && !refused(label(e))) ||
      // Adından anlaşılmıyor: biçimi ve çevresindeki yazı birlikte söyler.
      texts.find((e) => shaped(e) && !PHONE.test(label(e)) && asked(e));
    if (sure) return { boxes: [sure], sure: true };
    const one = texts.find((e) => fits(e) && (CODE.test(rawLabel(e)) || (WEAK.test(label(e)) && (shaped(e) || asked(e)))));
    return one ? { boxes: [one], sure: false } : null;
  }

  function setValue(e, v) {
    const proto = e instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    const setter = Object.getOwnPropertyDescriptor(proto, "value").set;
    e.focus();
    setter.call(e, v);
    e.dispatchEvent(new InputEvent("input", { bubbles: true, composed: true, data: v, inputType: "insertText" }));
    e.dispatchEvent(new Event("change", { bubbles: true }));
  }

  const pause = (ms) => new Promise((ok) => setTimeout(ok, ms));

  // Yapıştırma: kendi yapıştırma kodu olan siteler haneleri kendisi dağıtır.
  function paste(e, code) {
    try {
      const data = new DataTransfer();
      data.setData("text/plain", code); // Firefox bunu değil, data/dataType çiftini okur
      e.focus();
      e.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, cancelable: true, composed: true, clipboardData: data, data: code, dataType: "text/plain" }));
    } catch {}
  }

  // Kutunun `pattern`'i boşluklu ya da tireli yazım istiyorsa ona uyulur ("123 456").
  function spelled(e, code) {
    if (!e.pattern) return code;
    try {
      const re = new RegExp(`^(?:${e.pattern})$`);
      const half = code.length / 2;
      return [code, ...[" ", "-"].map((s) => code.slice(0, half) + s + code.slice(half))].find((c) => re.test(c)) || code;
    } catch {
      return code;
    }
  }

  const bare = (s) => s.replace(/[\s-]/g, "");
  const open = (boxes) => boxes.every((b) => b.isConnected && shown(b)) && visible(boxes[0]);

  async function fill(boxes, code) {
    let at = 0;
    const parts = boxes.length === 1 ? [spelled(boxes[0], code)] : sizes(boxes).map((n) => code.slice(at, (at += n)));
    const want = bare(parts.join(""));
    // Sayfa (ör. React) her haneden sonra durumunu yenilesin; ara verilmezse
    // sonraki hane öncekini siler.
    let stuck = false;
    for (let i = 0; i < parts.length && parts[i]; i++) {
      // Sonraki kutu ancak öncekinden sonra açılıyorsa kısa süre beklenir.
      for (let n = 0; n < 20 && boxes[i].isConnected && !visible(boxes[i]); n++) await pause(15);
      if (!boxes[i].isConnected || !visible(boxes[i])) return; // sayfa ilerledi
      setValue(boxes[i], parts[i]);
      stuck ||= boxes[i].value !== "";
      if (boxes.length > 1) await pause(15);
    }
    const now = () => bare(boxes.map((b) => b.value).join(""));
    if (now() === want) return;
    await pause(60);
    // Yazılan haneler sonradan silindiyse sayfa kodu almış olabilir; yanlış kod
    // sayılıp hesap kilitlenmesin diye ikinci kez yazılmaz.
    if (now() === want || !open(boxes) || (stuck && !now())) return;
    paste(boxes[0], code);
    await pause(60);
    if (boxes.length === 1 || now() === want || !open(boxes) || boxes[0].maxLength === 1) return;
    // Bu da tutmadı: kodun tamamı ilk kutuya yazılır, sayfa dağıtır.
    setValue(boxes[0], code);
  }

  // --- Düğme ---------------------------------------------------------------
  const host = document.createElement("carl-vault-code");
  host.style.cssText = "all:initial;position:absolute;z-index:2147483647;top:0;left:0;display:none";
  const root = host.attachShadow({ mode: "closed" });
  root.innerHTML = `
<style>
  * { box-sizing: border-box; font: 600 12px/1 "Segoe UI", system-ui, sans-serif; }
  .pill { display: flex; align-items: center; gap: 5px; height: 24px; padding: 0 9px 0 6px; border: 0; border-radius: 12px;
    background: #b06ce6; color: #fff; cursor: pointer; box-shadow: 0 1px 4px rgba(0,0,0,.25); white-space: nowrap; }
  .pill:hover { background: #9b55d6; }
  .pill:focus-visible { outline: 2px solid #fff; outline-offset: -3px; }
  .pill svg { width: 14px; height: 14px; flex: none; }
  .pill.off { background: #4a4452; }
  .code { font-variant-numeric: tabular-nums; letter-spacing: .5px; }
  @media (prefers-color-scheme: light) {
    .pill { background: #7a2fc0; }
    .pill:hover { background: #6a25ad; }
    .pill.off { background: #6b6578; }
  }
</style>
<button class="pill">
  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6"><rect x="1.8" y="3.3" width="12.4" height="9.4" rx="1.4"/><path d="m2.4 4.2 5.6 4.4 5.6-4.4"/></svg>
  <span class="text"></span>
</button>`;
  const pill = root.querySelector(".pill");
  const text = root.querySelector(".text");

  let pending = 0;
  const WATCH = { childList: true, subtree: true, attributes: true, attributeFilter: ["style", "class", "hidden", "autocomplete", "disabled"] };
  const watcher = new MutationObserver((list) => {
    if (list.every((m) => m.target === host)) return;
    clearTimeout(pending);
    pending = setTimeout(scan, 400);
  });

  let target = null; // { boxes, sure }
  let offer = null; // { code } ya da { locked: true }
  let since = 0;
  let started = 0;
  let timer = 0;
  let busy = false;
  // Kilitliyken düğmeye basıldı: kilit açılınca (bu zamana dek) gelen kod
  // ikinci bir basış beklemeden yazılır.
  let armed = 0;
  const used = new Set(); // bu sayfada yazılmış kodlar tekrar önerilmez
  const done = new WeakSet(); // bırakılan kutular yeniden izlenmez
  let off = ""; // Gmail bağlı değil / CarlUI yok: bu adreste artık sorulmaz (sayfa yenilenmeden adres değişebilir)

  function place() {
    const a = target?.boxes[target.boxes.length - 1];
    if (!offer || !a || !a.isConnected || !shown(a)) {
      host.style.display = "none";
      return;
    }
    const first = target.boxes[0].getBoundingClientRect();
    const r = a.getBoundingClientRect();
    const w = pill.offsetWidth || 110;
    // Tek kutuda içinde sağda; kısa kutu ya da kutu dizisinde hemen altında.
    const inside = target.boxes.length === 1 && r.width > w + 90 && r.height >= 26;
    const x = inside ? r.right - w - 6 : first.left;
    const y = inside ? r.top + (r.height - 24) / 2 : r.bottom + 4;
    host.style.left = `${Math.round(x + scrollX)}px`;
    host.style.top = `${Math.round(y + scrollY)}px`;
    host.style.display = "block";
  }

  function show(o) {
    offer = o;
    if (!o) {
      host.style.display = "none";
      return;
    }
    if (!host.isConnected) document.documentElement.appendChild(host);
    pill.classList.toggle("off", !!o.locked);
    if (o.locked) {
      text.textContent = armed > Date.now() ? L("Carl Vault'ta kilidi aç…", "Unlock in Carl Vault…") : L("Carl Vault kilitli", "Carl Vault is locked");
      pill.title = L("Kasayı aç; e-postadaki kod burada çıkar", "Unlock the vault; the code from your email shows up here");
    } else {
      text.innerHTML = "";
      text.append("Vault: ");
      const c = document.createElement("span");
      c.className = "code";
      c.textContent = o.code;
      text.append(c);
      const from = o.from ? ` · ${o.from}` : "";
      pill.title = (o.totp ? L("2FA kodu", "2FA code") : o.sameSite ? L("Bu sitenin postası", "Email from this site") : L("E-postadaki kod", "Code from your email")) + from;
    }
    place();
  }

  function stop(forGood) {
    if (forGood) off = location.href;
    target?.boxes.forEach((b) => done.add(b));
    clearTimeout(timer);
    timer = 0;
    target = null;
    show(null);
  }

  async function poll() {
    timer = 0;
    if (!target || busy) return;
    const a = target.boxes[0];
    if (!a.isConnected || !visible(a) || Date.now() - started > GIVE_UP_MS) return stop();
    // Kullanıcı kodu kendisi yazdıysa sormayı bırak.
    const typed = target.boxes.map((b) => b.value).join("");
    if (typed.length >= 4 && !used.has(typed)) return stop();
    if (document.visibilityState === "visible" && document.hasFocus()) {
      busy = true;
      const r = await ask({ op: "vault-mailcode", since });
      busy = false;
      if (!target) return;
      // Kasa kapalıysa ya da istek bir an reddedildiyse (tarayıcı önde değil)
      // sormaya devam edilir; Gmail bağlıysa arka plan bunu "kilitli" yapar.
      if (r && r.locked) show({ locked: true });
      else if (!r || r.closed) show(null);
      else if (r.pair || r.fallback || r.off) return stop(true); // eklenti bağlı değil ya da doldurma kapalı
      else if (r.ok && r.code && !used.has(r.code) && r.same_site && armed > Date.now()) {
        armed = 0;
        used.add(r.code);
        fill(target.boxes, r.code);
        return stop();
      } else if (r.ok && r.code && !used.has(r.code) && autoFill(target.boxes, r)) {
        used.add(r.code);
        return stop();
      } else if (r.ok && r.code && !used.has(r.code)) show({ code: r.code, from: r.from || "", sameSite: !!r.same_site, totp: !!r.totp });
      else if (r.ok) show(null);
      else return stop(true); // Gmail bağlı değil, doldurma kapalı …
    }
    timer = setTimeout(poll, armed > Date.now() ? 1000 : POLL_MS);
  }

  function scan() {
    const alive = target && target.boxes[0].isConnected && visible(target.boxes[0]);
    if (alive && target.sure) return place();
    if (off === location.href) return;
    const t = findTarget();
    if (alive && !(t?.sure && t.boxes[0] !== target.boxes[0])) return place();
    if (!t) return target && stop();
    show(null);
    target = t;
    started = Date.now();
    since = started - LOOKBACK_MS;
    clearTimeout(timer);
    poll();
  }

  pill.addEventListener("mousedown", (e) => e.preventDefault()); // odak kutuda kalsın
  pill.addEventListener("click", async (e) => {
    if (!e.isTrusted || !offer || !target) return;
    e.preventDefault();
    e.stopPropagation();
    if (offer.locked) {
      armed = Date.now() + 2 * 60 * 1000;
      started = Date.now();
      show({ locked: true });
      await ask({ op: "vault-open" });
      clearTimeout(timer);
      poll();
      return;
    }
    const code = offer.code;
    used.add(code);
    fill(target.boxes, code);
    stop();
  });

  watcher.observe(document.documentElement, WATCH);
  addEventListener("scroll", place, { passive: true, capture: true });
  addEventListener("resize", place, { passive: true });
  document.addEventListener("focusin", () => setTimeout(scan, 50), true);
  scan();
})();
