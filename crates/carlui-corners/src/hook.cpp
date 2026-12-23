// Windows 10 pencerelerinin köşelerini yuvarlayan kanca; dwm.exe içinde çalışır.
// CTopLevelWindow sanal tablosundaki iki kaydı değiştirir; makine kodunu yamamaz.
// Adresler yalnız uDWM.dll 10.0.19041.3758 içindir; başka sürümde hiçbir şey yapmaz
// (aynı kimlik carlui-core/src/dwm_corners.rs'te de var; ikisi birlikte değişir).
#include <windows.h>
#include <unordered_map>

static const GUID SURUM = {0xE91CAD3B,0xFF0B,0x1F1B,{0x72,0x65,0xB7,0x36,0xFC,0x1C,0xCD,0x1F}};
static const float YARICAP = 7.0f; // 96 DPI'da px; Windows 11'inkinden (8) bir tık az
static const float MENU_YARICAP = 5.0f; // sağ tık menüsü
// Menüde tıklanan satır; menu.cpp'deki seçimle aynı ölçüler.
static const float SATIR_YAN = 5.0f, SATIR_UST = 1.0f, SATIR_YARICAP = 4.0f;

enum : size_t { TABLO=0xC3038, DOGRULA=0x1C0C0, YOKET=0x3F1F0, DORTGEN=0x1FEB0, KOSELER=0x3DB40,
                KIRP=0x32AE8, KENAR=0x3C0E4, BIRAK=0x173F4,
                YUMUSAT=0x95480, ISARETLE=0x16130, GONDER=0x19430, KILIT=0xE5D08,
                MATLIK=0x21D58, FIRCA=0x364AC, YER=0x2A978 };
typedef HRESULT (*Dogrula)(BYTE*);
typedef void* (*Yoket)(BYTE*, unsigned);
typedef HRESULT (*Dortgen)(int, int, int, int, void**);
typedef HRESULT (*Koseler)(void*, float, float, float, float, float, float, float, float, float, float, float, float);
typedef HRESULT (*Kirp)(void*, void*);
typedef void (*Kenar)(BYTE*, int*);
typedef unsigned (*Birak)(void*);
typedef void (*Yumusat)(BYTE*);
typedef void (*Isaretle)(BYTE*, unsigned);
typedef void (*Yer)(BYTE*, const POINT*);
typedef void (*Matlik)(BYTE*, float);
typedef HRESULT (*Firca)(void*, double, const float*);

static BYTE* g_u;
static Dogrula g_dogrula;
static Yoket g_yoket;
static volatile LONG g_acik;
static volatile LONG g_takili; // tablo bizim kancamızı gösteriyor
static volatile LONG g_icerde; // şu an kancanın içinde olan çağrılar
static SRWLOCK g_kilit = SRWLOCK_INIT;
static std::unordered_map<BYTE*, void*>* g_harita;
template <class T> static T F(size_t rva) { return reinterpret_cast<T>(g_u + rva); }

static bool SurumUygun(BYTE* m) {
    auto nt = reinterpret_cast<IMAGE_NT_HEADERS64*>(m + reinterpret_cast<IMAGE_DOS_HEADER*>(m)->e_lfanew);
    auto d = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_DEBUG];
    auto e = reinterpret_cast<IMAGE_DEBUG_DIRECTORY*>(m + d.VirtualAddress);
    for (size_t i = 0; i < d.Size / sizeof(*e); i++)
        if (e[i].Type == IMAGE_DEBUG_TYPE_CODEVIEW && e[i].AddressOfRawData) {
            BYTE* c = m + e[i].AddressOfRawData;
            return *reinterpret_cast<DWORD*>(c) == 0x53445352 && *reinterpret_cast<GUID*>(c + 4) == SURUM;
        }
    return false;
}

