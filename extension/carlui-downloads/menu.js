// Sağ tık menüsü: bağlantıda, resimde, videoda ya da seste "CarlUI ile indir".
// Adres doğrudan bir dosyaysa (resim, mp4, bağlantı) CarlUI adasındaki
// "İndirme bilgisi" kartına gider. Akışla oynatılan videolarda (YouTube,
// Instagram Reels) tarayıcı yalnızca blob: adresi verir; o durumda sayfanın
// adresi gönderilir ve CarlUI onu indirebiliyorsa indirir.
// background.js'deki API, ping ve offerDownload burada da kullanılır.

const MENU = API.contextMenus ?? API.menus;
const MENU_ID = "carlui-download";

function menuTitle() {
  return API.i18n.getMessage("download") || "Download with CarlUI";
}

function menuSetup() {
  if (!MENU) return;
  try {
    MENU.removeAll(() => {
      MENU.create({ id: MENU_ID, title: menuTitle(), contexts: ["link", "image", "video", "audio"] }, () => void API.runtime.lastError);
    });
  } catch {}
}

API.runtime.onInstalled?.addListener(menuSetup);
API.runtime.onStartup?.addListener(menuSetup);
menuSetup();

// Tıklanan öğenin indirilecek adresi: önce ortamın kendisi, sonra bağlantı.
function pickUrl(info) {
  for (const u of [info.srcUrl, info.linkUrl]) {
    if (u && /^https?:/i.test(u)) return { url: u, stream: false };
  }
  // blob:/data: — akış. Sayfanın adresi gider.
  return info.pageUrl && /^https?:/i.test(info.pageUrl) ? { url: info.pageUrl, stream: true } : null;
}

MENU?.onClicked.addListener(async (info, tab) => {
  if (info.menuItemId !== MENU_ID) return;
  const pick = pickUrl(info);
  if (!pick) return;
  const p = await ping();
  // CarlUI kapalıysa tarayıcı kendisi indirsin (akış adresi indirilemez).
  if (!p) {
    if (!pick.stream) await toBrowser(pick.url);
    return;
  }
  const referrer = info.pageUrl || tab?.url || "";
  if (pick.stream) {
    await call("/offer/page", { url: pick.url, kind: info.mediaType || "video" }, 5000);
    return;
  }
  await offerDownload(pick.url, "", 0, referrer);
});
