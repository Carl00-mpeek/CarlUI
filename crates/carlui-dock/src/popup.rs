//! Bu modül dock'un üstünde beliren iki küçük yüzeyi çözüyor:
//! - **Etiket:** Fare bir ikonun üstündeyken uygulamanın adını gösteren cam hap.
//! - **Önizleme:** Açık penceresi olan bir ikonda kısa bir beklemeden sonra
//!   her pencere için başlık + canlı küçük resim. Küçük resimler DWM
//!   thumbnail'larıdır: içerik Windows'un compositor'ünde canlı çizilir, bu
//!   süreç kare kopyalamaz. Karta tıklamak pencereyi öne getirir, × kapatır.
//!   Uygulamanın medya oturumu varsa altta önceki / oynat / sonraki düğmeleri olur.
//!   Discord'da mikrofon / kulaklık / ekran paylaşma düğmeleri olur (bkz. `discord`).
//!
//! Ayrı bir pencere kullanılmasının sebebi, dock penceresinin tıklanabilir
//! bölgesinin pill ile sınırlı olmasıdır.

use crate::{
    discord,
    media::{self, Cmd, Session},
};
use carlui_core::{config::DockPosition, theme::Theme};
use carlui_ui::{
    gfx::Gfx,
    glass::{v2, v3, Glass},
    icons,
    motion::Motion,
    text::Text,
};
use windows::{
    core::*,
    Foundation::Numerics::Vector3,
    UI::Composition::{Desktop::DesktopWindowTarget, *},
    Win32::{
        Foundation::*,
        Graphics::Dwm::*,
        System::WinRT::Composition::ICompositorDesktopInterop,
        UI::WindowsAndMessaging::*,
    },
};

/// Spotify'ın akıllı karıştırma (mix) yeşili.
const SPOTIFY_GREEN: carlui_core::theme::Rgba = carlui_core::theme::Rgba(30, 215, 96, 255);
/// Beğenilen şarkının kalbi (adadakiyle aynı).
const LIKE_RED: carlui_core::theme::Rgba = carlui_core::theme::Rgba(255, 56, 86, 255);

/// Discord: mikrofon ya da kulaklık kapalı.
const CALL_RED: carlui_core::theme::Rgba = carlui_core::theme::Rgba(242, 63, 67, 255);
/// Discord: ekran paylaşılıyor.
const CALL_GREEN: carlui_core::theme::Rgba = carlui_core::theme::Rgba(35, 165, 90, 255);

pub const TIMER_THUMBS: usize = 21;
pub const TIMER_HIDE: usize = 22;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Hidden,
    Label,
    Preview,
}

pub enum Action {
    Activate(HWND),
    Close(HWND),
    Media(String, Cmd),
    Call(discord::Cmd),
}

/// Medya simgesi: fırça hazır tutulur, oynat / duraklat değişiminde yeniden çizilmez.
struct Glyph {
    brush: CompositionBrush,
    w: f32,
    h: f32,
}

impl Glyph {
    fn put(&self, v: &SpriteVisual, center: (f32, f32)) -> Result<()> {
        v.SetBrush(&self.brush)?;
        v.SetSize(v2(self.w, self.h))?;
        v.SetOffset(v3((center.0 - self.w / 2.0).round(), (center.1 - self.h / 2.0).round()))
    }
}

struct Button {
    cmd: Cmd,
    rect: RECT,
    center: (f32, f32),
    on: bool,
    hl: ShapeVisual,
    icon: SpriteVisual,
    /// Karıştır / döngü: açıkken simgenin altındaki nokta ve rengi.
    dot: Option<(ShapeVisual, CompositionColorBrush)>,
    /// Beğen (kalp): içini dolduran kırmızı kalp ve en son çizilen durum
    /// (aynı durum yeniden gelince süren animasyon kesilmesin diye).
    fill: Option<(SpriteVisual, Option<bool>)>,
    /// Discord kulaklığı: kapalıyken üstündeki çapraz çizgi (simge fontunda yok).
    slash: Option<ShapeVisual>,
}

struct Card {
    src: HWND,
    rect: RECT,
    close_rect: RECT,
    thumb: isize,
    thumb_rect: RECT,
    hl: ShapeVisual,
    close: SpriteVisual,
    title: String,
    title_v: SpriteVisual,
    title_max: f32,
    buttons: Vec<Button>,
}

pub struct Popup {
    pub hwnd: HWND,
    comp: Compositor,
    motion: Motion,
    theme: Theme,
    s: f32,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    text: Text,
    pub mode: Mode,
    pub key: String,
    pub windows: Vec<HWND>,
    cards: Vec<Card>,
    hovered: Option<usize>,
    /// (kart, düğme) sırası.
    hovered_button: Option<(usize, usize)>,
    pub mouse_inside: bool,
    close_surface: CompositionDrawingSurface,
    media: Option<Session>,
    /// Medya düğmelerinin durduğu kart (medyası olan pencere).
    media_card: Option<usize>,
    /// [oynat, duraklat]
    play_glyphs: Vec<Glyph>,
    /// [karıştır, karıştır (mix, yeşil), döngü, tek şarkı döngüsü]
    extra_glyphs: Vec<Glyph>,
    /// [boş kalp, kırmızı kalp çizgisi, kırmızı dolu kalp]
    like_glyphs: Vec<Glyph>,
    /// Discord'un durumu ve düğmelerinin durduğu kart (ana penceresi).
    call: Option<discord::State>,
    call_card: Option<usize>,
    /// [mikrofon, kapalı, kulaklık, kapalı, ekran, paylaşılıyor]
    call_glyphs: Vec<Glyph>,
    /// Dock'un kenarı: yüzey ikonun üstüne mi yanına mı açılır.
    pub side: DockPosition,
}

