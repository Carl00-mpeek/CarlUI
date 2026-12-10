use crate::filter::{count, view, Filter};
use carlui_dl::{
    store::{Item, State},
    Category,
};

fn item(id: u64, name: &str, state: State, added: u64) -> Item {
    Item { id, name: name.into(), state, added, ..Default::default() }
}

fn sample() -> Vec<Item> {
    vec![
        item(1, "kur.exe", State::Done, 100),
        item(2, "film.mp4", State::Running, 300),
        item(3, "arsiv.zip", State::Failed, 200),
        item(4, "sarki.mp3", State::Paused, 300),
    ]
}

#[test]
fn newest_first() {
    let v = view(&sample(), Filter::All);
    let ids: Vec<u64> = v.iter().map(|&i| sample()[i].id).collect();
    assert_eq!(ids, vec![4, 2, 3, 1]);
}

#[test]
fn filters_match() {
    let s = sample();
    assert_eq!(count(&s, Filter::All), 4);
    assert_eq!(count(&s, Filter::Live), 2);
    assert_eq!(count(&s, Filter::Done), 1);
    assert_eq!(count(&s, Filter::Kind(Category::Programs)), 1);
    assert_eq!(count(&s, Filter::Kind(Category::Compressed)), 1);
}

#[test]
fn list_has_every_category() {
    for c in Category::ALL {
        assert!(Filter::LIST.contains(&Filter::Kind(c)));
    }
}
