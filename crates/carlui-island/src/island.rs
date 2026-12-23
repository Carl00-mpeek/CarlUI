//! Bu modül üstteki "ada"nın görünüşünü çözüyor: ekranın üst ortasında duran
//! tek bir cam haptır. İçeriği değişince (saat → bildirim → medya paneli)
//! hap spring ile yeni boyuta akar, köşeleri yeni yüksekliğe uyar, eski içerik
//! sönerken yenisi hafif gecikmeyle belirir. Tüm animasyonlar compositor'de
//! çalışır; şarkı ilerleme çubuğu bile tek bir doğrusal animasyondur.
//!
//! Pencere en büyük görünüm kadar şeffaf bir alandır; tıklamalar yalnızca
//! hapın üstünde alınır (pencere bölgesi), geri kalanı alttaki pencerelere geçer.
//!
//! Dosyalar:
//! - `timefmt`: Saat, tarih ve süre yazıları
//! - `bars`: Süre ve ses çubukları: akış, sürükleme ve tıklanan yere süzülme
//! - `swipe`: Adayı kaydırarak kapatma hareketi

use crate::{media::Snap, notify::Note};
use carlui_core::{
    config::{DateFormat, HourFormat, IslandStyle},
    theme::{Rgba, Theme},
};
use carlui_ui::{
    gfx::Gfx,
    glass::{color, v2, v3, Glass},
    motion::{ts, Motion},
    text::Text,
};
use std::collections::HashMap;
use windows::{
    core::*,
    Foundation::Numerics::Vector3,
    UI::Composition::{Desktop::DesktopWindowTarget, *},
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            Gdi::*,
            Imaging::*,
        },
        System::{SystemInformation::GetLocalTime, WinRT::Composition::ICompositorDesktopInterop},
        UI::WindowsAndMessaging::*,
    },
};

mod clipview;
mod clockview;
pub use clockview::{AlarmView, TimerRow};
mod badge;
mod beat;
pub use badge::distinct as badge_apps;
#[cfg(test)]
mod badge_tests;
mod dlview;
mod fx;
mod hub;
mod listen;
mod mood;
mod offer;
mod offer_extra;
mod spot;
mod wave;
mod lyricview;
mod views;
mod visuals;
mod bars;
mod swipe;
mod timefmt;
pub use timefmt::*;

pub use clipview::panel_size as clip_panel_size;
pub use fx::{scene_from, TIMER_FX};
pub use lyricview::TIMER_LYRICS;
pub use hub::{groups, HubView, Stat};
pub use listen::{ListenStage, ListenView};
use mood::hsv_to_rgb;
pub use offer::OfferView;
pub use spot::{SpotMode, SpotView, ROWS_MAX};

pub const TIMER_REGION: usize = 51;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Hidden,
    Clock,
    Date,
    Media,
    MediaFull,
    Note,
    Search,
    Clip,
    /// Üstüne gelince: göstergeler, medya ve saklanan bildirimler.
    Hub,
    /// Tarayıcıdan gelen indirme: "İndirme bilgisi" kartı.
    Offer,
    /// Haptaki indirme simgesine basınca: indirmeler büyük.
    Download,
    /// Şarkı ya da ses değişince kısa süre görünen gösterge.
    Osd,
    /// Sayaç kartı.
    Timer,
    /// Çalan alarm.
    Alarm,
}

/// Kısa göstergenin içeriği.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Osd {
    Track,
    Volume { level: u8, muted: bool },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    /// İndirme kartı düğmeleri: 0 İndir, 1 Sonra indir, 2 İptal.
    OfferBtn(u8),
    /// İndirme kartının ayar düğmesi (bağlantı sayısı).
    OfferGear,
    /// İndirme kartını küçültme düğmesi (kart simgeye iner).
    OfferFold,
    /// Haptaki indirme simgesi.
    DlBadge,
    /// Çalan alarm: 0 ertele, 1 kapat.
    AlarmBtn(u8),
    /// Haptaki sayaç metni.
    TimerBadge,
    /// Sayaç kartı: 0 duraklat/sürdür, 1 sıfırla.
    TimerBtn(carlui_core::sched::Which, u8),
    /// Asistan onay düğmeleri: 0 vazgeç, 1 düzenle, 2 gönder.
    ListenBtn(u8),
    None,
    Pill,
    Prev,
    Play,
    Next,
    /// Spotify: karıştır ve döngü düğmeleri.
    Shuffle,
    Repeat,
    /// Spotify: beğen (kalp) düğmesi, Beğenilen Şarkılar'a ekler/çıkarır.
    Like,
    Seek,
    Volume,
    Source,
    Field,
    Row(usize),
    Tile(usize),
    Chip(usize),
    ClipRow(usize),
    /// Önizleme düğmeleri: 0 düzenle, 1 sabitle, 2 sil, 3 büyüt (göz).
    ClipBtn(u8),
    Preview,
    /// Metin düzenleme kartı ve düğmeleri (0 Kaydet, 1 X).
    Card,
    CardBtn(u8),
    /// Genişleyen ada: hepsini sil, bildirim satırı, çöp kutusu, ekran görüntüsü düğmesi (0 Aç, 1 Düzenle, 2 Sil).
    HubClear,
    NoteRow(usize),
    NoteDel(usize),
    NoteAct(usize, u8),
    /// Sığmayan bildirim metnini aç/kapat.
    NoteExpand(usize),
    /// Ekrana düşen ekran görüntüsü bildiriminin düğmeleri (0 Aç, 1 Düzenle, 2 Sil).
    BannerAct(u8),
    /// Genişleyen adadaki indirme satırı: duraklat/sürdür ve iptal (indirme kimliği).
    DlToggle(u64),
    DlCancel(u64),
    /// Uygulama grubu başlığı: daralt/genişlet ve o uygulamanın hepsini sil.
    GroupToggle(usize),
    GroupClear(usize),
}