// Çerçevesini kendi çizen uygulama penceresi (Steam gibi): çizim alanı pencerenin tamamı olduğu için
// DWM çerçeve bayrağı vermez. Biçimi başlıklı ve boyutlanabilir kalır; menü ve ipuçlarınınki kalmaz.
static bool KendiCizen(BYTE* veri) {
    DWORD stil = *reinterpret_cast<DWORD*>(veri + 0x64), ek = *reinterpret_cast<DWORD*>(veri + 0x68);
    const DWORD uygulama = WS_CAPTION | WS_THICKFRAME;
    return (stil & uygulama) == uygulama && !(stil & WS_CHILD) && !(ek & WS_EX_TOOLWINDOW);
}
// Windows'un sağ tık menüsü (#32768). Biçimini sistem verir, her uygulamada aynıdır (ölçüldü: 94800000/189);
// ipucu, açılır liste ve uygulamaların kendi menüleri bu üç ek biçimi birlikte taşımaz.
static bool Menu(BYTE* veri) {
    DWORD stil = *reinterpret_cast<DWORD*>(veri + 0x64), ek = *reinterpret_cast<DWORD*>(veri + 0x68);
    const DWORD bak = WS_POPUP | WS_CHILD | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU;
    const DWORD ekler = WS_EX_DLGMODALFRAME | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
    return (stil & bak) == (WS_POPUP | WS_BORDER) && (ek & ekler) == ekler;
}
// Windows tıklanan menü satırını, menü kapanırken ayrı bir yüzeyde soldurur (SPI_GETSELECTIONFADE). O yüzeyin
// penceresi de biçimi de yoktur (ölçüldü); son görülen menülerden birinin içinde bir satır olduğu yerinden
// anlaşılır. Sürükleme görüntüsü gibi başka penceresiz yüzeyler bu ölçüye uymaz.
static RECT g_menu[8];
static unsigned g_menuSira;
static void MenuyuAnimsa(const RECT& r) {
    AcquireSRWLockExclusive(&g_kilit);
    bool var = false;
    for (const RECT& m : g_menu) var = var || EqualRect(&m, &r);
    if (!var) g_menu[g_menuSira++ % ARRAYSIZE(g_menu)] = r;
    ReleaseSRWLockExclusive(&g_kilit);
}
static bool SolanSatir(BYTE* veri, const RECT& r, float olcek) {
    if (*reinterpret_cast<void**>(veri + 0x28) || *reinterpret_cast<DWORD*>(veri + 0x64) || *reinterpret_cast<DWORD*>(veri + 0x68)) return false;
    const LONG en = r.right - r.left, boy = r.bottom - r.top;
    if (en < 40 * olcek || boy < 14 * olcek || boy > 48 * olcek) return false;
    bool var = false;
    AcquireSRWLockExclusive(&g_kilit);
    for (const RECT& m : g_menu) // menünün kendisi solarak açılıyorsa menüyle aynı boydadır, satır sayılmaz
        var = var || (r.left >= m.left && r.right <= m.right && r.top > m.top && r.bottom < m.bottom && en >= m.right - m.left - 16 * olcek);
    ReleaseSRWLockExclusive(&g_kilit);
    return var;
}
// Çerçevesiz tam ekran (oyun, video): köşesi kırpılırsa arkası görünür.
static bool EkraniKaplar(const RECT& r) {
    MONITORINFO m{sizeof(m)};
    if (!GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &m)) return false;
    const RECT& e = m.rcMonitor;
    return r.left <= e.left && r.top <= e.top && r.right >= e.right && r.bottom >= e.bottom;
}

// DWM kırpmanın kenarını yalnız görselin kenar kipi yumuşaksa yumuşatır; öntanımlısı basamaklı keser.
// Kip değişikliği (0x40) o an gönderilir, yoksa pencerenin bir sonraki değişikliğine kalır.
static void KenarKipi(BYTE* w, bool yumusak) {
    DWORD& secenek = *reinterpret_cast<DWORD*>(w + 0xC4);
    if (((secenek & 8) != 0) == yumusak) return;
    if (yumusak) F<Yumusat>(YUMUSAT)(w);
    else { secenek &= ~8u; F<Isaretle>(ISARETLE)(w, 0x40); }
    F<Dogrula>(GONDER)(w);
}

