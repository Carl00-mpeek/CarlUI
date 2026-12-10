// Firefox: indirme tarayıcıda hiç başlamadan yakalanır. Yanıtın başlıkları
// geldiğinde (gövde daha inmeden) bunun bir dosya olduğu anlaşılırsa istek
// iptal edilir: tarayıcının indirme listesine hiçbir şey düşmez, sayfa yerinde
// kalır. Dosya CarlUI adasına "İndirme bilgisi" kartı olarak gider; CarlUI'ya
// tarayıcının bu istekte gerçekten gönderdiği çerezler verilir (Google Drive
// gibi oturuma bağlı indirmeler için).
//
// Chrome'un MV3'ünde engelleyen webRequest yok; orada background.js'deki
// onCreated yolu (başlayan indirmeyi hemen durdurma) çalışır.
// background.js'deki API, managerOn, allowed ve offerDownload burada da kullanılır.

const FILE_TYPES =
  /^application\/(octet-stream|force-download|download|zip|x-zip(-compressed)?|x-rar(-compressed)?|vnd\.rar|x-7z-compressed|x-tar|gzip|x-gzip|x-bzip2|x-xz|zstd|x-msdownload|x-msi|x-ms-installer|x-dosexec|x-executable|vnd\.microsoft\.portable-executable|x-iso9660-image|x-apple-diskimage|java-archive|vnd\.android\.package-archive|x-bittorrent)$/i;

// İstek kimliği → tarayıcının gönderdiği Cookie başlığı (yanıt gelene dek).
const sentCookies = new Map();

function headerOf(list, name) {
  const h = list?.find((x) => x.name.toLowerCase() === name);
  return h ? String(h.value ?? "") : "";
}

// Dosya mı, sayfa mı: `attachment` ya da tarayıcının gösteremeyeceği tür.
function isFile(d) {
  if (d.method !== "GET" || d.statusCode < 200 || d.statusCode >= 300) return false;
  if (/^\s*attachment/i.test(headerOf(d.responseHeaders, "content-disposition"))) return true;
  return FILE_TYPES.test(headerOf(d.responseHeaders, "content-type").split(";")[0].trim());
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
  const filter = { urls: ["http://*/*", "https://*/*"], types: ["main_frame", "sub_frame"] };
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
  if (managerOn !== true || !isFile(d) || allowed.has(d.url)) return {};
  const name = dispositionName(headerOf(d.responseHeaders, "content-disposition"));
  const size = Number(headerOf(d.responseHeaders, "content-length")) || 0;
  offerDownload(d.url, name, size, d.originUrl || d.documentUrl || "", cookies);
  return { cancel: true };
}

captureSetup();