/// Beğenince: kırmızının kalbi doldurma süresi, sonra kalbin büyüyüp dönmesi (ms).
const LIKE_FILL_MS: i64 = 260;
const LIKE_BEAT_MS: i64 = 320;

/// Beğeni animasyonunun ölçek kareleri (0–1 arası an, ölçek): dolgu ortadan
/// `LIKE_FILL_MS`'de dolar, sonra kalp büyüyüp eski boyuna döner. Dolgu da
/// büyüme için aynı izi kullanır: aynı özellikteki ikinci bir animasyon
/// ilkini keserdi.
fn like_frames() -> [(f32, f32); 3] {
    let total = (LIKE_FILL_MS + LIKE_BEAT_MS) as f32;
    let fill = LIKE_FILL_MS as f32 / total;
    let peak = (LIKE_FILL_MS as f32 + 0.45 * LIKE_BEAT_MS as f32) / total;
    [(fill, 1.0), (peak, 1.3), (1.0, 1.0)]
}

/// Beğenince: dolgu 0'dan dolar; çizgi dolunca dolguyla birlikte "atar".
fn like_beat(motion: &Motion, fill: &SpriteVisual, icon: &SpriteVisual, center: (f32, f32)) -> Result<()> {
    let frames = like_frames();
    let ms = LIKE_FILL_MS + LIKE_BEAT_MS;
    fill.SetScale(Vector3 { X: 0.0, Y: 0.0, Z: 1.0 })?;
    motion.scale_keys(fill, &frames, ms, 0)?;
    let off = icon.Offset()?;
    icon.SetCenterPoint(Vector3 { X: center.0 - off.X, Y: center.1 - off.Y, Z: 0.0 })?;
    icon.SetScale(Vector3 { X: 1.0, Y: 1.0, Z: 1.0 })?;
    // Çizgi dolma süresince 1'de kalır (ilk kare), sonra atar.
    motion.scale_keys(icon, &[(frames[0].0, 1.0), frames[1], frames[2]], ms, 0)
}