// Pencerenin çevresindeki 1 px'lik çizgi iki yerden gelir. Seçili olmayan pencerede görünen, çerçevenin
// sekiz tema görselidir (üst şerit 0-2, sol 3,
// sağ 4, alt şerit 5-7). Saydam yapılınca DWM onları çizmez; pencerenin içinden bir şey kesilmez.
// 9-17 zaten çizilmez, 18-21 gölgedir ve dokunulmaz. DWM bu görsellerin matlığını kendisi değiştirmez.
static void CizgiyiGizle(BYTE* w, bool gizle) {
    BYTE** resim = reinterpret_cast<BYTE**>(w + 0x130);
    const DWORD hedef = gizle ? 0 : 0xFFFFFFFF;
    BYTE* ust = nullptr;
    for (int i = 0; i < 8; i++) {
        BYTE* s = resim[i];
        if (!s || *reinterpret_cast<DWORD*>(s + 0x44) == hedef) continue;
        F<Matlik>(MATLIK)(s, gizle ? 0.0f : 1.0f);
        ust = *reinterpret_cast<BYTE**>(s + 0x50);
    }
    // Görselleri tutan katman o an yeniden çizilir, yoksa pencerenin bir sonraki değişikliğine kalır.
    // 8: CVisual::RenderRecursive. Matlık onun son adımında işlenir; 6 (ValidateVisual) tek başına yetmez.
    if (ust) (*reinterpret_cast<Dogrula**>(ust))[8](ust);
}

// Seçili pencerede görünen ikinci çizgi: DWM tema görsellerinin altına 1 px'lik bir halka boyar
// (UpdateNCAreaBackground). Halkanın fırçası (0x2F0) başlık çubuğununkinden (0x2F8) ayrıdır, saydam yapılınca
// başlık değişmez. DWM fırçayı yalnız 0x2B4'teki son renk değişince günceller: oraya olmayan bir renk
// yazılır; değer değişmişse DWM halkayı yeniden boyamıştır ve yeniden saydam yapılır.
static void HalkayiGizle(BYTE* w, bool gizle) {
    void* firca = *reinterpret_cast<void**>(w + 0x2F0);
    float* son = reinterpret_cast<float*>(w + 0x2B4);
    const float BIZIM = -2.0f;
    if (!firca || (son[3] == BIZIM) == gizle) return;
    float renk[4] = {};
    if (!gizle) { // rengi DWM'nin hesapladığı gibi: renk * [0x20], matlık [0x1C]
        BYTE* k = *reinterpret_cast<BYTE**>(w + 0x240);
        if (!k) return;
        const float* c = reinterpret_cast<float*>(k + 0x10);
        for (int i = 0; i < 3; i++) renk[i] = c[i] * c[4];
        renk[3] = c[3];
    }
    if (FAILED(F<Firca>(FIRCA)(firca, renk[3], renk))) return;
    if (gizle) renk[3] = BIZIM;
    memcpy(son, renk, sizeof(renk));
}

// Dört kenar payı da en çok 1 px: çizim alanı pencerenin tamamıdır, çerçeveyi uygulama çizer.
// DWM Steam'i sistem çerçeveli sayar (gölge için 1 px pay ister), biçim bayrağı bu yüzden yetmez.
static bool PaysizCerceve(BYTE* w) {
    const int* p = reinterpret_cast<int*>(w + 0x264);
    return p[0] <= 1 && p[1] <= 1 && p[2] <= 1 && p[3] <= 1;
}

// Gölge menünün tam dikdörtgeninin dışında başlar: 1 px'lik çizgi çıkınca sağda ve altta arkası görünen bir
// boşluk kalır. Menü 1 px sağa ve aşağı kaydırılınca gölgeye yapışır (sol ve üstte gölge yoktur).
// DWM pencere taşınınca yeri baştan yazar; bu yüzden yalnız yer beklenen değerdeyse değiştirilir.
static void MenuyuKaydir(BYTE* w, bool kaydir) {
    BYTE* veri = *reinterpret_cast<BYTE**>(w + 0x2D8);
    if (!veri) return;
    const RECT& r = *reinterpret_cast<RECT*>(veri + 0x30);
    const POINT& su = *reinterpret_cast<POINT*>(w + 0x70);
    const POINT asil = {r.left, r.top}, kayik = {r.left + 1, r.top + 1};
    const POINT& eski = kaydir ? asil : kayik;
    if (su.x != eski.x || su.y != eski.y) return;
    F<Yer>(YER)(w, kaydir ? &kayik : &asil);
    F<Dogrula>(GONDER)(w);
}

