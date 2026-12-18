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

  const visible = (e) => !e.disabled && !e.readOnly && e.getClientRects().length > 0 && getComputedStyle(e).visibility !== "hidden";
  const label = (e) => [e.name, e.id, e.placeholder, e.getAttribute("aria-label"), e.getAttribute("data-testid"), e.labels?.[0]?.textContent].join(" ");
  const CODE = /otp|one.?time|verif|doğrula|dogrula|onay ?kod|güvenlik ?kod|guvenlik ?kod|security.?code|sms.?code|e-?mail.?code|auth.?code|login.?code|giriş ?kod|\b2fa\b|\bmfa\b|passcode|\bpin\b|token|confirmation|\bcode\b|\bkod(u|unu)?\b/i;
  const NOT = /zip|postal|posta ?kod|promo|coupon|kupon|discount|indirim|captcha|card|kart|cvc|cvv|iban|phone|telefon|tel\b|search|ara\b|referral|davet|gift|hediye/i;

  // 2FA kodunun kendiliğinden yazılabileceği kutular: geniş CODE eşleşmesi
  // ("token adı", "pin"…) yetmez. E-posta/SMS/yedek kod isteyen kutu da olmaz.
  const TOTP = /otp|one.?time|\b2.?fa\b|\bmfa\b|two.?factor|(2|two).?step|authenticat(or|ion).?(app|code)|auth.?code|verif\w*.?(code|kod)|doğrulama ?kod|dogrulama ?kod|iki ?(faktör|adım|aşama)|güvenlik ?kod|security.?code/i;
  const NOT_TOTP = /e-?mail|e-?posta|\bsms\b|backup|yedek|recovery|kurtarma/i;

  // "Enter the code we sent to …" gibi ekranlar e-posta/SMS kodu ister; kutunun
  // kendisinde bu yazmaz. "SMS ile gönder" gibi başka yol düğmeleri sayılmaz.
  const SENT = /\b(code|kod\w*)\b[^.!?]{0,60}(\bsent\b|gönder(di|ildi|ilen)|yolla(dı|ndı|nan))|(\bsent\b|gönder(di|ildi|ilen)|yolla(dı|ndı|nan))[^.!?]{0,80}\b(code|kod)|check your (e-?mail|inbox|phone)/i;
  const APP = /authenticat(or|ion).?app|doğrulama ?uygulama|kimlik ?doğrulayıcı/i;

  // Kutuların çevresindeki yazı (başlık, açıklama).
  function around(box) {
    let t = "";
    for (let e = box.parentElement, i = 0; e && i < 10; e = e.parentElement, i++) {
      const s = (e.innerText || "").trim();
      if (s.length > 800) break;
      t = s;
    }
    return t;
  }

  function wantsTotp(boxes, code) {
    if (boxes.some((b) => NOT_TOTP.test(label(b)))) return false;
    const near = around(boxes[0]);
    if (SENT.test(near) && !APP.test(near)) return false;
    if (boxes.length > 1) return boxes.length === code.length;
    const l = label(boxes[0]);
    if (boxes[0].autocomplete === "one-time-code" || TOTP.test(l)) return true;
    // Kutuda yalnızca "6 haneli kod" yazar, 2FA olduğunu çevresindeki yazı söyler
    // ("Check your authenticator app").
    return APP.test(near) && /\b(code|kod\w*)\b/i.test(l);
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
    const a = document.activeElement;
    return !!a && !boxes.includes(a) && (a.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(a.tagName)) && !!a.value;
  }

  function autoFill(boxes, r) {
    if (!r.totp || !r.same_site || boxes.some((b) => b.value || !b.isConnected || !visible(b))) return false;
    if (!wantsTotp(boxes, r.code) || typingElsewhere(boxes) || !autoAllowed()) return false;
    fill(boxes, r.code);
    return true;
  }

  // Tek haneli kutu dizisi (ör. 6 ayrı kutu): yakın bir üst öğede, 4–8 tane.
  // Bazı siteler (ör. Spotify) maxlength koymaz, her kutuya "one-time-code"
  // yazar; bunlar dar ve aynı satırda olmalı.
  function digitBoxes(inputs) {
    const ones = inputs.filter(
      (e) =>
        ["text", "tel", "number", "password", ""].includes(e.type) &&
        (e.maxLength === 1 || (e.autocomplete === "one-time-code" && e.getBoundingClientRect().width <= 90)),
    );
    for (const first of ones) {
      for (let up = first.parentElement, i = 0; up && i < 5; up = up.parentElement, i++) {
        const group = ones.filter((e) => up.contains(e));
        if (group.length < 4) continue;
        if (group.length > 8) break;
        const r = first.getBoundingClientRect();
        if (group.every((e) => e.maxLength === 1 || Math.abs(e.getBoundingClientRect().top - r.top) < r.height)) return group;
        break;
      }
    }
    return null;
  }

  function findTarget() {
    const inputs = [...document.querySelectorAll("input")].filter((e) => visible(e) && !done.has(e));
    // Önce dizi: dizideki kutular da "one-time-code" olabilir, ilki tek kutu sanılmasın.
    const boxes = digitBoxes(inputs);
    if (boxes) return { boxes };
    const otp = inputs.find((e) => e.autocomplete === "one-time-code");
    if (otp) return { boxes: [otp] };
    const one = inputs.find((e) => {
      if (!["text", "tel", "number", ""].includes(e.type)) return false;
      const l = label(e);
      if (NOT.test(l) || !CODE.test(l)) return false;
      const max = e.maxLength;
      return max === -1 || (max >= 4 && max <= 10) || e.inputMode === "numeric";
    });
    return one ? { boxes: [one] } : null;
  }

  function setValue(e, v) {
    const proto = e instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    const setter = Object.getOwnPropertyDescriptor(proto, "value").set;
    e.focus();
    setter.call(e, v);
    e.dispatchEvent(new InputEvent("input", { bubbles: true, data: v, inputType: "insertText" }));
    e.dispatchEvent(new Event("change", { bubbles: true }));
  }

  const pause = (ms) => new Promise((ok) => setTimeout(ok, ms));

  async function fill(boxes, code) {
    if (boxes.length === 1) {
      setValue(boxes[0], code);
      return;
    }
    const want = code.slice(0, boxes.length);
    // Sayfa (ör. React) her haneden sonra durumunu yenilesin; ara verilmezse
    // sonraki hane öncekini siler.
    for (let i = 0; i < want.length; i++) {
      if (!boxes[i].isConnected) return; // sayfa ilerledi
      setValue(boxes[i], want[i]);
      await pause(15);
    }
    await pause(60);
    const now = boxes.map((b) => b.value.trim()).join("");
    if (now === want || boxes.some((b) => b.maxLength === 1 || !b.isConnected || !visible(b))) return;
    // Tutmadı: kodun tamamı ilk kutuya yapıştırılmış gibi yazılır, sayfa dağıtır.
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

  let target = null; // { boxes }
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
    if (!offer || !a || !a.isConnected || !visible(a)) {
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
    if (target && target.boxes[0].isConnected && visible(target.boxes[0])) return place();
    if (off === location.href) return;
    const t = findTarget();
    if (!t) return target && stop();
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

  let pending = 0;
  new MutationObserver((list) => {
    if (list.every((m) => m.target === host)) return;
    clearTimeout(pending);
    pending = setTimeout(scan, 400);
  }).observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ["style", "class", "hidden", "autocomplete"] });
  addEventListener("scroll", place, { passive: true, capture: true });
  addEventListener("resize", place, { passive: true });
  document.addEventListener("focusin", () => setTimeout(scan, 50), true);
  scan();
})();
