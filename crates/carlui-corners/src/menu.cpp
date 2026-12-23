// Windows 10'un sağ tık menüsünde seçili satırı ve sorulardaki düğmeleri CarlUI'ninki gibi çizer;
// explorer.exe içinde çalışır.
// Masaüstü ve Gezgin menülerini shell32 ile ExplorerFrame kendisi çizer: DrawThemeBackground, parça 14.
// Düğmeleri (Evet, Hayır) comctl32 çizer: "Button" teması, parça 1.
// Yalnız bu üçünün işleve giden adresini değiştirir. Renk temanındır, burada yalnız biçim verilir.
#include <windows.h>
#include <delayimp.h>
#include <uxtheme.h>
#include <psapi.h>
#include <cmath>
#include <cstring>

// Ölçüler carlui-ui/src/glassmenu.rs ile aynı (96 DPI'da px): yanlardan PAD, üstten ve alttan 1, corner::CONTROL.
static const float YAN = 5.0f, UST = 1.0f, YARICAP = 4.0f;
enum { DUGME = 1 }; // BP_PUSHBUTTON
enum { SATIR = 14, NORMAL = 1, SECILI = 2, SONUK = 3, SONUK_SECILI = 4 }; // MENU_POPUPITEM ve durumları

typedef HRESULT (WINAPI *Ciz)(HTHEME, HDC, int, int, const RECT*, const RECT*);
struct Yer { void** adres; void* eski; };

typedef HRESULT (WINAPI *Sinif)(HTHEME, LPWSTR, int);

static Ciz g_asil;
static Sinif g_sinif; // GetThemeClass; yoksa düğmelere dokunulmaz
static Yer g_yer[8];
static int g_sayi;
static volatile LONG g_acik;
static volatile LONG g_icerde; // şu an kancanın içinde olan çağrılar

static HWND MenuPenceresi(HDC dc) {
    HWND w = WindowFromDC(dc);
    wchar_t ad[16];
    return w && GetClassNameW(w, ad, 16) && !wcscmp(ad, L"#32768") ? w : nullptr;
}

// (x, y) pikselinin köşeleri yuvarlak dikdörtgenin içinde kalan payı.
static float Pay(float x, float y, float w, float h, float yan, float ust, float r) {
    float dx = fabsf(x - w / 2) - (w / 2 - yan - r), dy = fabsf(y - h / 2) - (h / 2 - ust - r);
    float dis = sqrtf(max(dx, 0.0f) * max(dx, 0.0f) + max(dy, 0.0f) * max(dy, 0.0f)) + min(max(dx, dy), 0.0f) - r;
    return min(max(0.5f - dis, 0.0f), 1.0f);
}

// Satırı bir seçili bir de seçisiz çizdirir, ikisini yuvarlak biçimle birleştirir. Yapamazsa false.
static bool Yuvarlak(HTHEME t, HDC dc, HWND menu, int durum, const RECT& r) {
    const int w = r.right - r.left, h = r.bottom - r.top;
    const float s = GetDpiForWindow(menu) / 96.0f;
    if (s <= 0 || w < 40 * s || h < 12 * s || w > 8192 || h > 1024 || (GetLayout(dc) & LAYOUT_RTL)) return false;
    HDC m = CreateCompatibleDC(dc);
    if (!m) return false;
    BITMAPINFO bi{};
    bi.bmiHeader = {sizeof(BITMAPINFOHEADER), w, -2 * h, 1, 32, BI_RGB};
    void* veri = nullptr;
    HBITMAP b = CreateDIBSection(m, &bi, DIB_RGB_COLORS, &veri, nullptr, 0);
    bool oldu = false;
    if (b) {
        HGDIOBJ once = SelectObject(m, b);
        RECT ust{0, 0, w, h}, alt{0, h, w, 2 * h};
        if (BitBlt(m, 0, 0, w, h, dc, r.left, r.top, SRCCOPY)
            && SUCCEEDED(g_asil(t, m, SATIR, durum == SECILI ? NORMAL : SONUK, &ust, nullptr))
            && BitBlt(m, 0, h, w, h, m, 0, 0, SRCCOPY)
            && SUCCEEDED(g_asil(t, m, SATIR, durum, &alt, nullptr))) {
            GdiFlush();
            BYTE* p = static_cast<BYTE*>(veri);
            BYTE* q = p + static_cast<size_t>(w) * h * 4;
            for (int y = 0; y < h; y++)
                for (int x = 0; x < w; x++, p += 4, q += 4) {
                    float k = Pay(x + 0.5f, y + 0.5f, static_cast<float>(w), static_cast<float>(h), YAN * s, UST * s, YARICAP * s);
                    for (int i = 0; i < 4; i++) p[i] = static_cast<BYTE>(p[i] + (q[i] - p[i]) * k + 0.5f);
                }
            oldu = BitBlt(dc, r.left, r.top, w, h, m, 0, 0, SRCCOPY);
        }
        SelectObject(m, once);
        DeleteObject(b);
    }
    DeleteDC(m);
    return oldu;
}