static void Uygula(BYTE* w) {
    void* gorsel = *reinterpret_cast<void**>(w + 0x10);
    BYTE* veri = *reinterpret_cast<BYTE**>(w + 0x2D8);
    if (!gorsel || !veri) return;
    AcquireSRWLockExclusive(&g_kilit);
    auto it = g_harita->find(w);
    void* geo = it == g_harita->end() ? nullptr : it->second;
    ReleaseSRWLockExclusive(&g_kilit);

    DWORD bicim = *reinterpret_cast<DWORD*>(w + 0x250);
    bool buyuk = (w[0xF0] & 4) != 0;            // ekranı kaplamış
    bool sistem = (bicim & 0x200006) != 0;      // sistem çerçevesi var
    RECT r = *reinterpret_cast<RECT*>(veri + 0x30);
    const float olcek = GetDpiForSystem() / 96.0f;
    bool menu = !sistem && Menu(veri);
    if (menu) MenuyuAnimsa(r);
    bool satir = !sistem && !menu && SolanSatir(veri, r, olcek);
    bool cerceve = sistem || menu || satir || (KendiCizen(veri) && !EkraniKaplar(r));
    int k[4] = {};
    if (g_acik && cerceve && !menu && !satir && !buyuk) F<Kenar>(KENAR)(w, k); // sol, sağ, üst, alt; çerçevesizde 0
    // Çerçevesini kendi çizen pencerenin solunda, sağında ve altında 1 px siyah çizgi kalıyor (Steam'de
    // ölçüldü); içeride bırakılırsa köşe o çizgiyi keser, görünen kenar köşeli kalır.
    if (!sistem || (KendiCizen(veri) && PaysizCerceve(w))) k[0] = k[1] = k[3] = 1;
    // Menünün çevresindeki 1 px açık çizgiyi DWM değil menü çizer, saydam yapılamaz; dışarıda bırakılır.
    if (menu) k[2] = 1;
    if (satir) { k[0] = k[1] = int(SATIR_YAN * olcek + 0.5f); k[2] = k[3] = int(SATIR_UST * olcek + 0.5f); }
    int en = r.right - r.left - k[0] - k[1], boy = r.bottom - r.top - k[2] - k[3];
    int enAz = satir ? 8 : menu ? 16 : 40; // tek satırlık menü 40 px'ten kısadır
    if (!g_acik || !cerceve || buyuk || en < enAz || boy < enAz) {
        if (geo) {
            F<Kirp>(KIRP)(gorsel, nullptr);
            KenarKipi(w, false);
            CizgiyiGizle(w, false);
            HalkayiGizle(w, false);
            if (menu) MenuyuKaydir(w, false);
            AcquireSRWLockExclusive(&g_kilit);
            g_harita->erase(w);
            ReleaseSRWLockExclusive(&g_kilit);
            F<Birak>(BIRAK)(geo);
        }
        return;
    }
    bool yeni = !geo;
    if (yeni) {
        if (FAILED(F<Dortgen>(DORTGEN)(k[0], k[2], en, boy, &geo)) || !geo) return;
        AcquireSRWLockExclusive(&g_kilit);
        (*g_harita)[w] = geo;
        ReleaseSRWLockExclusive(&g_kilit);
    }
    float q = (satir ? SATIR_YARICAP : menu ? MENU_YARICAP : YARICAP) * olcek;
    float x = float(k[0]), y = float(k[2]);
    if (SUCCEEDED(F<Koseler>(KOSELER)(geo, x, y, x + en, y + boy, q, q, q, q, q, q, q, q))) {
        F<Kirp>(KIRP)(gorsel, geo);
        KenarKipi(w, true);
        if (sistem) { CizgiyiGizle(w, true); HalkayiGizle(w, true); }
        if (menu) MenuyuKaydir(w, true);
    }
}

static void Guvenli(BYTE* w) {
    __try { Uygula(w); } __except (EXCEPTION_EXECUTE_HANDLER) { InterlockedExchange(&g_acik, 0); }
}
static HRESULT KancaDogrula(BYTE* w) {
    InterlockedIncrement(&g_icerde);
    HRESULT hr = g_dogrula(w);
    if (SUCCEEDED(hr)) Guvenli(w);
    InterlockedDecrement(&g_icerde);
    return hr;
}
static void* KancaYoket(BYTE* w, unsigned b) {
    InterlockedIncrement(&g_icerde);
    void* geo = nullptr;
    AcquireSRWLockExclusive(&g_kilit);
    auto it = g_harita->find(w);
    if (it != g_harita->end()) { geo = it->second; g_harita->erase(it); }
    ReleaseSRWLockExclusive(&g_kilit);
    void* s = g_yoket(w, b);
    if (geo) F<Birak>(BIRAK)(geo);
    InterlockedDecrement(&g_icerde);
    return s;
}

