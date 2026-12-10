// CarlUI İndirmeler: indirme yöneticisi gibi çalışır. Tarayıcıda başlayan indirme
// anında iptal edilir (tarayıcının indirme balonu da gizlenir) ve CarlUI adasına
// "İndirme bilgisi" kartı olarak sorulur; CarlUI karar beklerken dosyayı arka planda
// indirmeye başlar, reddedilirse siler. Karar
// ne olursa olsun tarayıcıda başka bir şey yapılmaz. Sağ tık menüsündeki "CarlUI
// ile indir" bağlantıyı, resmi ya da videoyu aynı karta gönderir (bkz. menu.js). CarlUI çalışmıyorsa ya da
// indirme yöneticisi kapalıysa hiçbir şeye dokunmaz; o durumda tarayıcının kendi
// indirmelerinin ilerlemesini adaya bildirir.
//
// Yalnızca bu bilgisayardaki 127.0.0.1:47321 adresine konuşur. Çerezler,
// oturum gerektiren indirmeler (ör. Google Drive) CarlUI'dan da inebilsin diye
// yalnızca o adrese ve yalnızca o indirme için gönderilir.

const API = globalThis.browser ?? globalThis.chrome;
const BASE = "http://127.0.0.1:47321";
const HDR = { "Content-Type": "application/json", "X-CarlUI": "1" };

async function raw(path, body, timeoutMs, token) {
  const ctl = new AbortController();
  const t = timeoutMs ? setTimeout(() => ctl.abort(), timeoutMs) : 0;
  try {
    const res = await fetch(BASE + path, {
      method: body === undefined ? "GET" : "POST",
      headers: token ? { ...HDR, "X-CarlUI": token } : HDR,
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: ctl.signal,
    });
    return res.ok ? await res.json() : null;
  } catch {
    return null;
  } finally {
    clearTimeout(t);
  }
}

// Eşleştirme: CarlUI kasa isteklerini yalnızca kullanıcının onayladığı
// eklentiden kabul eder. İlk kasa isteğinde CarlUI onay sorar, verdiği
// belirteç burada saklanır ve sonraki isteklerde gönderilir.
async function savedToken() {
  try {
    return (await API.storage.local.get("carluiToken")).carluiToken || "";
  } catch {
    return "";
  }
}

// Kasada Gmail bağlı mı (son bilinen). Kasa kapalıyken bilinemez; bağlı olduğu
// biliniyorsa kod kutusunda "Carl Vault kilitli" çıksın, basınca kasa açılsın.
async function mailcode(url, since) {
  const r = await call("/vault/mailcode", { url, since }, 5000);
  try {
    if (r && (r.ok || r.locked)) await API.storage.local.set({ carluiMail: true });
    else if (r && !r.closed && !r.pair && !r.off && !r.fallback) await API.storage.local.set({ carluiMail: false });
    else if ((!r || r.closed) && (await API.storage.local.get("carluiMail")).carluiMail) return { ok: false, locked: true };
  } catch {}
  return r;
}

let pairing = null;
function pair() {
  pairing ??= raw("/vault/pair", {}, 0, "")
    .then(async (r) => {
      if (!r || !r.token) return "";
      await API.storage.local.set({ carluiToken: r.token });
      return r.token;
    })
    .finally(() => (pairing = null));
  return pairing;
}

async function call(path, body, timeoutMs) {
  if (!path.startsWith("/vault/")) return raw(path, body, timeoutMs, "");
  let r = await raw(path, body, timeoutMs, await savedToken());
  if (r && r.pair) {
    const token = await pair();
    if (token) r = await raw(path, body, timeoutMs, token);
  }
  return r;
}

// "Tarayıcıya bırak" ile yeniden başlatılan adresler: bir kez daha sorulmaz.
// Chromium `byExtensionId` alanını onCreated'da doldurmuyor, ona güvenilemez.
const allowed = new Set();

// İndirme yöneticisi açık mı (son /ping). Açık bilindiğinde indirme hiç
// beklemeden tarayıcıdan alınır; tarayıcı dosyayı göstermez, indirmez.
let managerOn = null;

async function ping() {
  const p = await call("/ping", undefined, 800);
  managerOn = !!(p && p.enabled);
  if (p && (p.lang === "tr" || p.lang === "en")) lang = p.lang;
  browserUi(!managerOn);
  return p;
}

