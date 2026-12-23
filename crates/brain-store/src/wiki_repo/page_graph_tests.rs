use super::mentions;

#[test]
fn a_title_is_mentioned_as_whole_words_in_any_case() {
    assert!(mentions("Das Pendel schwingt.", "Pendel"));
    assert!(mentions("das pendel", "PENDEL"));
    assert!(mentions(
        "Ein mathematisches Pendel.",
        "mathematisches pendel"
    ));
    assert!(mentions("(Pendel)", "Pendel"));
    assert!(!mentions("Das Doppelpendel schwingt.", "Pendel"));
    assert!(!mentions("Pendelt es?", "Pendel"));
    assert!(!mentions("Nichts.", "Pendel"));
    assert!(!mentions("Text", "  "));
}