static bool TabloYaz(void* yoket, void* dogrula) {
    void** t = F<void**>(TABLO);
    DWORD eski;
    if (!VirtualProtect(t, 7 * sizeof(void*), PAGE_READWRITE, &eski)) return false;
    InterlockedExchangePointer(&t[0], yoket);
    InterlockedExchangePointer(&t[6], dogrula);
    VirtualProtect(t, 7 * sizeof(void*), eski, &eski);
    return true;
}

// Yükleyici uzaktan çağırır. 1: açık, 2: sürüm farklı, 3: tablo beklenen gibi değil, 4: yazılamadı.
extern "C" __declspec(dllexport) DWORD WINAPI Ac(void*) {
    if (g_takili) { InterlockedExchange(&g_acik, 1); return 1; }
    g_u = reinterpret_cast<BYTE*>(GetModuleHandleW(L"uDWM.dll"));
    if (!g_u || !SurumUygun(g_u)) return 2;
    void** t = F<void**>(TABLO);
    if (t[6] != g_u + DOGRULA || t[0] != g_u + YOKET) return 3;
    if (!g_harita) g_harita = new std::unordered_map<BYTE*, void*>();
    g_dogrula = reinterpret_cast<Dogrula>(t[6]);
    g_yoket = reinterpret_cast<Yoket>(t[0]);
    InterlockedExchange(&g_acik, 1);
    if (!TabloYaz(reinterpret_cast<void*>(KancaYoket), reinterpret_cast<void*>(KancaDogrula))) return 4;
    InterlockedExchange(&g_takili, 1);
    return 1;
}

// Kırpılmış bütün pencereleri eski hâline döndürür; uDWM kilidi altında çağrılır.
static void GeriVer() {
    for (auto& [w, geo] : *g_harita) {
        F<Kirp>(KIRP)(*reinterpret_cast<void**>(w + 0x10), nullptr);
        KenarKipi(w, false);
        CizgiyiGizle(w, false);
        HalkayiGizle(w, false);
        BYTE* veri = *reinterpret_cast<BYTE**>(w + 0x2D8);
        if (veri && Menu(veri)) MenuyuKaydir(w, false);
        F<Birak>(BIRAK)(geo);
    }
    g_harita->clear();
}
static void GuvenliGeriVer() {
    __try { GeriVer(); } __except (EXCEPTION_EXECUTE_HANDLER) {}
}

// Kancayı tamamen söker; 1 dönerse DLL FreeLibrary ile bellekten çıkarılabilir.
// uDWM bütün pencere işlerini bu kilit altında yapar: kilit bizdeyken kimse kancanın içinde değildir.
// 5: tabloyu başkası değiştirmiş, 4: yazılamadı, 6: kancadan çıkmayan çağrı var.
extern "C" __declspec(dllexport) DWORD WINAPI Sok(void*) {
    InterlockedExchange(&g_acik, 0);
    if (!g_takili) return 1;
    auto kilit = F<CRITICAL_SECTION*>(KILIT);
    void** t = F<void**>(TABLO);
    DWORD sonuc = 1;
    EnterCriticalSection(kilit);
    if (t[0] != reinterpret_cast<void*>(KancaYoket) || t[6] != reinterpret_cast<void*>(KancaDogrula)) sonuc = 5;
    else if (!TabloYaz(reinterpret_cast<void*>(g_yoket), reinterpret_cast<void*>(g_dogrula))) sonuc = 4;
    else { GuvenliGeriVer(); InterlockedExchange(&g_takili, 0); }
    LeaveCriticalSection(kilit);
    if (sonuc != 1) return sonuc;
    // Kancadan çıkan çağrının son birkaç komutu için pay bırakılır.
    for (int i = 0; i < 100; i++) { Sleep(20); if (!g_icerde) { Sleep(100); return g_icerde ? 6 : 1; } }
    return 6;
}
// Kırpmayı kapatır; her pencere bir sonraki çiziminde eski hâline döner. DLL bellekte kalır.
extern "C" __declspec(dllexport) DWORD WINAPI Kapat(void*) { InterlockedExchange(&g_acik, 0); return 1; }

BOOL WINAPI DllMain(HINSTANCE h, DWORD neden, void*) {
    if (neden == DLL_PROCESS_ATTACH) DisableThreadLibraryCalls(h);
    return TRUE;
}
