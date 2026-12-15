use std::io::Cursor;

use super::*;
use crate::args::Global;
use crate::error::USAGE;
use crate::test_support::TempDir;

fn answer(text: &str) -> (Vec<u8>, bool) {
    let mut prompt = Vec::new();
    let agreed = confirmed("source version x", &mut prompt, &mut Cursor::new(text)).unwrap();
    (prompt, agreed)
}

#[test]
fn only_the_confirmation_word_agrees() {
    let (prompt, agreed) = answer("remove\n");
    assert!(agreed);
    assert!(String::from_utf8(prompt)
        .unwrap()
        .contains("cannot be undone"));
    for declined in ["", "\n", "yes\n", "Remove\n", "remove it\n"] {
        assert!(!answer(declined).1, "{declined:?}");
    }
}

#[test]
fn a_removal_without_reason_is_refused_before_the_question() {
    let data = TempDir::new("history-reason");
    let mut host = Host::open(&Global {
        data: Some(data.path().to_owned()),
        config: None,
        json: false,
    })
    .unwrap();
    let mut prompt = Vec::new();
    let id = uuid::Uuid::new_v4().to_string();
    let error = remove(
        &mut host,
        &id,
        "  ",
        false,
        &mut prompt,
        &mut Cursor::new("remove\n"),
    )
    .err()
    .unwrap();
    assert_eq!(error.code, USAGE);
    assert!(prompt.is_empty());
}