// Düğmeyi temaya çizdirir, zemin, kenar ve dolgu rengini oradan okuyup yuvarlak biçimde yeniden kurar.
// Beklenen düz görünümü bulamazsa false: tema kendi bildiği gibi çizer.
static bool YuvarlakDugme(HTHEME t, HDC dc, int durum, const RECT& r, const RECT* kirp) {
    const int w = r.right - r.left, h = r.bottom - r.top;
    const float s = GetDeviceCaps(dc, LOGPIXELSY) / 96.0f;
    if (s <= 0 || w < 12 * s || h < 12 * s || w > 4096 || h > 512 || (GetLayout(dc) & LAYOUT_RTL)) return false;
    HDC m = CreateCompatibleDC(dc);
    if (!m) return false;
    BITMAPINFO bi{};
    bi.bmiHeader = {sizeof(BITMAPINFOHEADER), w, -2 * h, 1, 32, BI_RGB};
    void* veri = nullptr;
    HBITMAP b = CreateDIBSection(m, &bi, DIB_RGB_COLORS, &veri, nullptr, 0);
    bool oldu = false;
    if (b) {
        HGDIOBJ once = SelectObject(m, b);
        RECT alt{0, h, w, 2 * h};
        if (BitBlt(m, 0, 0, w, h, dc, r.left, r.top, SRCCOPY) && BitBlt(m, 0, h, w, h, m, 0, 0, SRCCOPY)
            && SUCCEEDED(g_asil(t, m, DUGME, durum, &alt, nullptr))) {
            GdiFlush();
            DWORD* p = static_cast<DWORD*>(veri);
            const DWORD* q = p + static_cast<size_t>(w) * h;
            auto renk = [&](int y) { return q[static_cast<size_t>(y) * w + w / 2] & 0xFFFFFF; };
            int bos = 0, kalin = 1;
            while (bos < h / 4 && renk(bos) == (p[static_cast<size_t>(bos) * w + w / 2] & 0xFFFFFF)) bos++;
            while (bos + kalin < h / 3 && renk(bos + kalin) == renk(bos)) kalin++;
            const DWORD dolgu = q[static_cast<size_t>(h / 2) * w + w / 2], kenar = q[static_cast<size_t>(bos) * w + w / 2];
            if (bos < h / 4 && kalin <= 4 * s && renk(h / 3) == renk(h / 2) && renk(h - 1 - h / 3) == renk(h / 2)) {
                // corner.rs kuralı: kısa kenar 24'ten küçükse SMALL, 40'a kadar CONTROL, büyükse SURFACE.
                const float kisa = min(w, h) / s, yari = (kisa < 24 ? 3.0f : kisa <= 40 ? 4.0f : 5.0f) * s;
                const float gen = static_cast<float>(w), yuk = static_cast<float>(h), ic = static_cast<float>(bos + kalin);
                for (int y = 0; y < h; y++)
                    for (int x = 0; x < w; x++, p++) {
                        float d = Pay(x + 0.5f, y + 0.5f, gen, yuk, static_cast<float>(bos), static_cast<float>(bos), yari);
                        float i = Pay(x + 0.5f, y + 0.5f, gen, yuk, ic, ic, max(yari - kalin, 0.0f));
                        BYTE* c = reinterpret_cast<BYTE*>(p);
                        for (int k = 0; k < 4; k++) {
                            float v = c[k] + (reinterpret_cast<const BYTE*>(&kenar)[k] - c[k]) * d;
                            c[k] = static_cast<BYTE>(v + (reinterpret_cast<const BYTE*>(&dolgu)[k] - v) * i + 0.5f);
                        }
                    }
                int kayit = kirp ? SaveDC(dc) : 0;
                if (kirp) IntersectClipRect(dc, kirp->left, kirp->top, kirp->right, kirp->bottom);
                oldu = BitBlt(dc, r.left, r.top, w, h, m, 0, 0, SRCCOPY);
                if (kayit) RestoreDC(dc, kayit);
            }
        }
        SelectObject(m, once);
        DeleteObject(b);
    }
    DeleteDC(m);
    return oldu;
}