/// Görünüm kurulurken gereken veriler.
pub struct Model<'a> {
    pub media: Option<&'a Snap>,
    pub note: Option<&'a Note>,
    /// Ekran görüntüsü bildirimine tıklandı: altında Aç / Düzenle / Sil.
    pub note_open: bool,
    pub osd: Option<Osd>,
    pub app_volume: Option<f32>,
    /// Medya panelinde akan şarkı sözleri (ayar açık ve Spotify/Soloist ise).
    pub lyrics: Option<std::sync::Arc<crate::lyrics::Lyrics>>,
    pub spot: Option<SpotView<'a>>,
    pub clip: Option<crate::clipper::ClipView<'a>>,
    pub hub: Option<HubView<'a>>,
    /// Saklanan bildirim sayısı (küçük hapta rozet).
    pub badge: usize,
    /// Göstergede logosu çıkan uygulamalar (her birinden en yeni bildirim).
    pub badge_apps: Vec<&'a Note>,
    /// Zamanlayıcı metni ("⏱ 04:32"): hapta saatin yerine geçer.
    pub timer: Option<String>,
    pub timers: Vec<TimerRow>,
    pub alarm: Option<AlarmView>,
    pub offer: Option<OfferView<'a>>,
    /// Süren indirmelerin özeti (haptaki simge ve açılan panel).
    pub dl: Option<crate::dlman::Mini>,
}

struct Bar {
    /// İçerik koordinatlarında iz.
    x0: f32,
    w: f32,
    th: f32,
    geom: CompositionRoundedRectangleGeometry,
    knob: Option<(ShapeVisual, f32, f32)>,
    /// Ekrandaki geçişin UI'daki kopyası (0..1): yeni animasyon buradan başlar.
    tw: std::cell::Cell<carlui_ui::motion::Tween>,
}

/// Çubuğa tıklayınca dolu kısmın tıklanan yere kayma süresi (ms).
const GLIDE_MS: i64 = 320;
/// Sürüklerken imleci izleme yumuşatması (ms): kısa, gecikme hissettirmez.
const FOLLOW_MS: i64 = 70;

fn decode(gfx: &Gfx, bytes: &[u8]) -> Option<(IWICFormatConverter, u32, u32)> {
    unsafe {
        let stream = gfx.wic.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let dec = gfx.wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad).ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let conv = gfx.wic.CreateFormatConverter().ok()?;
        conv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
        let (mut w, mut h) = (0, 0);
        conv.GetSize(&mut w, &mut h).ok()?;
        (w > 0 && h > 0).then_some((conv, w, h))
    }
}

/// Görseli `px`×`px` yüzeye çizer. `fit` kapalıyken kare olacak şekilde
/// ortadan kırpar (albüm kapağı); açıkken tamamını sığdırır, boş kalan
/// kenarlar koyu zemin olur (bildirimdeki ekran görüntüsü önizlemesi: geniş
/// bir şerit kırpılınca ortasından bir parça kalıyordu).
fn image_surface(gfx: &Gfx, bytes: &[u8], px: f32, fit: bool) -> Option<CompositionDrawingSurface> {
    let (conv, w, h) = decode(gfx, bytes)?;
    let (wf, hf) = (w as f32, h as f32);
    gfx.surface(px, px, |dc| unsafe {
        let bmp = dc.CreateBitmapFromWicBitmap(&conv, None)?;
        let (src, dest) = if fit {
            let k = px / wf.max(hf);
            let (dw, dh) = (wf * k, hf * k);
            if (dw - dh).abs() > 1.0 {
                dc.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.35 }));
            }
            let (x, y) = ((px - dw) / 2.0, (px - dh) / 2.0);
            (D2D_RECT_F { left: 0.0, top: 0.0, right: wf, bottom: hf }, D2D_RECT_F { left: x, top: y, right: x + dw, bottom: y + dh })
        } else {
            let side = wf.min(hf);
            let src = D2D_RECT_F { left: (wf - side) / 2.0, top: (hf - side) / 2.0, right: (wf + side) / 2.0, bottom: (hf + side) / 2.0 };
            (src, D2D_RECT_F { left: 0.0, top: 0.0, right: px, bottom: px })
        };
        dc.DrawBitmap(&bmp, Some(&dest), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, Some(&src), None);
        Ok(())
    })
    .ok()
}