// Chrome'un indirme balonu/çubuğu: CarlUI indirirken gizli (Firefox'ta yok).
function browserUi(on) {
  try { API.downloads.setUiOptions?.({ enabled: on })?.catch?.(() => {}); } catch {}
}

// Tarayıcıya kalan indirmenin bekletilen "dosya adı" adımı (Chrome): kayıt
// penceresi CarlUI kararından önce açılmasın diye tutulur.
const held = new Map();

function release(id) {
  const suggest = held.get(id);
  held.delete(id);
  try { suggest?.(); } catch {}
}

API.downloads.onDeterminingFilename?.addListener((item, suggest) => {
  const url = item.finalUrl || item.url || "";
  if (managerOn !== true || !/^https?:/i.test(url) || allowed.has(item.url) || allowed.has(url)) return false;
  held.set(item.id, suggest);
  // Bir şey ters giderse indirme sonsuza dek takılı kalmasın.
  setTimeout(() => release(item.id), 15000);
  return true;
});

ping();

API.downloads.onCreated.addListener(async (item) => {
  const url = item.finalUrl || item.url || "";
  // blob:/data: adresleri yalnızca tarayıcıda anlamlı; onlara karışma.
  if (!/^https?:/i.test(url) || item.byExtensionId || item.state !== "in_progress") {
    browserUi(true);
    return;
  }
  if (allowed.delete(item.url) || allowed.delete(url)) {
    watchProgress();
    return;
  }

  if (managerOn === true) {
    // Yönetici açık: hiç beklemeden al. Sonra doğrula; az önce kapandıysa
    // indirme tarayıcıda yeniden başlatılır.
    const stopped = stop(item);
    const p = await ping();
    await stopped;
    if (!p || !p.enabled) return toBrowser(url);
  } else {
    // Bilinmiyor: önce dur, sor. CarlUI ya da yönetici kapalıysa kaldığı yerden sürer.
    const paused = API.downloads.pause(item.id).catch(() => {});
    const p = await ping();
    await paused;
    if (!p || !p.enabled) {
      release(item.id);
      try { await API.downloads.resume(item.id); } catch {}
      watchProgress();
      return;
    }
    await stop(item);
  }

  const size = item.totalBytes > 0 ? item.totalBytes : item.fileSize > 0 ? item.fileSize : 0;
  await offerDownload(url, item.filename || "", size, item.referrer || "");
});

// İndirmeyi CarlUI adasına "İndirme bilgisi" kartı olarak sorar (çerezler yalnızca
// bu indirme için yerel adrese gider) ve karar gelene dek bekler.
// `sent`: tarayıcının bu istekte gönderdiği Cookie başlığı (capture.js); yoksa
// çerez deposundan toplanır.
async function offerDownload(url, filename, size, referrer, sent) {
  let cookies = sent || "";
  if (!cookies) {
    try {
      const list = await API.cookies.getAll({ url });
      cookies = list.map((c) => `${c.name}=${c.value}`).join("; ");
    } catch {}
  }

  const offer = await call("/offer", { v: 2, url, filename, size, referrer, cookies, ua: navigator.userAgent }, 10000);

  // Kart açılamadıysa (CarlUI az önce kapandı) karar soran kimse yok: CarlUI
  // kapalıyken olduğu gibi tarayıcı indirir.
  const action = offer?.id ? await decision(offer.id) : (offer?.action ?? "browser");
  if (action === "browser") await toBrowser(url);
}

// İndirmeyi tarayıcıda yeniden başlatır (bu kez sorulmaz, balon görünür).
async function toBrowser(url) {
  allowed.add(url);
  browserUi(true);
  try {
    await API.downloads.download({ url });
  } catch {
    allowed.delete(url);
  }
}

// Tarayıcıdaki indirmeyi durdurur ve listeden siler. Küçük dosya iptalden önce
// bitmiş olabilir; onaysız dosya kalmasın diye o da silinir.
async function stop(item) {
  try { await API.downloads.cancel(item.id); } catch {}
  held.delete(item.id);
  try {
    const [d] = await API.downloads.search({ id: item.id });
    if (d?.state === "complete") await API.downloads.removeFile(item.id);
  } catch {}
  try { await API.downloads.erase({ id: item.id }); } catch {}
}