static bool DugmeTemasi(HTHEME t) {
    wchar_t ad[32]{};
    return g_sinif && SUCCEEDED(g_sinif(t, ad, 32)) && !_wcsicmp(ad, L"Button");
}

static HRESULT WINAPI Kanca(HTHEME t, HDC dc, int parca, int durum, const RECT* r, const RECT* kirp) {
    InterlockedIncrement(&g_icerde);
    HWND menu;
    HRESULT h = S_OK;
    if (g_acik && parca == DUGME && r && DugmeTemasi(t) && YuvarlakDugme(t, dc, durum, *r, kirp)) {
        InterlockedDecrement(&g_icerde);
        return h;
    }
    if (!(g_acik && parca == SATIR && (durum == SECILI || durum == SONUK_SECILI) && r && !kirp && (menu = MenuPenceresi(dc)) && Yuvarlak(t, dc, menu, durum, *r)))
        h = g_asil(t, dc, parca, durum, r, kirp);
    InterlockedDecrement(&g_icerde);
    return h;
}

static bool Yaz(void** adres, void* deger) {
    DWORD eski;
    if (!VirtualProtect(adres, sizeof(void*), PAGE_READWRITE, &eski)) return false;
    InterlockedExchangePointer(adres, deger);
    VirtualProtect(adres, sizeof(void*), eski, &eski);
    return true;
}

// Modülün içe aktarma tablolarında (gecikmeli olan dahil) DrawThemeBackground'u bulur.
static void Bul(HMODULE m) {
    if (!m) return;
    BYTE* b = reinterpret_cast<BYTE*>(m);
    auto nt = reinterpret_cast<IMAGE_NT_HEADERS*>(b + reinterpret_cast<IMAGE_DOS_HEADER*>(b)->e_lfanew);
    auto tara = [&](DWORD adlar, DWORD adresler) {
        if (!adlar || !adresler) return;
        auto i = reinterpret_cast<IMAGE_THUNK_DATA*>(b + adlar);
        auto a = reinterpret_cast<void**>(b + adresler);
        for (; i->u1.AddressOfData; i++, a++)
            if (!IMAGE_SNAP_BY_ORDINAL(i->u1.Ordinal) && g_sayi < ARRAYSIZE(g_yer)
                && !strcmp(reinterpret_cast<IMAGE_IMPORT_BY_NAME*>(b + i->u1.AddressOfData)->Name, "DrawThemeBackground"))
                g_yer[g_sayi++] = {a, *a};
    };
    auto& n = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT];
    if (n.Size) for (auto p = reinterpret_cast<IMAGE_IMPORT_DESCRIPTOR*>(b + n.VirtualAddress); p->Name; p++) tara(p->OriginalFirstThunk, p->FirstThunk);
    auto& g = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_DELAY_IMPORT];
    if (g.Size) for (auto p = reinterpret_cast<ImgDelayDescr*>(b + g.VirtualAddress); p->rvaDLLName; p++) tara(p->rvaINT, p->rvaIAT);
}

