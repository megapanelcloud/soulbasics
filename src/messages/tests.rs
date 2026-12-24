use std::collections::BTreeMap;

use super::*;

#[test]
fn patterns_are_filled() {
    assert_eq!(fill("%s pays %s 100%%", &["a", "b"]), "a pays b 100%");
    assert_eq!(fill("%2$s before %1$s", &["a", "b"]), "b before a");
}

/// Keys and how many values each text takes.
fn texts(file: &str) -> BTreeMap<String, usize> {
    file.lines()
        .filter_map(|l| l.trim().strip_prefix('"')?.split_once("\": \""))
        .map(|(key, text)| {
            let values = text.replace("%%", "").matches('%').count();
            (key.to_owned(), values)
        })
        .collect()
}

#[test]
fn every_language_has_every_key_and_value() {
    let english = texts(include_str!("../../lang/en_us.json"));
    assert_eq!(english, texts(include_str!("../../lang/de.json")));
    assert!(english.keys().all(|k| k.starts_with("soulbasics.")));
}

#[test]
fn every_hint_has_a_place_in_its_text() {
    let english = texts(include_str!("../../lang/en_us.json"));
    for key in [
        "money.pay-off",
        "tpa.off",
        "error.no-homes",
        "error.no-home",
        "error.home-limit",
        "error.no-warp",
        "error.no-kit",
    ] {
        assert!(!hints(key).is_empty());
        let values = english.get(&format!("soulbasics.{key}"));
        assert!(values.is_some_and(|&n| n >= hints(key).len()), "{key}");
    }
}

#[test]
fn the_shipped_look_is_the_default() {
    let (look, problems) = Look::read(include_str!("../../config.toml"));
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(look, Look::default());
}

#[test]
fn a_wrong_look_keeps_the_default() {
    let file = "[messages]\nprefix = 5\ncolor = \"blueish\"\nsounds = false";
    let (look, problems) = Look::read(file);
    assert_eq!(look.prefix, "Basics");
    assert!(!look.sounds);
    assert_eq!(problems.len(), 2);
}