pub struct Island {
    pub hwnd: HWND,
    comp: Compositor,
    motion: Motion,
    theme: Theme,
    pub s: f32,
    _target: DesktopWindowTarget,
    glass: Glass,
    text: Text,
    pub view: View,
    /// Hapın hedef boyutu.
    size: (f32, f32),
    /// Hapın ortadan sağa kayması: indirme simgesi hapı yalnız sağa uzatır,
    /// saat yerinde kalır. `build` istediğini `shift_want`e yazar.
    shift: f32,
    shift_want: f32,
    /// Uzun söz satırı için hapa eklenen genişlik (bkz. `lyricview`); `size` bunu
    /// içerir, içerik ise eksiz genişliğe göre kuruludur.
    wide: f32,
    content: Option<ContainerVisual>,
    old: Vec<ContainerVisual>,
    pub win_w: f32,
    win_h: f32,
    top: f32,
    /// Görünüm; çentikte cam ekranın üstünden `lift` kadar taşar ki üst köşeler görünmesin.
    style: IslandStyle,
    lift: f32,
    pub slid_up: bool,
    hits: Vec<(Hit, RECT)>,
    /// Son çizilen indirme kartının işi: aynı kart saniyelik yenilenirken
    /// giriş animasyonu yeniden oynamaz.
    offer_key: u64,
    alarm_key: i64,
    progress: Option<Bar>,
    volume: Option<Bar>,
    elapsed: Option<(SpriteVisual, f32)>,
    /// Ses göstergesinin çubuğu, sayısı ve sayının sağ kenarı.
    osd_bar: Option<(Bar, SpriteVisual, f32)>,
    pub prog_duration: f64,
    art_cache: HashMap<(usize, u32, bool), CompositionDrawingSurface>,
    /// Arama sonuç ikonları (yüklenemeyenler None).
    icons: HashMap<(String, u32), Option<CompositionDrawingSurface>>,
    /// Henüz yüklenmemiş, istenen ikonlar.
    pub icon_requests: Vec<(String, u32)>,
    icon_pending: std::collections::HashSet<(String, u32)>,
    spot_hl: (f32, f32),
    spot_hl_size: (f32, f32),
    /// Son çizilen Spotify karıştır/döngü durumu: yalnızca değişince efekt oynar.
    extras_seen: Option<crate::media::Extras>,
    /// Medya panelindeki karıştır/döngü yuvaları (yerinde yeniden çizilir).
    extra_slots: Vec<(Hit, ContainerVisual)>,
    /// Önceki / oynat / sonraki yuvaları (basınca küçülür, oynat yerinde değişir).
    ctl_slots: Vec<(Hit, ContainerVisual, f32)>,
    /// Tıklanan çubuk ve kayma animasyonunun bitiş anı.
    glide: std::cell::Cell<Option<(Hit, std::time::Instant, f32)>>,
    /// Medya panelindeki şarkı sözü alanı (yerinde kayar).
    lyric: Option<lyricview::LyricBox>,
    /// Çalıyor/durdu değişince yerinde güncellenen parçalar: ekolayzır
    /// çubukları (sırası, görseli) ve ilerleme dalgası. Görünüm kurulurken dolar.
    eq_bars: std::cell::RefCell<Vec<(usize, ShapeVisual)>>,
    wave_parts: std::cell::RefCell<Option<wave::WaveParts>>,
    /// Arama kutusunun son yüksekliği (uzun yazıda büyüme animasyonu için).
    spot_field_h: f32,
    /// Kapak rengi: (kapak anahtarı, ton/doygunluk). Vurgu çubukları da bu rengi alır.
    mood: Option<(usize, Option<(f32, f32)>)>,
    /// Pano önizlemesinin kaydırma/yakınlaştırma durumu ve önbellekleri.
    clip_pv: clipview::Preview,
    /// Bir sonraki açılış bu noktadan (pencere içi) küçük bir yuvarlak olarak
    /// doğup hızla büyür (fare yanında açılan pano).
    pub pop_from: Option<(f32, f32)>,
    /// Hapın üstünde, kırpılmayan katman: panelden taşan kartlar burada durur.
    overlay: ContainerVisual,
    /// Hub'daki bildirim satırları (kimlik, katman) ve bir kez gösterilenler.
    hub_rows: Vec<(u64, ContainerVisual)>,
    hub_seen: std::collections::HashSet<u64>,
    /// Medya dalgasının hiç durmayan saati (0→1 döngü): panel yeniden
    /// kurulunca dalga başa sarmasın.
    wave_clock: CompositionPropertySet,
    /// Ekolayzır çubuklarının ses seviyeleri ve yedek saati (bkz. `beat.rs`).
    eq_fx: CompositionPropertySet,
    /// Asistan şeritlerinin saati ve ses seviyesi; yüzeyleri (genişlik, yükseklik, açık tema) için saklanır.
    listen_fx: CompositionPropertySet,
    listen_strips: Option<((u32, u32, bool), Vec<CompositionDrawingSurface>)>,
    /// Hub'ın üst satırı: (kap, genişlik, gösterge sayısı); saniyelik yenileme için.
    hub_stats: Option<(ContainerVisual, f32, usize)>,
    /// Bildirim kartının sahne efekti (bkz. `fx.rs`).
    fx: fx::FxState,
    /// Medya kartını kaydırma: içeriğin yatay kayması (`Dx`). İçerik her
    /// yeniden kurulduğunda bunu izler; kaynak değişince yeni kart da kayarak gelir.
    swipe: CompositionPropertySet,
    /// Kaydırma bırakılıp kaynak değiştirilince eski kartın gittiği yön
    /// (x, y; biri ±1, öteki 0). Yeni kart aynı taraftan gelir.
    pub swipe_in: (f32, f32),
    /// Hub'daki medya panelinin dikey aralığı (adanın içinde, piksel).
    /// Hub'da yalnızca bu aralıkta basılınca kaydırma başlar.
    hub_media: Option<(i32, i32)>,
}

