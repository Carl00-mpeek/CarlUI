//! Ayar sayfaları. Her sayfa `paint(app, painter, flow)` ile satırlarını dizer;
//! değişiklik `Act::Edit` kapanışıyla `Config`'e uygulanır ve hemen kaydedilir.

pub mod admin_keys;
pub mod ai;
pub mod backup;
mod backup_set;
mod applist;
mod clipboard;
mod contacts;
mod cursor;
pub mod display;
mod dock;
mod dock_live;
mod downloads;
mod downloads_folder;
pub mod dock_live_photo;
mod dock_live_photo_job;
pub mod dock_live_thumbs;
pub mod dock_live_weather;
pub mod extension;
mod game;
mod folder_pick;
mod form;
mod general;
mod island;
mod look;
pub mod look_accent;
pub mod looks;
mod looks_io;
pub mod looks_preview;
mod search;
pub mod sensors;
pub mod shortcuts;
pub mod spotify;
mod tools;
pub mod update;
mod update_state;
mod vault;

use crate::{ui::Flow, ui::P, App};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Page {
    General,
    Look,
    Display,
    Dock,
    Island,
    Downloads,
    Search,
    Clipboard,
    Game,
    Shortcuts,
    Vault,
    Tools,
    Ai,
    Update,
}

impl Page {
    pub const ALL: [Page; 14] = [Page::General, Page::Look, Page::Display, Page::Dock, Page::Island, Page::Downloads, Page::Search, Page::Clipboard, Page::Tools, Page::Ai, Page::Game, Page::Vault, Page::Shortcuts, Page::Update];

    pub fn title(self) -> &'static str {
        match self {
            Page::General => carlui_core::t!("Genel", "General"),
            Page::Look => carlui_core::t!("Görünüm", "Appearance"),
            Page::Display => carlui_core::t!("Ekranlar", "Displays"),
            Page::Dock => "Dock",
            Page::Island => carlui_core::t!("Ada ve bildirimler", "Island and notifications"),
            Page::Downloads => carlui_core::t!("İndirmeler", "Downloads"),
            Page::Search => carlui_core::t!("Arama", "Search"),
            Page::Clipboard => carlui_core::t!("Pano", "Clipboard"),
            Page::Game => carlui_core::t!("Oyun modu", "Game mode"),
            Page::Shortcuts => carlui_core::t!("Kısayollar", "Shortcuts"),
            Page::Vault => "Carl Vault",
            Page::Tools => carlui_core::t!("Araçlar", "Tools"),
            Page::Ai => carlui_core::t!("Yapay zekâ", "AI"),
            Page::Update => carlui_core::t!("Güncelleme", "Update"),
        }
    }

    pub fn glyph(self) -> char {
        match self {
            Page::General => '\u{E713}',
            Page::Look => '\u{E790}',
            Page::Display => '\u{E7F4}',
            Page::Dock => '\u{E75B}',
            Page::Island => '\u{EA8F}',
            Page::Downloads => '\u{E896}',
            Page::Search => '\u{E721}',
            Page::Clipboard => '\u{E77F}',
            Page::Game => '\u{E7FC}',
            Page::Shortcuts => '\u{E765}',
            Page::Vault => '\u{E72E}',
            Page::Tools => '\u{E90F}',
            Page::Ai => '\u{E945}',
            Page::Update => '\u{E895}',
        }
    }

    /// Sayfanın dilden bağımsız adı (`from_arg` geri çevirir).
    pub fn arg(self) -> &'static str {
        match self {
            Page::General => "general",
            Page::Look => "look",
            Page::Display => "display",
            Page::Dock => "dock",
            Page::Island => "island",
            Page::Downloads => "downloads",
            Page::Search => "search",
            Page::Clipboard => "clipboard",
            Page::Game => "game",
            Page::Shortcuts => "shortcuts",
            Page::Vault => "vault",
            Page::Tools => "tools",
            Page::Ai => "ai",
            Page::Update => "update",
        }
    }

    /// `--page` argümanındaki ad.
    pub fn from_arg(s: &str) -> Option<Page> {
        Some(match s.to_lowercase().as_str() {
            "general" | "genel" => Page::General,
            "look" | "theme" | "gorunum" | "görünüm" => Page::Look,
            "display" | "displays" | "ekran" | "ekranlar" | "brightness" | "parlaklik" | "parlaklık" => Page::Display,
            "dock" => Page::Dock,
            "island" | "ada" | "sensors" | "sicaklik" | "sıcaklık" => Page::Island,
            "downloads" | "indirmeler" | "indirme" => Page::Downloads,
            "search" | "arama" => Page::Search,
            "clipboard" | "pano" => Page::Clipboard,
            "game" | "oyun" => Page::Game,
            "shortcuts" | "kisayollar" | "kısayollar" => Page::Shortcuts,
            "vault" | "kasa" => Page::Vault,
            "tools" | "araclar" | "araçlar" => Page::Tools,
            "replay" | "kayit" | "kayıt" | "tekrar" => Page::Tools,
            "ai" | "yapay-zeka" | "yz" => Page::Ai,
            "update" | "updates" | "guncelleme" | "güncelleme" => Page::Update,
            _ => return None,
        })
    }
}

pub fn paint(app: &App, p: &mut P, f: &mut Flow) {
    crate::meta::set_page(Some(app.page));
    paint_page(app, app.page, p, f);
    crate::meta::set_page(None);
}

/// `page` sayfasını çizer (arama dizini görünmeyen sayfaları da çizer).
pub fn paint_page(app: &App, page: Page, p: &mut P, f: &mut Flow) {
    match page {
        Page::General => general::paint(app, p, f),
        Page::Look => look::paint(app, p, f),
        Page::Display => display::paint(app, p, f),
        Page::Dock => dock::paint(app, p, f),
        Page::Island => island::paint(app, p, f),
        Page::Downloads => downloads::paint(app, p, f),
        Page::Search => search::paint(app, p, f),
        Page::Clipboard => clipboard::paint(app, p, f),
        Page::Game => game::paint(app, p, f),
        Page::Shortcuts => shortcuts::paint(app, p, f),
        Page::Vault => vault::paint(app, p, f),
        Page::Tools => tools::paint(app, p, f),
        Page::Ai => ai::paint(app, p, f),
        Page::Update => update::paint(app, p, f),
    }
    f.flush(p);
}