// comctl32'nin temalı (6.0) kopyası WinSxS'ten gelir ve adıyla istenince eskisi dönebilir; yüklü olanların hepsine bakılır.
static void DugmeleriBul() {
    HMODULE m[1024];
    DWORD n = 0;
    if (!K32EnumProcessModules(GetCurrentProcess(), m, sizeof m, &n)) return;
    for (DWORD i = 0; i < min(n / static_cast<DWORD>(sizeof(HMODULE)), static_cast<DWORD>(ARRAYSIZE(m))); i++) {
        wchar_t yol[MAX_PATH]{};
        HMODULE tut;
        if (!GetModuleFileNameW(m[i], yol, MAX_PATH)) continue;
        const wchar_t* ad = wcsrchr(yol, L'\\');
        // Tutulan modül bırakılmaz: adresi tablosunda durduğu sürece bellekte kalmalı.
        if (ad && !_wcsicmp(ad + 1, L"comctl32.dll") && GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, reinterpret_cast<LPCWSTR>(m[i]), &tut)) Bul(tut);
    }
}

static DWORD Geri() {
    DWORD sonuc = 1;
    for (int i = 0; i < g_sayi; i++) {
        if (*g_yer[i].adres == g_yer[i].eski) continue;
        if (*g_yer[i].adres != reinterpret_cast<void*>(Kanca)) sonuc = 5;
        else if (!Yaz(g_yer[i].adres, g_yer[i].eski)) sonuc = 4;
    }
    if (sonuc == 1) g_sayi = 0;
    return sonuc;
}

// Yükleyici uzaktan çağırır. 1: açık, 3: çağrı bulunamadı, 4: yazılamadı.
extern "C" __declspec(dllexport) DWORD WINAPI Ac(void*) {
    if (g_sayi) { InterlockedExchange(&g_acik, 1); return 1; }
    HMODULE ux = LoadLibraryExW(L"uxtheme.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
    g_asil = ux ? reinterpret_cast<Ciz>(GetProcAddress(ux, "DrawThemeBackground")) : nullptr;
    if (!g_asil) return 3;
    g_sinif = reinterpret_cast<Sinif>(GetProcAddress(ux, MAKEINTRESOURCEA(74)));
    // Bırakılmazlar: adresleri tablolarında durduğu sürece modüller bellekte kalmalı.
    Bul(LoadLibraryExW(L"shell32.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32));
    Bul(LoadLibraryExW(L"ExplorerFrame.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32));
    if (!g_sayi) return 3;
    DugmeleriBul();
    InterlockedExchange(&g_acik, 1);
    for (int i = 0; i < g_sayi; i++)
        if (!Yaz(g_yer[i].adres, reinterpret_cast<void*>(Kanca))) { InterlockedExchange(&g_acik, 0); Geri(); return 4; }
    return 1;
}

// Söker; 1 dönerse DLL bellekten çıkarılabilir. 4: yazılamadı, 5: adresi başkası değiştirmiş, 6: çıkmayan çağrı var.
extern "C" __declspec(dllexport) DWORD WINAPI Sok(void*) {
    InterlockedExchange(&g_acik, 0);
    DWORD sonuc = Geri();
    if (sonuc != 1) return sonuc;
    // Kancaya giren ya da çıkan çağrının birkaç komutu için pay bırakılır.
    for (int i = 0; i < 100; i++) { Sleep(20); if (!g_icerde) { Sleep(100); return g_icerde ? 6 : 1; } }
    return 6;
}

extern "C" __declspec(dllexport) DWORD WINAPI Kapat(void*) { InterlockedExchange(&g_acik, 0); return 1; }

BOOL WINAPI DllMain(HINSTANCE h, DWORD neden, void*) {
    if (neden == DLL_PROCESS_ATTACH) DisableThreadLibraryCalls(h);
    return TRUE;
}
