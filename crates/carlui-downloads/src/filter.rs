//! Soldaki süzgeçler (Tümü, Sürenler, Bitenler, türler) ve listenin sırası.

use carlui_dl::{
    store::{Item, State},
    Category,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Live,
    Done,
    Kind(Category),
}

impl Filter {
    pub const LIST: [Filter; 9] = [
        Filter::All,
        Filter::Live,
        Filter::Done,
        Filter::Kind(Category::ALL[0]),
        Filter::Kind(Category::ALL[1]),
        Filter::Kind(Category::ALL[2]),
        Filter::Kind(Category::ALL[3]),
        Filter::Kind(Category::ALL[4]),
        Filter::Kind(Category::ALL[5]),
    ];

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => t!("Tümü", "All"),
            Filter::Live => t!("Sürenler", "In progress"),
            Filter::Done => t!("Bitenler", "Finished"),
            Filter::Kind(c) => c.label(),
        }
    }

    pub fn glyph(self) -> char {
        match self {
            Filter::All => '\u{E8FD}',
            Filter::Live => '\u{E896}',
            Filter::Done => '\u{E73E}',
            Filter::Kind(c) => glyph(c),
        }
    }

    pub fn matches(self, it: &Item) -> bool {
        match self {
            Filter::All => true,
            Filter::Live => it.state.live(),
            Filter::Done => it.state == State::Done,
            Filter::Kind(c) => Category::of(&it.name) == c,
        }
    }
}

/// Dosya türünün simgesi.
pub fn glyph(c: Category) -> char {
    match c {
        Category::Programs => '\u{ECAA}',
        Category::Compressed => '\u{F012}',
        Category::Music => '\u{E8D6}',
        Category::Video => '\u{E714}',
        Category::Documents => '\u{E8A5}',
        Category::Other => '\u{E7C3}',
    }
}

/// Süzgece uyan kayıtların sıraları; en yeni üstte.
pub fn view(items: &[Item], f: Filter) -> Vec<usize> {
    let mut v: Vec<usize> = (0..items.len()).filter(|&i| f.matches(&items[i])).collect();
    v.sort_by_key(|&i| std::cmp::Reverse((items[i].added, items[i].id)));
    v
}

pub fn count(items: &[Item], f: Filter) -> usize {
    items.iter().filter(|it| f.matches(it)).count()
}