// Karar gelene dek sorar; kart süresiz bekleyebilir. Tarayıcı 30 sn'den uzun süren
// isteği olan servis çalışanını kapatır: istekler kısa tutulur, API çağrısı da
// çalışanı ayakta tutar. CarlUI kapanırsa onay yoktur, indirme başlatılmaz.
async function decision(id) {
  for (;;) {
    try { await API.runtime.getPlatformInfo(); } catch {}
    const r = await call("/offer/wait", { id }, 25000);
    if (!r) return "cancel";
    if (r.action !== "wait") return r.action;
  }
}

// Tarayıcının kendi indirmeleri: saniyede bir adaya ilerleme bildir.
let watching = false;
const last = new Map();

async function watchProgress() {
  if (watching) return;
  watching = true;
  try {
    for (;;) {
      const list = await API.downloads.search({ state: "in_progress" });
      const active = list.filter((d) => !d.paused);
      if (active.length === 0) break;
      const now = Date.now();
      const items = active.map((d) => {
        const prev = last.get(d.id);
        const speed = prev ? Math.max(0, ((d.bytesReceived - prev.got) * 1000) / Math.max(1, now - prev.at)) : 0;
        last.set(d.id, { got: d.bytesReceived, at: now });
        return { name: d.filename || d.url, got: d.bytesReceived, total: d.totalBytes > 0 ? d.totalBytes : 0, speed };
      });
      if (!(await call("/progress", { items }, 800))) break; // CarlUI kapandı
      await new Promise((r) => setTimeout(r, 1000));
    }
  } finally {
    watching = false;
    last.clear();
  }
}

// Arayüz dili: CarlUI'de Ayarlar'da seçilen dil (/ping bildirir). CarlUI
// kapalıysa tarayıcının dili. Sayfa ve açılır pencere de buradan öğrenir.
let lang = /^tr\b/i.test(navigator.language || "") ? "tr" : "en";
const L = (tr, en) => (lang === "tr" ? tr : en);

async function currentLang() {
  const p = await call("/ping", undefined, 800);
  if (p && (p.lang === "tr" || p.lang === "en")) lang = p.lang;
  return { lang };
}

API.downloads.onChanged.addListener((d) => {
  if (d.state || d.paused) watchProgress();
});

// Sayfa içi "Carl Vault" düğmesi (content.js). Adres sayfanın söylediği değil,
// tarayıcının bildirdiği sekme adresidir; yalnızca ana çerçeve.
//
// Gönderilen giriş/kayıt formu (content.js "vault-capture"): kullanıcı adı ve
// parola yalnızca burada, bellekte ve sekme başına en çok 3 dk tutulur; sayfa
// geri almaz. Kasa "yeni" ya da "parola değişmiş" derse sayfa (form sonrası
// açılan sayfa da) "Kaydedilsin mi?" sorar; kasaya ancak "Kaydet"e basılınca
// yazılır. Aynısı kasada varsa hiçbir şey sorulmaz.
const PENDING_MS = 180000;
const pending = new Map(); // sekme → { url, user, password, signup, at, check }

function forget(tab) {
  const p = pending.get(tab);
  if (p) p.password = p.user = "";
  pending.delete(tab);
}

function capture(tab, url, msg) {
  const user = String(msg.user || "").slice(0, 1024);
  const password = String(msg.password || "").slice(0, 1024);
  if (!password) return Promise.resolve({ show: false });
  const old = pending.get(tab);
  if (old && old.url === url && old.user === user && old.password === password) return old.check;
  forget(tab);
  const p = { url, user, password, signup: !!msg.signup, at: Date.now() };
  p.check = call("/vault/save", { url, user, password, commit: false }, 5000).then((r) => {
    // Kasa kapalı/kilitli: durumu bilinemez; yalnızca kayıt formunda sorulur.
    const status = !r ? "closed" : r.locked ? "locked" : r.ok ? r.status : "";
    if (r?.off || status === "same" || !status || ((status === "closed" || status === "locked") && !p.signup)) {
      if (pending.get(tab) === p) forget(tab);
      return { show: false };
    }
    p.status = status;
    p.name = (r && r.name) || "";
    return info(p);
  });
  pending.set(tab, p);
  setTimeout(() => pending.get(tab) === p && forget(tab), PENDING_MS);
  return p.check;
}