impl Island {
    pub fn new(gfx: &Gfx, hwnd: HWND, theme: &Theme, s: f32, top_margin: f32) -> Result<Self> {
        let target = unsafe { gfx.comp.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, true)? };
        Self::with_target(gfx, hwnd, target, theme, s, top_margin)
    }

    fn with_target(gfx: &Gfx, hwnd: HWND, target: DesktopWindowTarget, theme: &Theme, s: f32, top_margin: f32) -> Result<Self> {
        let comp = gfx.comp.clone();
        let root = comp.CreateContainerVisual()?;
        // En büyük görünüm arama paneli; pencere onu kapsayacak kadar.
        let win_w = (680.0 * s).round();
        let win_h = (top_margin * s + 720.0 * s).round();
        let glass = Glass::new(&comp, theme, 15.0 * s)?;
        glass.root.SetAnchorPoint(v2(0.5, 0.0))?;
        glass.root.SetOffset(v3(win_w / 2.0, (top_margin * s).round()))?;
        glass.root.SetSize(v2(80.0 * s, 30.0 * s))?;
        glass.root.SetOpacity(0.0)?;
        let center = comp.CreateExpressionAnimationWithExpression(h!("Vector3(r.Size.X / 2, 0, 0)"))?;
        center.SetReferenceParameter(h!("r"), &glass.root)?;
        glass.root.StartAnimation(h!("CenterPoint"), &center)?;
        root.Children()?.InsertAtTop(&glass.root)?;
        let overlay = comp.CreateContainerVisual()?;
        root.Children()?.InsertAtTop(&overlay)?;
        let wave_clock = wave::clock(&comp)?;
        let eq_fx = beat::clock(&comp)?;
        let listen_fx = listen::clock(&comp)?;
        let swipe = comp.CreatePropertySet()?;
        swipe.InsertScalar(h!("Dx"), 0.0)?;
        swipe.InsertScalar(h!("Dy"), 0.0)?;
        target.SetRoot(&root)?;
        Ok(Self {
            hwnd,
            motion: Motion::new(&comp, theme),
            comp,
            theme: *theme,
            s,
            _target: target,
            glass,
            text: Text::new()?,
            view: View::Hidden,
            size: (80.0 * s, 30.0 * s),
            shift: 0.0,
            shift_want: 0.0,
            wide: 0.0,
            content: None,
            old: Vec::new(),
            win_w,
            win_h,
            top: (top_margin * s).round(),
            style: IslandStyle::Pill,
            lift: 0.0,
            slid_up: false,
            hits: Vec::new(),
            offer_key: 0,
            alarm_key: 0,
            progress: None,
            volume: None,
            elapsed: None,
            osd_bar: None,
            prog_duration: 0.0,
            art_cache: HashMap::new(),
            icons: HashMap::new(),
            icon_requests: Vec::new(),
            icon_pending: Default::default(),
            spot_hl: (-1.0, -1.0),
            spot_hl_size: (0.0, 0.0),
            extras_seen: None,
            extra_slots: Vec::new(),
            ctl_slots: Vec::new(),
            glide: Default::default(),
            lyric: None,
            eq_bars: Default::default(),
            wave_parts: Default::default(),
            spot_field_h: 0.0,
            mood: None,
            clip_pv: Default::default(),
            pop_from: None,
            overlay,
            hub_rows: Vec::new(),
            hub_seen: Default::default(),
            wave_clock,
            eq_fx,
            listen_fx,
            listen_strips: None,
            hub_stats: None,
            fx: Default::default(),
            swipe,
            swipe_in: (0.0, 0.0),
            hub_media: None,
        })
    }

    /// Ekranın ölçeği değişti: ada yeni ölçekle baştan kurulur. Gizli başlar;
    /// görünümü çağıran yeniler. Dönüş: ölçek gerçekten değişti.
    pub fn rescale(&mut self, gfx: &Gfx, s: f32, top_margin: f32) -> Result<bool> {
        if (s - self.s).abs() < 0.001 {
            return Ok(false);
        }
        let theme = self.theme;
        let mut new = Self::with_target(gfx, self.hwnd, self._target.clone(), &theme, s, top_margin)?;
        new.set_style(self.style, top_margin);
        new.hub_seen = std::mem::take(&mut self.hub_seen);
        new.mood = self.mood.take();
        new.extras_seen = self.extras_seen.take();
        new.offer_key = self.offer_key;
        new.alarm_key = self.alarm_key;
        new.prog_duration = self.prog_duration;
        new.set_region(None);
        *self = new;
        Ok(true)
    }

    pub fn window_size(&self) -> (i32, i32) {
        (self.win_w as i32, self.win_h as i32)
    }

    pub fn apply_theme(&mut self, theme: &Theme) {
        self.theme = *theme;
        self.motion = Motion::new(&self.comp, theme);
        let _ = self.glass.apply_theme(theme);
    }

    pub fn set_top(&mut self, top_margin: f32) {
        self.top = if self.style == IslandStyle::Notch { 0.0 } else { (top_margin * self.s).round() };
        if !self.slid_up {
            let _ = self.glass.root.SetOffset(v3(self.win_w / 2.0 + self.shift, self.glass_y()));
        }
    }

    /// Görünümü değiştirir (yalnızca ana ada; pano balonu hap kalır).
    pub fn set_style(&mut self, style: IslandStyle, top_margin: f32) {
        let changed = style != self.style;
        self.style = style;
        self.lift = if style == IslandStyle::Notch { (30.0 * self.s).round() } else { 0.0 };
        self.set_top(top_margin);
        if changed && self.view != View::Hidden {
            let (w, h) = self.size;
            let _ = self.glass.root.SetSize(v2(w, h + self.lift));
            let _ = self.glass.set_radius(self.radius_for(h));
            if let Some(c) = &self.content {
                let _ = self.follow_content(c, w - self.wide);
            }
            if !self.slid_up {
                self.region_done();
            }
        }
    }

    /// Camın Offset.Y'si: çentikte ekranın üstüne taşar.
    fn glass_y(&self) -> f32 {
        self.top - self.lift
    }

    /// İçerik camın ortasında, çentikte taşan kısmın altında durur.
    fn follow_content(&self, c: &ContainerVisual, w: f32) -> Result<()> {
        let follow = self.comp.CreateExpressionAnimationWithExpression(h!("Vector3(r.Size.X / 2 - W / 2 + p.Dx, L + p.Dy, 0)"))?;
        follow.SetReferenceParameter(h!("r"), &self.glass.root)?;
        follow.SetReferenceParameter(h!("p"), &self.swipe)?;
        follow.SetScalarParameter(h!("W"), w)?;
        follow.SetScalarParameter(h!("L"), self.lift)?;
        c.StartAnimation(h!("Offset"), &follow)
    }

    /// Pencere koordinatındaki nokta neye denk geliyor?
    pub fn hit(&self, x: i32, y: i32) -> Hit {
        if self.view == View::Hidden || self.slid_up {
            return Hit::None;
        }
        if let Some(c) = self.card_hit(x, y) {
            return c;
        }
        let ox = self.ox() as i32;
        let oy = self.top as i32;
        let (lx, ly) = (x - ox, y - oy);
        if lx < 0 || ly < 0 || lx >= self.size.0 as i32 || ly >= self.size.1 as i32 {
            return Hit::None;
        }
        // Basma alanları eksiz genişliğe göre; hap uzunken sağdakiler kenarla birlikte kayar.
        let lx = lx - self.wide as i32;
        self.hits
            .iter()
            .find(|(_, r)| lx >= r.left && lx < r.right && ly >= r.top && ly < r.bottom)
            .map(|(h, _)| *h)
            .unwrap_or(Hit::Pill)
    }

    /// Hapın pencere içindeki sol kenarı.
    pub(crate) fn ox(&self) -> f32 {
        (self.win_w - self.size.0) / 2.0 + self.shift
    }

    /// Hapın pencere içindeki dikdörtgeni (hedef boyuta göre).
    pub fn pill_rect(&self) -> RECT {
        let ox = self.ox();
        RECT { left: ox as i32, top: self.top as i32, right: (ox + self.size.0) as i32, bottom: (self.top + self.size.1) as i32 }
    }

    fn radius_for(&self, h: f32) -> f32 {
        let compact = h <= 32.0 * self.s;
        let rs = self.theme.radius_scale;
        match self.style {
            IslandStyle::Pill if compact => h / 2.0,
            IslandStyle::Pill => (11.0 * self.s * rs).min(h / 2.0).round(),
            // Çentik: alt köşeler yuvarlak; kısa hâlde hap gibi tam yuvarlak değil.
            IslandStyle::Notch if compact => (5.0 * self.s * rs).min(h / 2.0).round(),
            IslandStyle::Notch => (9.0 * self.s * rs).min(h / 2.0).round(),
            // Masaüstünde tek başına durur: menünün 5 px'i burada keskin görünüyordu.
            IslandStyle::Card => self.theme.float_corner(self.s).min(h / 2.0),
        }
    }

    /// Görünümü değiştirir. `animate` false ise içerik yerinde yenilenir
    /// (saat dakikası, şarkı durumu gibi küçük güncellemeler).
    pub fn set_view(&mut self, gfx: &Gfx, view: View, m: &Model, animate: bool) -> Result<()> {
        let was = self.view;
        self.fx_stop();
        let old_rect = self.pill_rect();
        // Eski içerikleri temizle (önceki geçişten kalanlar).
        for o in self.old.drain(..) {
            if let Ok(p) = self.glass.content.Children() {
                let _ = p.Remove(&o);
            }
        }
        self.view = view;
        let mo = self.motion.clone();
        if view == View::Hidden {
            if animate {
                self.fade_card();
            } else {
                self.close_card(false);
            }
            if let Some(c) = self.content.take() {
                let _ = mo.fade(&c, h!("Opacity"), 0.0, 90, 0);
                self.old.push(c);
            }
            if animate {
                mo.fade(&self.glass.root, h!("Opacity"), 0.0, 160, 0)?;
                mo.scale(&self.glass.root, 0.6, 1.0, 45, 0)?;
            } else {
                self.glass.root.SetOpacity(0.0)?;
            }
            self.hits.clear();
            self.set_region(None);
            // Yarım kalan kaydırma: ada yeniden açılınca kart yerinde dursun.
            self.swipe_in = (0.0, 0.0);
            self.swipe_set(0.0, 0.0);
            let _ = self.glass.content.StopAnimation(h!("Opacity"));
            let _ = self.glass.content.SetOpacity(1.0);
            let _ = self.glass.content.StopAnimation(h!("Scale"));
            let _ = self.glass.content.SetScale(Vector3 { X: 1.0, Y: 1.0, Z: 1.0 });
            // Gizliyken hiçbir şey boşuna dönmesin: söz yoklaması durur, sönen
            // içerik (dalga/ekolayzır ifadeleriyle) sönme bitince ağaçtan çıkar.
            self.lyric_stop();
            unsafe {
                SetTimer(self.hwnd, TIMER_REGION, 480, None);
            }
            return Ok(());
        }

        let (c, base, h) = self.build(gfx, view, m)?;
        let w = base + self.wide;
        if self.shift_want != self.shift {
            self.shift = self.shift_want;
            // Yukarı saklıyken de uygulanır: `slide` yalnızca Y'yi geri getirir,
            // X eski kaymada kalırsa kart kırpma bölgesinden taşıp sağdan kesilir.
            mo.animate(&self.glass.root, h!("Offset.X"), self.win_w / 2.0 + self.shift, 0.85, 50, 0)?;
        }
        self.follow_content(&c, base)?;
        c.SetSize(v2(base, h))?;
        self.glass.content.Children()?.InsertAtTop(&c)?;
        let radius = self.radius_for(h);
        // Camın yüksekliği: çentikte ekranın üstüne taşan kısım da dahil.
        let gh = h + self.lift;
        let grow = view != was;

        if !animate || !grow {
            if let Some(o) = self.content.take() {
                self.glass.content.Children()?.Remove(&o)?;
            }
            if (w, h) != self.size && was != View::Hidden {
                mo.animate(&self.glass.root, h!("Size.X"), w, 0.85, 50, 0)?;
                mo.animate(&self.glass.root, h!("Size.Y"), gh, 0.85, 50, 0)?;
                self.glass.animate_radius(&self.comp, radius, 200, 0)?;
            }
        } else {
            if let Some(o) = self.content.take() {
                mo.fade(&o, h!("Opacity"), 0.0, 90, 0)?;
                self.old.push(o);
            }
            c.SetOpacity(0.0)?;
            c.SetScale(Vector3 { X: 0.94, Y: 0.94, Z: 1.0 })?;
            c.SetCenterPoint(Vector3 { X: base / 2.0, Y: 0.0, Z: 0.0 })?;
            let pop = if was == View::Hidden { self.pop_from.take() } else { None };
            let delay = if pop.is_some() { 130 } else if was == View::Hidden { 60 } else { 110 };
            mo.fade(&c, h!("Opacity"), 1.0, if pop.is_some() { 110 } else { 170 }, delay)?;
            mo.scale(&c, 1.0, 0.75, 45, delay)?;
            if let Some((px, py)) = pop {
                // İki adım (~0,25 sn): farenin altında küçük bir yuvarlak doğar, yuvarlak
                // hâliyle sağa (panelin yerine) kayar, orada panele büyür.
                let d = (30.0 * self.s).round();
                self.glass.root.StopAnimation(h!("Offset"))?;
                self.glass.root.SetOffset(v3(px, py + 4.0 * self.s))?;
                self.glass.root.SetSize(v2(d, d))?;
                self.glass.set_radius(d / 2.0)?;
                self.glass.root.SetScale(Vector3 { X: 1.0, Y: 1.0, Z: 1.0 })?;
                mo.fade(&self.glass.root, h!("Opacity"), 1.0, 60, 0)?;
                mo.animate(&self.glass.root, h!("Offset.X"), self.win_w / 2.0 + self.shift, 1.0, 26, 0)?;
                mo.animate(&self.glass.root, h!("Offset.Y"), self.glass_y(), 1.0, 26, 0)?;
                mo.animate(&self.glass.root, h!("Size.X"), w, 0.8, 34, 95)?;
                mo.animate(&self.glass.root, h!("Size.Y"), gh, 0.8, 36, 95)?;
                self.glass.animate_radius(&self.comp, radius, 140, 95)?;
                // Buzlu cam: içerik süt beyazı bir camın ardından belirir, panel
                // büyüdükçe cam açılır. Tek renkli bir katman; ek yük yok denecek kadar az.
                let veil = self.comp.CreateSpriteVisual()?;
                veil.SetSize(v2(w, h))?;
                veil.SetBrush(&self.comp.CreateColorBrushWithColor(carlui_ui::glass::exact(Rgba(235, 238, 245, 0x55)))?)?;
                c.Children()?.InsertAtTop(&veil)?;
                mo.fade(&veil, h!("Opacity"), 0.0, 240, 150)?;
            } else if was == View::Hidden {
                // Ada belirirken: küçük bir haptan büyüyerek gelir.
                self.glass.root.SetSize(v2(w * 0.6, gh))?;
                self.glass.set_radius(if self.style == IslandStyle::Pill { h / 2.0 } else { radius })?;
                mo.fade(&self.glass.root, h!("Opacity"), 1.0, 140, 0)?;
                self.glass.root.SetScale(Vector3 { X: 0.7, Y: 0.7, Z: 1.0 })?;
                mo.scale(&self.glass.root, 1.0, 0.65, 50, 0)?;
            }
            if pop.is_none() {
                // Genişlerken biraz esnek, küçülürken daha sakin.
                let expanding = h > self.size.1 || w > self.size.0;
                let damp = if expanding { 0.72 } else { 0.86 };
                mo.animate(&self.glass.root, h!("Size.X"), w, damp, 55, 0)?;
                mo.animate(&self.glass.root, h!("Size.Y"), gh, damp, 60, 0)?;
                self.glass.animate_radius(&self.comp, radius, 220, 0)?;
            }
        }
        if was == View::Hidden && !(animate && grow) {
            self.glass.root.SetSize(v2(w, gh))?;
            self.glass.set_radius(radius)?;
            self.glass.root.SetOpacity(1.0)?;
            self.glass.root.SetScale(Vector3 { X: 1.0, Y: 1.0, Z: 1.0 })?;
        }
        self.content = Some(c);
        self.size = (w, h);
        if matches!(view, View::Media | View::MediaFull) || (view == View::Hub && self.hub_media.is_some()) {
            self.swipe_land();
        } else if self.swipe_in != (0.0, 0.0) {
            self.swipe_back();
        }
        // Söz satırında sahne en geniş hâle göre kurulur: hap uzayınca yanlar boş kalmaz,
        // satır değiştikçe sahne baştan başlamaz.
        let fx_w = if self.lyric_stretches() { base + self.wide_max(base) } else { w };
        self.fx_sync(gfx, fx_w, h);
        self.fx_begin();
        if !self.slid_up {
            let new_rect = self.pill_rect();
            let union = RECT {
                left: old_rect.left.min(new_rect.left),
                top: old_rect.top.min(new_rect.top),
                right: old_rect.right.max(new_rect.right),
                bottom: old_rect.bottom.max(new_rect.bottom),
            };
            // Animasyon boyunca eski ve yeni boyutu kapsa; bitince yeni boyuta daralt.
            let r = self.card_region().unwrap_or(if was == View::Hidden { new_rect } else { union });
            self.set_region(Some((r, false)));
            unsafe {
                SetTimer(self.hwnd, TIMER_REGION, 480, None);
            }
        }
        Ok(())
    }

    /// Öndeki pencere maksimize iken adayı yukarı sakla / geri indir.
    pub fn slide(&mut self, up: bool) {
        if self.slid_up == up {
            return;
        }
        self.slid_up = up;
        let y = if up { -(self.size.1 + self.lift + 12.0 * self.s) } else { self.glass_y() };
        let _ = self.motion.animate(&self.glass.root, h!("Offset.Y"), y, if up { 1.0 } else { 0.75 }, 50, 0);
        if up {
            // Bölge hemen boşaltılırsa çizim de kesilir ve ada kaymadan yok
            // olur: kayma bitince (`region_done`) boşaltılır.
            unsafe {
                SetTimer(self.hwnd, TIMER_REGION, 480, None);
            }
        } else {
            self.region_done();
        }
    }

    /// Animasyon bitti: tıklama bölgesini yalnızca hapa daralt.
    pub fn region_done(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_REGION);
        }
        if let Ok(p) = self.glass.content.Children() {
            for o in self.old.drain(..) {
                let _ = p.Remove(&o);
            }
        }
        self.drop_old_cards();
        self.fx_release();
        if self.view == View::Hidden || self.slid_up {
            self.set_region(None);
        } else if let Some(r) = self.card_region() {
            self.set_region(Some((r, false)));
        } else {
            self.set_region(Some((self.pill_rect(), true)));
        }
    }

    /// Açıkken tıklamalar adadan geçip alttaki pencereye (oyuna) gider.
    pub fn click_through(&self, on: bool) {
        unsafe {
            let bits = (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) as isize;
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) as isize;
            if (ex & bits == bits) == on {
                return;
            }
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, (if on { ex | bits } else { ex & !bits }) as _);
            if on {
                let _ = SetLayeredWindowAttributes(self.hwnd, COLORREF(0), 255, LWA_ALPHA);
            }
        }
    }

    /// `None`: hiçbir yer tıklanmaz. `Some((r, round))`: yalnızca r (yuvarlak köşeli).
    fn set_region(&self, r: Option<(RECT, bool)>) {
        unsafe {
            let rgn = match r {
                None => CreateRectRgn(0, 0, 0, 0),
                Some((r, true)) => {
                    // GDI bölgesi kenar yumuşatmaz; hapın tam kenarından keserse köşeler
                    // merdiven gibi görünür. Bölgeyi 2 px dışarı taşırırız ki kesim
                    // görünmeyen saydam alana düşsün, yumuşak kenarı Composition çizsin.
                    const PAD: i32 = 2;
                    let d = (self.radius_for((r.bottom - r.top) as f32) * 2.0) as i32 + PAD * 2;
                    // Çentikte üst köşeler düz: bölgenin üstü pencerenin dışına taşar.
                    let top = if self.lift > 0.0 { r.top - d } else { r.top - PAD };
                    CreateRoundRectRgn(r.left - PAD, top, r.right + PAD + 1, r.bottom + PAD + 1, d, d)
                }
                Some((r, false)) => CreateRectRgn(r.left, r.top, r.right, r.bottom),
            };
            SetWindowRgn(self.hwnd, rgn, true);
        }
    }

    /// Arama açılırken seçim vurgusu baştan başlasın.
    pub fn reset_highlight(&mut self) {
        self.spot_hl = (-1.0, -1.0);
        self.spot_field_h = 0.0;
    }

    /// Basılan düğmeye küçük bir "basma" tepkisi.
    pub fn press(&self, down: bool) {
        let target = if down { 0.97 } else { 1.0 };
        let _ = self.motion.scale(&self.glass.root, target, 0.6, 35, 0);
    }
}

/// Kaydırılan kartın yerine yeni kaynak gelmezse geri dönme süresi.
pub const TIMER_SWIPE: usize = 54;