fn contains(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

impl Popup {
    pub fn new(gfx: &Gfx, hwnd: HWND, theme: &Theme, s: f32) -> Result<Self> {
        let comp = gfx.comp.clone();
        let target = unsafe { comp.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, true)? };
        let root = comp.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        let cs = (18.0 * s).round();
        let close_surface = gfx.surface(cs, cs, |dc| icons::draw_close(dc, cs, &gfx.round_stroke))?;
        Ok(Self {
            hwnd,
            motion: Motion::new(&comp, theme),
            comp,
            theme: *theme,
            s,
            _target: target,
            root,
            text: Text::new()?,
            mode: Mode::Hidden,
            key: String::new(),
            windows: Vec::new(),
            cards: Vec::new(),
            hovered: None,
            hovered_button: None,
            mouse_inside: false,
            close_surface,
            media: None,
            media_card: None,
            play_glyphs: Vec::new(),
            extra_glyphs: Vec::new(),
            like_glyphs: Vec::new(),
            call: None,
            call_card: None,
            call_glyphs: Vec::new(),
            side: DockPosition::Bottom,
        })
    }

    fn clear(&mut self) {
        for c in self.cards.drain(..) {
            unsafe {
                let _ = DwmUnregisterThumbnail(c.thumb);
            }
        }
        if let Ok(k) = self.root.Children() {
            let _ = k.RemoveAll();
        }
        self.hovered = None;
        self.hovered_button = None;
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_HIDE);
            let _ = KillTimer(self.hwnd, TIMER_THUMBS);
        }
    }

    /// Pencereyi içeriğin etrafına yerleştirir: `anchor` = ikonun üst-orta noktası.
    /// Yan dock'ta `anchor` ikonun iç kenarının ortasıdır; yüzey yanına açılır.
    fn place(&self, w: f32, h: f32, margin: f32, anchor: (i32, i32)) -> (i32, i32, i32, i32) {
        let ww = (w + margin * 2.0).ceil() as i32;
        let wh = (h + margin * 2.0).ceil() as i32;
        let gap = (6.0 * self.s) as i32;
        let mon = carlui_core::win::monitors()
            .into_iter()
            .find(|m| anchor.0 >= m.rect.left - 2 && anchor.0 <= m.rect.right + 2 && anchor.1 >= m.rect.top - 2 && anchor.1 <= m.rect.bottom + 2)
            .or_else(carlui_core::win::primary_monitor)
            .map(|m| m.rect)
            .unwrap_or_default();
        match self.side {
            DockPosition::Bottom => {
                let x = (anchor.0 - ww / 2).clamp(mon.left + 4, (mon.right - ww - 4).max(mon.left));
                (x, anchor.1 - gap - wh, ww, wh)
            }
            side => {
                let x = if side == DockPosition::Left { anchor.0 + gap } else { anchor.0 - gap - ww };
                let y = (anchor.1 - wh / 2).clamp(mon.top + 4, (mon.bottom - wh - 4).max(mon.top));
                (x, y, ww, wh)
            }
        }
    }

    fn reveal(&self, glass: &Glass, w: f32, h: f32, margin: f32, animate: bool) -> Result<()> {
        glass.root.SetSize(v2(w, h))?;
        glass.root.SetOffset(v3(margin, margin))?;
        glass.root.SetCenterPoint(Vector3 { X: w / 2.0, Y: h, Z: 0.0 })?;
        if animate {
            self.root.SetOpacity(0.0)?;
            self.motion.fade(&self.root, h!("Opacity"), 1.0, 120, 0)?;
            glass.root.SetScale(Vector3 { X: 0.92, Y: 0.92, Z: 1.0 })?;
            self.motion.scale(&glass.root, 1.0, 0.8, 40, 0)?;
        } else {
            self.root.SetOpacity(1.0)?;
        }
        Ok(())
    }

    fn show_window(&self, rect: (i32, i32, i32, i32)) {
        unsafe {
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, rect.0, rect.1, rect.2, rect.3, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }

    pub fn show_label(&mut self, gfx: &Gfx, key: &str, name: &str, anchor: (i32, i32)) -> Result<()> {
        let animate = self.mode == Mode::Hidden;
        self.clear();
        self.mode = Mode::Label;
        self.key = key.to_string();
        self.windows.clear();
        let s = self.s;
        let t = self.text.render(gfx, name, 13.0 * s, false, 320.0 * s, 0.95)?;
        let (padx, h, margin) = ((12.0 * s).round(), (28.0 * s).round(), (8.0 * s).round());
        let w = t.width + padx * 2.0;
        let glass = Glass::new(&self.comp, &self.theme, self.theme.corner(w, h, s).round())?;
        let label = self.comp.CreateSpriteVisual()?;
        label.SetSize(v2(t.width, t.height))?;
        label.SetBrush(&self.comp.CreateSurfaceBrushWithSurface(&t.surface)?)?;
        label.SetOffset(v3(padx, ((h - t.height) / 2.0).round()))?;
        glass.content.Children()?.InsertAtTop(&label)?;
        self.root.Children()?.InsertAtTop(&glass.root)?;
        self.reveal(&glass, w, h, margin, animate)?;
        self.show_window(self.place(w, h, margin, anchor));
        Ok(())
    }

    fn glyph(&self, gfx: &Gfx, code: char, size: f32) -> Result<Glyph> {
        let g = self.text.glyph(gfx, code, (size * self.s).round(), 0.95)?;
        Ok(Glyph { brush: self.comp.CreateSurfaceBrushWithSurface(&g.surface)?.cast()?, w: g.width, h: g.height })
    }

    /// Simgeyi verilen renge boyar (simge maske, renk kaynak).
    fn tinted(&self, gfx: &Gfx, code: char, size: f32, c: carlui_core::theme::Rgba) -> Result<Glyph> {
        let g = self.text.glyph(gfx, code, (size * self.s).round(), 1.0)?;
        let mask = self.comp.CreateMaskBrush()?;
        mask.SetMask(&self.comp.CreateSurfaceBrushWithSurface(&g.surface)?)?;
        mask.SetSource(&self.comp.CreateColorBrushWithColor(carlui_ui::glass::exact(c))?)?;
        Ok(Glyph { brush: mask.cast()?, w: g.width, h: g.height })
    }

    /// Fare üstündeyken beliren yuvarlak köşeli zemin.
    fn highlight(&self, brush: &CompositionColorBrush, w: f32, h: f32, radius: f32, x: f32, y: f32) -> Result<ShapeVisual> {
        let geom = self.comp.CreateRoundedRectangleGeometry()?;
        geom.SetSize(v2(w, h))?;
        geom.SetCornerRadius(v2(radius, radius))?;
        let shape = self.comp.CreateSpriteShapeWithGeometry(&geom)?;
        shape.SetFillBrush(brush)?;
        let v = self.comp.CreateShapeVisual()?;
        v.SetSize(v2(w, h))?;
        v.SetOffset(v3(x, y))?;
        v.Shapes()?.Append(&shape)?;
        v.SetOpacity(0.0)?;
        Ok(v)
    }

    pub fn show_preview(&mut self, gfx: &Gfx, key: &str, items: &[(HWND, String)], media: Option<Session>, call: Option<discord::State>, anchor: (i32, i32)) -> Result<()> {
        let animate = self.mode != Mode::Preview || self.key != key;
        self.clear();
        self.mode = Mode::Preview;
        self.key = key.to_string();
        self.windows = items.iter().map(|(h, _)| *h).collect();
        let s = self.s;
        let n = items.len().clamp(1, 6);
        // Düğmeler yalnızca medyası açık olan pencerenin kartında.
        let media_card = media.as_ref().and_then(|m| media::pick(&items.iter().take(n).map(|(_, t)| t.as_str()).collect::<Vec<_>>(), m));
        let media = media.filter(|_| media_card.is_some());
        let call_card = call.and_then(|c| items.iter().take(n).position(|(h, _)| h.0 as isize == c.hwnd));
        let call = call.filter(|_| call_card.is_some());
        let (card_w, thumb_h, title_h) = ((220.0 * s).round(), (124.0 * s).round(), (22.0 * s).round());
        let (pad, gap, inner, margin) = ((8.0 * s).round(), (6.0 * s).round(), (8.0 * s).round(), (8.0 * s).round());
        let close_px = (18.0 * s).round();
        // Karıştır / döngü de varsa beş düğme karta sığsın diye daralır.
        let extras = media.as_ref().is_some_and(|m| m.extras.is_some());
        // Spotify şarkısıysa en sağda beğen (kalp): altı düğme.
        let like = media.as_ref().and_then(|m| m.extras).is_some_and(|x| x.liked.is_some());
        let (btn_w, btn_h, btn_gap) = match (extras, like) {
            (true, true) => ((32.0 * s).round(), (30.0 * s).round(), (2.0 * s).round()),
            (true, false) => ((38.0 * s).round(), (30.0 * s).round(), (2.0 * s).round()),
            _ => ((48.0 * s).round(), (30.0 * s).round(), (4.0 * s).round()),
        };
        let w = n as f32 * card_w + (n - 1) as f32 * gap + pad * 2.0;
        let row = if media.is_some() { 4.0 * s + btn_h } else { 0.0 };
        let (call_w, call_h, call_gap) = ((48.0 * s).round(), (30.0 * s).round(), (4.0 * s).round());
        let call_row = if call.is_some() { 4.0 * s + call_h } else { 0.0 };
        let card_h = inner + title_h + 4.0 * s + thumb_h + row + call_row + inner;
        let h = card_h + pad * 2.0;

        let glass = Glass::new(&self.comp, &self.theme, self.theme.float_corner(s))?;
        let content = glass.content.Children()?;
        let hl_brush = self.comp.CreateColorBrushWithColor(carlui_ui::glass::exact(self.theme.hover))?;
        let close_brush = self.comp.CreateSurfaceBrushWithSurface(&self.close_surface)?;
        let skips = if media.is_some() {
            self.play_glyphs = vec![self.glyph(gfx, '\u{E768}', 15.0)?, self.glyph(gfx, '\u{E769}', 15.0)?];
            self.extra_glyphs = if extras {
                vec![self.glyph(gfx, '\u{E8B1}', 13.0)?, self.tinted(gfx, '\u{E8B1}', 13.0, SPOTIFY_GREEN)?, self.glyph(gfx, '\u{E8EE}', 13.0)?, self.glyph(gfx, '\u{E8ED}', 13.0)?]
            } else {
                Vec::new()
            };
            self.like_glyphs = if like {
                vec![self.glyph(gfx, '\u{EB51}', 13.0)?, self.tinted(gfx, '\u{EB51}', 13.0, LIKE_RED)?, self.tinted(gfx, '\u{EB52}', 13.0, LIKE_RED)?]
            } else {
                Vec::new()
            };
            Some((self.glyph(gfx, '\u{E892}', 13.0)?, self.glyph(gfx, '\u{E893}', 13.0)?))
        } else {
            None
        };
        if call.is_some() {
            self.call_glyphs = vec![
                self.glyph(gfx, '\u{E720}', 15.0)?,
                self.tinted(gfx, '\u{EC54}', 15.0, CALL_RED)?,
                self.glyph(gfx, '\u{E7F6}', 15.0)?,
                self.tinted(gfx, '\u{E7F6}', 15.0, CALL_RED)?,
                self.glyph(gfx, '\u{E7F4}', 15.0)?,
                self.tinted(gfx, '\u{E7F4}', 15.0, CALL_GREEN)?,
            ];
        }
        let to_win = |l: f32, t: f32, r: f32, b: f32| RECT {
            left: (margin + l) as i32,
            top: (margin + t) as i32,
            right: (margin + r) as i32,
            bottom: (margin + b) as i32,
        };

        for (i, (src, title)) in items.iter().take(n).enumerate() {
            let x0 = pad + i as f32 * (card_w + gap);
            let hl = self.highlight(&hl_brush, card_w, card_h, self.theme.corner(card_w, card_h, s), x0, pad)?;
            content.InsertAtTop(&hl)?;

            let title_max = card_w - inner * 2.0 - close_px - 4.0 * s;
            let t = self.text.render(gfx, title, 12.5 * s, false, title_max, 0.92)?;
            let tv = self.comp.CreateSpriteVisual()?;
            tv.SetSize(v2(t.width, t.height))?;
            tv.SetBrush(&self.comp.CreateSurfaceBrushWithSurface(&t.surface)?)?;
            tv.SetOffset(v3(x0 + inner, pad + inner + ((title_h - t.height) / 2.0).round()))?;
            content.InsertAtTop(&tv)?;

            let cx = x0 + card_w - inner - close_px;
            let cy = pad + inner + ((title_h - close_px) / 2.0).round();
            let close = self.comp.CreateSpriteVisual()?;
            close.SetSize(v2(close_px, close_px))?;
            close.SetBrush(&close_brush)?;
            close.SetOffset(v3(cx, cy))?;
            close.SetOpacity(0.0)?;
            content.InsertAtTop(&close)?;

            // Canlı küçük resim: kaynak oranı korunarak kart alanına sığdırılır.
            let (thumb, thumb_rect) = unsafe {
                let thumb = DwmRegisterThumbnail(self.hwnd, *src).unwrap_or(0);
                let size = DwmQueryThumbnailSourceSize(thumb).unwrap_or(SIZE { cx: 16, cy: 9 });
                let (aw, ah) = (card_w - inner * 2.0, thumb_h);
                let k = (aw / size.cx.max(1) as f32).min(ah / size.cy.max(1) as f32);
                let (tw, th) = (size.cx as f32 * k, size.cy as f32 * k);
                let left = margin + x0 + inner + (aw - tw) / 2.0;
                let top = margin + pad + inner + title_h + 4.0 * s + (ah - th) / 2.0;
                (thumb, RECT { left: left as i32, top: top as i32, right: (left + tw) as i32, bottom: (top + th) as i32 })
            };
            let mut buttons = Vec::new();
            if let Some((prev, next)) = skips.as_ref().filter(|_| media_card == Some(i)) {
                let y = pad + inner + title_h + 4.0 * s + thumb_h + 4.0 * s;
                let mut row = vec![(Cmd::Prev, Some(prev)), (Cmd::PlayPause, None), (Cmd::Next, Some(next))];
                if extras {
                    row.insert(0, (Cmd::Shuffle, None));
                    row.push((Cmd::Repeat, None));
                }
                if like {
                    row.push((Cmd::Like, None));
                }
                let k_n = row.len() as f32;
                let left = x0 + ((card_w - btn_w * k_n - btn_gap * (k_n - 1.0)) / 2.0).round();
                for (k, (cmd, glyph)) in row.into_iter().enumerate() {
                    let x = left + k as f32 * (btn_w + btn_gap);
                    let hl = self.highlight(&hl_brush, btn_w, btn_h, self.theme.corner(btn_w, btn_h, s), x, y)?;
                    content.InsertAtTop(&hl)?;
                    let icon = self.comp.CreateSpriteVisual()?;
                    let center = (x + btn_w / 2.0, y + btn_h / 2.0);
                    if let Some(g) = glyph {
                        g.put(&icon, center)?;
                    }
                    // Simge merkezden "pop" yapabilsin (bkz. `pop`).
                    icon.SetCenterPoint(Vector3 { X: 0.0, Y: 0.0, Z: 0.0 })?;
                    // Kalbin dolgusu çizginin altında; ortasından büyüyüp küçülür.
                    let fill = match (cmd, self.like_glyphs.get(2)) {
                        (Cmd::Like, Some(g)) => {
                            let f = self.comp.CreateSpriteVisual()?;
                            g.put(&f, center)?;
                            let off = f.Offset()?;
                            f.SetCenterPoint(Vector3 { X: center.0 - off.X, Y: center.1 - off.Y, Z: 0.0 })?;
                            f.SetScale(Vector3 { X: 0.0, Y: 0.0, Z: 1.0 })?;
                            content.InsertAtTop(&f)?;
                            Some((f, None))
                        }
                        _ => None,
                    };
                    content.InsertAtTop(&icon)?;
                    let dot = if matches!(cmd, Cmd::Shuffle | Cmd::Repeat) {
                        let d = (4.0 * s).round();
                        let brush = self.comp.CreateColorBrushWithColor(carlui_ui::glass::exact(carlui_core::theme::Rgba(255, 255, 255, 0xF0)))?;
                        let v = self.highlight(&brush, d, d, d / 2.0, (center.0 - d / 2.0).round(), (center.1 + 7.0 * s).round())?;
                        content.InsertAtTop(&v)?;
                        Some((v, brush))
                    } else {
                        None
                    };
                    buttons.push(Button { cmd, rect: to_win(x, y, x + btn_w, y + btn_h), center, on: true, hl, icon, dot, fill, slash: None });
                }
            }
            if call_card == Some(i) {
                let y = pad + inner + title_h + 4.0 * s + thumb_h + row + 4.0 * s;
                let left = x0 + ((card_w - call_w * 3.0 - call_gap * 2.0) / 2.0).round();
                for (k, cmd) in [discord::Cmd::Mute, discord::Cmd::Deafen, discord::Cmd::Stream].into_iter().enumerate() {
                    let x = left + k as f32 * (call_w + call_gap);
                    let hl = self.highlight(&hl_brush, call_w, call_h, self.theme.corner(call_w, call_h, s), x, y)?;
                    content.InsertAtTop(&hl)?;
                    let icon = self.comp.CreateSpriteVisual()?;
                    content.InsertAtTop(&icon)?;
                    let center = (x + call_w / 2.0, y + call_h / 2.0);
                    let slash = if cmd == discord::Cmd::Deafen { Some(self.slash(center)?) } else { None };
                    if let Some(v) = &slash {
                        content.InsertAtTop(v)?;
                    }
                    buttons.push(Button { cmd: Cmd::Call(cmd), rect: to_win(x, y, x + call_w, y + call_h), center, on: true, hl, icon, dot: None, fill: None, slash });
                }
            }
            self.cards.push(Card {
                src: *src,
                rect: to_win(x0, pad, x0 + card_w, pad + card_h),
                close_rect: to_win(cx - 2.0, cy - 2.0, cx + close_px + 2.0, cy + close_px + 2.0),
                thumb,
                thumb_rect,
                hl,
                close,
                title: title.clone(),
                title_v: tv,
                title_max,
                buttons,
            });
        }
        self.media = media;
        self.media_card = media_card;
        self.call = call;
        self.call_card = call_card;
        self.paint_media();
        self.paint_call();
        self.root.Children()?.InsertAtTop(&glass.root)?;
        self.reveal(&glass, w, h, margin, animate)?;
        self.show_window(self.place(w, h, margin, anchor));
        // Küçük resimler DWM'de çizilir, animasyona katılamaz; panel yerine oturunca belirsinler.
        unsafe {
            SetTimer(self.hwnd, TIMER_THUMBS, if animate { 140 } else { 1 }, None);
        }
        Ok(())
    }

    /// Düğmeleri `media` durumuna getirir. Karıştır / döngü kapalıyken soluk;
    /// açıkken simge parlak ve altında beyaz nokta; Spotify'ın akıllı
    /// karıştırmasında (mix) simge ve nokta Spotify yeşili.
    fn paint_media(&mut self) {
        let Some(m) = &self.media else { return };
        let x = m.extras.unwrap_or_default();
        for b in self.cards.iter_mut().flat_map(|c| &mut c.buttons).filter(|b| !matches!(b.cmd, Cmd::Call(_))) {
            b.on = match b.cmd {
                Cmd::Prev => m.can_prev,
                Cmd::Next => m.can_next,
                Cmd::PlayPause => true,
                Cmd::Shuffle => x.can_shuffle,
                Cmd::Repeat => x.can_repeat,
                Cmd::Like => x.liked.is_some(),
                Cmd::Call(_) => true,
            };
            let active = match b.cmd {
                Cmd::Shuffle => x.shuffle || x.smart,
                Cmd::Repeat => x.repeat != 0,
                Cmd::Like => x.liked == Some(true),
                _ => true,
            };
            let smart = b.cmd == Cmd::Shuffle && x.smart && b.on;
            let opacity = match (b.on, active) {
                (false, _) => 0.3,
                (true, true) => 1.0,
                (true, false) => 0.5,
            };
            let _ = b.icon.SetOpacity(opacity);
            let glyph = match b.cmd {
                Cmd::PlayPause => self.play_glyphs.get(m.playing as usize),
                Cmd::Shuffle => self.extra_glyphs.get(smart as usize),
                Cmd::Repeat => self.extra_glyphs.get(if x.repeat == 2 { 3 } else { 2 }),
                Cmd::Like => self.like_glyphs.get(active as usize),
                _ => None,
            };
            if let Some(g) = glyph {
                let _ = g.put(&b.icon, b.center);
            }
            // Dolgu yalnızca durum gerçekten değişince ayarlanır: tıklamayla
            // başlayan dolma animasyonu, adadan gelen aynı durumla kesilmesin.
            if let Some((fill, shown)) = &mut b.fill {
                if *shown != x.liked {
                    let k = if x.liked == Some(true) { 1.0 } else { 0.0 };
                    let _ = fill.SetScale(Vector3 { X: k, Y: k, Z: 1.0 });
                    *shown = x.liked;
                }
            }
            if let Some((dot, brush)) = &b.dot {
                let c = if smart { SPOTIFY_GREEN } else { carlui_core::theme::Rgba(255, 255, 255, 0xF0) };
                let _ = brush.SetColor(carlui_ui::glass::exact(c));
                let _ = dot.SetOpacity(if b.on && active { 1.0 } else { 0.0 });
            }
        }
    }

    /// Kulaklığın üstündeki çapraz çizgi, `center` ortada.
    fn slash(&self, center: (f32, f32)) -> Result<ShapeVisual> {
        let (w, h) = ((19.0 * self.s).round(), (1.6 * self.s).max(1.0));
        let brush = self.comp.CreateColorBrushWithColor(carlui_ui::glass::exact(CALL_RED))?;
        let v = self.highlight(&brush, w, h, h / 2.0, center.0 - w / 2.0, center.1 - h / 2.0)?;
        v.SetCenterPoint(Vector3 { X: w / 2.0, Y: h / 2.0, Z: 0.0 })?;
        v.SetRotationAngleInDegrees(45.0)?;
        Ok(v)
    }

    /// Discord düğmelerini `call` durumuna getirir: kapalı mikrofon ve kulaklık
    /// kırmızı, paylaşılan ekran yeşil, sesli kanalda değilken ekran soluk.
    fn paint_call(&mut self) {
        let Some(c) = self.call else { return };
        for b in self.cards.iter_mut().flat_map(|c| &mut c.buttons) {
            let Cmd::Call(cmd) = b.cmd else { continue };
            let (glyph, active) = match cmd {
                discord::Cmd::Mute => (0, c.muted),
                discord::Cmd::Deafen => (2, c.deafened),
                discord::Cmd::Stream => (4, c.stream == Some(true)),
            };
            b.on = cmd != discord::Cmd::Stream || c.stream.is_some();
            let _ = b.icon.SetOpacity(if b.on { 1.0 } else { 0.3 });
            if let Some(g) = self.call_glyphs.get(glyph + active as usize) {
                let _ = g.put(&b.icon, b.center);
            }
            if let Some(v) = &b.slash {
                let _ = v.SetOpacity(if active { 1.0 } else { 0.0 });
            }
        }
    }

    /// Yeni Discord durumunu açık önizlemeye işler. Düğme sırası eklenip
    /// kalkacaksa `false`: önizleme yeniden kurulmalı.
    pub fn update_call(&mut self, call: Option<discord::State>) -> bool {
        let card = call.and_then(|c| self.cards.iter().position(|k| k.src.0 as isize == c.hwnd));
        if card != self.call_card {
            return false;
        }
        self.call = call.filter(|_| card.is_some());
        self.paint_call();
        true
    }

    /// Discord düğmesini komutun sonucunu beklemeden çevirir. Önceki ve beklenen
    /// durum döner; gerçeği sonra `update_call` ile gelir.
    pub fn toggle_call(&mut self, cmd: discord::Cmd) -> Option<(discord::State, discord::State)> {
        let was = self.call?;
        let want = was.next(cmd);
        self.call = Some(want);
        self.paint_call();
        if let Some(b) = self.cards.iter().flat_map(|c| &c.buttons).find(|b| b.cmd == Cmd::Call(cmd)) {
            let _ = self.pop(&b.icon, b.center);
        }
        Some((was, want))
    }

    /// Karıştır / döngü durumunu komutun sonucunu beklemeden ilerletir; simge
    /// hafifçe "pop" yapar. Gerçek durum sonra gelir (adadan ya da SMTC'den).
    pub fn toggle_extra(&mut self, cmd: Cmd) {
        let Some(m) = &mut self.media else { return };
        let Some(x) = m.extras.as_mut() else { return };
        *x = x.next(cmd == Cmd::Shuffle);
        self.paint_media();
        if let Some(b) = self.cards.iter().flat_map(|c| &c.buttons).find(|b| b.cmd == cmd) {
            let _ = self.pop(&b.icon, b.center);
        }
    }

    /// Beğen (kalp): komutun sonucunu beklemeden döner. Beğenince kırmızı
    /// dolgu kalbin ortasından büyüyerek içini doldurur, dolunca kalp bir an
    /// büyüyüp eski boyutuna döner; beğeni kalkınca dolgu ortaya küçülür.
    /// Kalp yoksa `false`.
    pub fn toggle_like(&mut self) -> bool {
        let Some(x) = self.media.as_mut().and_then(|m| m.extras.as_mut()) else { return false };
        let Some(on) = x.liked else { return false };
        let want = Some(!on);
        x.liked = want;
        let Some(b) = self.cards.iter_mut().flat_map(|c| &mut c.buttons).find(|b| b.cmd == Cmd::Like) else { return false };
        let Some((fill, shown)) = &mut b.fill else { return false };
        *shown = want;
        let r = if on { self.motion.scale_keys(fill, &[(1.0, 0.0)], 200, 0) } else { like_beat(&self.motion, fill, &b.icon, b.center) };
        if let Err(e) = r {
            carlui_core::warn!("kalp animasyonu başlatılamadı: {e}");
        }
        self.paint_media();
        true
    }

    /// Açık önizlemenin karıştır/döngü durumu adadan mı geldi (Spotify).
    pub fn extras_from_island(&self) -> bool {
        self.media.as_ref().and_then(|m| m.extras).is_some_and(|x| x.island)
    }

    /// Simgeyi merkezinden küçültüp yaylanarak geri büyütür.
    fn pop(&self, icon: &SpriteVisual, center: (f32, f32)) -> Result<()> {
        let off = icon.Offset()?;
        icon.SetCenterPoint(Vector3 { X: center.0 - off.X, Y: center.1 - off.Y, Z: 0.0 })?;
        icon.SetScale(Vector3 { X: 0.7, Y: 0.7, Z: 1.0 })?;
        self.motion.scale(icon, 1.0, 0.45, 60, 0)
    }

    /// Yeni medya durumunu açık önizlemeye işler. Düğme sırası eklenip kalkacaksa
    /// kart boyu değişir: `false` döner, önizleme yeniden kurulmalı.
    pub fn update_media(&mut self, media: Option<Session>) -> bool {
        let titles: Vec<&str> = self.cards.iter().map(|c| c.title.as_str()).collect();
        let card = media.as_ref().and_then(|m| media::pick(&titles, m));
        // Karıştır / döngü düğmeleri gelip gidiyorsa sıra yeniden dizilmeli.
        // Kalp gelip gidiyorsa da (Spotify şarkısı ↔ bölüm/izin yok).
        let extras = |m: &Option<Session>| m.as_ref().map(|m| (m.extras.is_some(), m.extras.is_some_and(|x| x.liked.is_some())));
        if card != self.media_card || (card.is_some() && extras(&media) != extras(&self.media)) {
            return false;
        }
        let media = media.filter(|_| card.is_some());
        self.media = media;
        self.paint_media();
        true
    }

    /// Oynat / duraklat simgesini komutun sonucunu beklemeden çevirir.
    pub fn toggle_play(&mut self) {
        if let Some(m) = &mut self.media {
            m.playing = !m.playing;
        }
        self.paint_media();
    }

    /// Değişen pencere başlıklarını yeniler (şarkı geçince başlık da değişir).
    pub fn retitle(&mut self, gfx: &Gfx, items: &[(HWND, String)]) -> Result<()> {
        for c in &mut self.cards {
            let Some((_, title)) = items.iter().find(|(h, t)| *h == c.src && *t != c.title) else { continue };
            let t = self.text.render(gfx, title, 12.5 * self.s, false, c.title_max, 0.92)?;
            c.title_v.SetSize(v2(t.width, t.height))?;
            c.title_v.SetBrush(&self.comp.CreateSurfaceBrushWithSurface(&t.surface)?)?;
            c.title = title.clone();
        }
        Ok(())
    }

    pub fn show_thumbs(&self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_THUMBS);
            for c in &self.cards {
                let props = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
                    rcDestination: c.thumb_rect,
                    opacity: 255,
                    fVisible: TRUE,
                    fSourceClientAreaOnly: FALSE,
                    ..Default::default()
                };
                let _ = DwmUpdateThumbnailProperties(c.thumb, &props);
            }
        }
    }

    pub fn hide(&mut self) {
        if self.mode == Mode::Hidden {
            return;
        }
        self.mode = Mode::Hidden;
        // Gizlenen pencereye WM_MOUSELEAVE gelmez (ör. önizleme kartına tıklayınca):
        // bayrak açık kalırsa dock bir daha otomatik gizlenmiyordu.
        self.mouse_inside = false;
        self.hovered = None;
        self.hovered_button = None;
        self.key.clear();
        self.windows.clear();
        for c in self.cards.drain(..) {
            unsafe {
                let _ = DwmUnregisterThumbnail(c.thumb);
            }
        }
        let _ = self.motion.fade(&self.root, h!("Opacity"), 0.0, 100, 0);
        unsafe {
            SetTimer(self.hwnd, TIMER_HIDE, 110, None);
        }
    }

    pub fn finish_hide(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_HIDE);
        }
        if self.mode == Mode::Hidden {
            self.clear();
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }

    pub fn mouse_move(&mut self, x: i32, y: i32) {
        self.mouse_inside = true;
        let card = self.cards.iter().position(|c| contains(&c.rect, x, y));
        self.set_hover(card);
        let button = card.and_then(|i| Some((i, self.cards[i].buttons.iter().position(|b| b.on && contains(&b.rect, x, y))?)));
        self.set_button_hover(button);
    }

    fn set_button_hover(&mut self, idx: Option<(usize, usize)>) {
        if idx == self.hovered_button {
            return;
        }
        let at = |i: Option<(usize, usize)>| i.and_then(|(c, b)| self.cards.get(c)?.buttons.get(b));
        if let Some(old) = at(self.hovered_button) {
            let _ = self.motion.animate(&old.hl, h!("Opacity"), 0.0, 1.0, 35, 0);
        }
        if let Some(new) = at(idx) {
            let _ = self.motion.animate(&new.hl, h!("Opacity"), 1.0, 1.0, 35, 0);
        }
        self.hovered_button = idx;
    }

    fn set_hover(&mut self, idx: Option<usize>) {
        if idx == self.hovered {
            return;
        }
        if let Some(old) = self.hovered.and_then(|i| self.cards.get(i)) {
            let _ = self.motion.animate(&old.hl, h!("Opacity"), 0.0, 1.0, 35, 0);
            let _ = self.motion.fade(&old.close, h!("Opacity"), 0.0, 100, 0);
        }
        if let Some(new) = idx.and_then(|i| self.cards.get(i)) {
            let _ = self.motion.animate(&new.hl, h!("Opacity"), 1.0, 1.0, 35, 0);
            let _ = self.motion.fade(&new.close, h!("Opacity"), 1.0, 100, 0);
        }
        self.hovered = idx;
    }

    pub fn mouse_leave(&mut self) {
        self.mouse_inside = false;
        self.set_hover(None);
        self.set_button_hover(None);
    }

    pub fn click(&self, x: i32, y: i32) -> Option<Action> {
        let c = self.cards.iter().find(|c| contains(&c.rect, x, y))?;
        // Düğme sırasına tıklamak pencereyi öne getirmez, soluk düğme de bir şey yapmaz.
        if let Some(b) = c.buttons.iter().find(|b| contains(&b.rect, x, y)) {
            if let Cmd::Call(cmd) = b.cmd {
                return b.on.then_some(Action::Call(cmd));
            }
            return self.media.as_ref().filter(|_| b.on).map(|m| Action::Media(m.app.clone(), b.cmd));
        }
        Some(if contains(&c.close_rect, x, y) { Action::Close(c.src) } else { Action::Activate(c.src) })
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        self.clear();
    }
}