// Kasa kilitliyken önerilecek ad ("accounts.google.com" → "Google").
function siteName(host) {
  const l = host.split(".");
  if (l.length < 2 || /^[\d.]+$/.test(host)) return host;
  const two = l.length >= 3 && l.at(-1).length === 2 && ["com", "co", "org", "net", "gov", "edu", "ac", "gen", "web", "bel"].includes(l.at(-2));
  const n = two ? l.at(-3) : l.at(-2);
  return n.charAt(0).toUpperCase() + n.slice(1);
}

// Sayfaya giden bilgi: parola yok.
function info(p) {
  let site = "";
  try {
    site = new URL(p.url).hostname.replace(/^www\./, "");
  } catch {}
  return { show: true, status: p.status, site, user: p.user, name: p.name || siteName(site) };
}

async function save(tab, name) {
  const p = pending.get(tab);
  if (!p || Date.now() - p.at > PENDING_MS) return { ok: false, gone: true, message: L("Süre doldu.", "Timed out.") };
  const r = await call("/vault/save", { url: p.url, user: p.user, password: p.password, commit: true, name: String(name || "").slice(0, 120) }, 5000);
  // Kasa kilitli/öne gelmiş ya da kapalı: bilgi kilit açılana dek bekler.
  if (!r || r.locked || (!r.ok && !r.status)) return r ? { ...r, retry: true } : { ok: false, closed: true, retry: true };
  forget(tab);
  return r;
}

// Passkey (passkey-page.js → passkey-relay.js): sayfanın verdiği alanlar
// kırpılır; köken olarak tarayıcının bildirdiği sekme adresi gider. CarlUI
// kapalıysa ya da kasa karşılamazsa yanıt "fallback": sayfa tarayıcının kendi
// passkey akışını kullanır. Onay kasada beklenir (en çok ~2 dk).
function passkey(url, msg) {
  const d = msg.data && typeof msg.data === "object" ? msg.data : {};
  const s = (v, n) => String(v ?? "").slice(0, n);
  const list = (a) => (Array.isArray(a) ? a.slice(0, 32).map((x) => s(x, 344)) : []);
  const common = { origin: url, rp_id: s(d.rp_id, 253), challenge: s(d.challenge, 1400) };
  const body =
    msg.kind === "create"
      ? {
          op: "create",
          ...common,
          rp_name: s(d.rp_name, 256),
          user_name: s(d.user_name, 256),
          user_display: s(d.user_display, 256),
          user_id: s(d.user_id, 128),
          algs: Array.isArray(d.algs) ? d.algs.slice(0, 16).filter(Number.isInteger) : [],
          exclude: list(d.exclude),
        }
      : { op: "get", ...common, allow: list(d.allow) };
  return call("/vault/passkey", body, 130000).then((r) => r ?? { ok: false, fallback: true });
}

API.tabs?.onRemoved?.addListener((tab) => forget(tab));

API.runtime.onMessage.addListener((msg, sender, reply) => {
  if (!sender.tab || sender.frameId !== 0 || !/^https?:/i.test(sender.url || "")) return false;
  const url = sender.url;
  const tab = sender.tab.id;
  const run =
    msg.op === "vault-find" ? call("/vault/find", { url }, 5000)
    : msg.op === "vault-fill" ? call("/vault/fill", { url, id: String(msg.id || "") }, 5000)
    : msg.op === "vault-open" ? call("/vault/open", {}, 15000)
    : msg.op === "vault-mailcode" ? mailcode(url, Number(msg.since) || 0)
    : msg.op === "vault-capture" ? capture(tab, url, msg)
    : msg.op === "vault-pending" ? (pending.get(tab)?.check ?? Promise.resolve({ show: false }))
    : msg.op === "vault-save" ? save(tab, msg.name)
    : msg.op === "vault-passkey" ? passkey(url, msg)
    : msg.op === "lang" ? currentLang()
    : msg.op === "vault-dismiss" ? Promise.resolve((forget(tab), { ok: true }))
    : null;
  if (!run) return false;
  run.then((r) => reply(r ?? { ok: false, closed: true, message: L("CarlUI çalışmıyor.", "CarlUI isn't running.") }));
  return true;
});

// Chrome tek servis çalışanı dosyası yükler; Firefox listedeki dosyaları sırayla yükler.
if (typeof importScripts === "function") importScripts("menu.js", "capture.js");
