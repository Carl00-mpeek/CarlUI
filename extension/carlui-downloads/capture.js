// Firefox: indirme tarayıcıda hiç başlamadan yakalanır (IDM'in Firefox
// eklentisinin yaptığı gibi). Yanıtın başlıkları geldiğinde (gövde daha
// inmeden) bunun bir dosya olduğu anlaşılırsa istek bekletilir, CarlUI'ya
// sorulur; indirme yöneticisi açıksa istek iptal edilir: tarayıcının indirme
// listesine hiçbir şey düşmez, sayfa yerinde kalır. Dosya CarlUI adasına
// "İndirme bilgisi" kartı olarak gider; CarlUI'ya tarayıcının bu istekte
// gerçekten gönderdiği çerezler verilir (Google Drive gibi oturuma bağlı
// indirmeler için).
//
// Firefox MV3'te arka plan sayfası uyutulabilir; uyandığında indirme
// yöneticisinin açık olup olmadığı bilinmez. Bu yüzden karar eski bilgiye göre
// verilmez: her dosya yanıtında CarlUI'ya sorulur (yerel adres, birkaç ms),
// istek yanıt gelene dek tutulur.
//
// Chrome'un MV3'ünde engelleyen webRequest yok; orada background.js'deki
// onCreated yolu (başlayan indirmeyi hemen durdurma) çalışır.
// background.js'deki API, ping, allowed ve offerDownload burada da kullanılır.

const FILE_TYPES =
  /^application\/(octet-stream|force-download|download|zip|x-zip(-compressed)?|x-rar(-compressed)?|vnd\.rar|x-7z-compressed|x-tar|gzip|x-gzip|x-bzip2|x-xz|zstd|x-msdownload|x-msi|x-ms-installer|x-dosexec|x-executable|vnd\.microsoft\.portable-executable|x-iso9660-image|x-apple-diskimage|java-archive|vnd\.android\.package-archive|x-bittorrent|x-compressed|x-lzh-compressed|x-cab|vnd\.ms-cab-compressed)$/i;

// Sunucu türü yanlış/genel verdiğinde uzantıdan tanınan dosyalar.
const FILE_EXT =
  /\.(zip|rar|7z|tar|gz|tgz|bz2|xz|zst|cab|exe|msi|msix|appx|iso|img|dmg|apk|jar|torrent|bin|r\d\d|z\d\d|part\d+\.rar)$/i;

// Gösterilen içerik: bunlar uzantıya bakılmadan sayfa sayılır.
const PAGE_TYPES = /^(text\/html|application\/xhtml\+xml|application\/json|text\/css|text\/javascript|application\/javascript|image\/|video\/|audio\/)/i;

// İstek kimliği → tarayıcının gönderdiği Cookie başlığı (yanıt gelene dek).
const sentCookies = new Map();

function headerOf(list, name) {
  const h = list?.find((x) => x.name.toLowerCase() === name);
  return h ? String(h.value ?? "") : "";
}

function urlName(url) {
  try {
    return decodeURIComponent(new URL(url).pathname.split("/").pop() || "");
  } catch {
    return "";
  }
}

// Dosya mı, sayfa mı: `attachment`, tarayıcının gösteremeyeceği tür ya da
// genel bir türle gelen bilinen dosya uzantısı.
function isFile(d, name) {
  if (d.method !== "GET" || d.statusCode < 200 || d.statusCode >= 300) return false;
  if (/^\s*attachment/i.test(headerOf(d.responseHeaders, "content-disposition"))) return true;
  const type = headerOf(d.responseHeaders, "content-type").split(";")[0].trim();
  if (FILE_TYPES.test(type)) return true;
  if (PAGE_TYPES.test(type)) return false;
  return FILE_EXT.test(name || urlName(d.url));
}

// `filename*=UTF-8''…` ya da `filename="…"`; CarlUI adı yine sunucudan doğrular.
function dispositionName(v) {
  const star = /filename\*\s*=\s*[^']*'[^']*'([^;]+)/i.exec(v);
  if (star) {
    try {
      return decodeURIComponent(star[1].trim().replace(/^"|"$/g, ""));
    } catch {}
  }
  const plain = /filename\s*=\s*("([^"]*)"|[^;]+)/i.exec(v);
  return plain ? (plain[2] ?? plain[1]).trim() : "";
}

function captureSetup() {
  const wr = API.webRequest;
  if (!wr?.onHeadersReceived) return;
  // "other": Firefox'ta `<a download>` gibi bazı indirmeler bu türle gelir.
  const filter = { urls: ["http://*/*", "https://*/*"], types: ["main_frame", "sub_frame", "object", "other"] };
  try {
    wr.onBeforeSendHeaders.addListener(
      (d) => {
        const c = headerOf(d.requestHeaders, "cookie");
        if (c) sentCookies.set(d.requestId, c);
      },
      filter,
      ["requestHeaders"],
    );
    wr.onHeadersReceived.addListener(onHeaders, filter, ["blocking", "responseHeaders"]);
    const done = (d) => sentCookies.delete(d.requestId);
    wr.onCompleted.addListener(done, filter);
    wr.onErrorOccurred.addListener(done, filter);
  } catch {
    // Engelleyen webRequest yok (Chrome MV3): onCreated yolu çalışır.
  }
}

function onHeaders(d) {
  const cookies = sentCookies.get(d.requestId) ?? "";
  sentCookies.delete(d.requestId);
  if (d.tabId < 0 && !d.originUrl) return {}; // eklentinin/tarayıcının kendi isteği
  if (allowed.has(d.url)) return {};
  const name = dispositionName(headerOf(d.responseHeaders, "content-disposition"));
  if (!isFile(d, name)) return {};
  const size = Number(headerOf(d.responseHeaders, "content-length")) || 0;
  const referrer = d.originUrl || d.documentUrl || "";
  // Yanıt gövdesi CarlUI cevap verene dek akmaz; tarayıcı hiçbir şey indirmez.
  return ping().then(
    (p) => {
      if (!p || !p.enabled) return {}; // CarlUI kapalı / yönetici kapalı: tarayıcı indirsin
      offerDownload(d.url, name || urlName(d.url), size, referrer, cookies);
      return { cancel: true };
    },
    () => ({}),
  );
}

captureSetup();
