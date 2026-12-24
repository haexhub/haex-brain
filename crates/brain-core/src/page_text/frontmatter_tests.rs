use super::{parse, MetadataError, Property};

fn property(key: &str, value: &str, position: usize) -> Property {
    Property {
        key: key.into(),
        value: value.into(),
        position,
    }
}

#[test]
fn a_flat_key_gives_one_property_at_position_zero() {
    assert_eq!(
        parse("title: A page\nstatus: draft\n").unwrap(),
        [
            property("title", "A page", 0),
            property("status", "draft", 0)
        ]
    );
}

#[test]
fn an_inline_list_gives_one_property_per_value_in_order() {
    assert_eq!(
        parse("tags: [b, a, c]\n").unwrap(),
        [
            property("tags", "b", 0),
            property("tags", "a", 1),
            property("tags", "c", 2)
        ]
    );
}

#[test]
fn a_dash_list_gives_one_property_per_value_in_order() {
    assert_eq!(
        parse("aliases:\n  - One\n  - Two\nnext: x\n").unwrap(),
        [
            property("aliases", "One", 0),
            property("aliases", "Two", 1),
            property("next", "x", 0)
        ]
    );
}

#[test]
fn quotes_around_a_value_are_dropped_and_protect_commas() {
    assert_eq!(
        parse("a: \"x: y\"\nb: ['p, q', r]\n").unwrap(),
        [
            property("a", "x: y", 0),
            property("b", "p, q", 0),
            property("b", "r", 1)
        ]
    );
}

#[test]
fn empty_inline_lists_and_quoted_empty_items_are_distinct() {
    assert_eq!(
        parse("empty: []\nquoted: [\"\"]\n").unwrap(),
        [property("quoted", "", 0)]
    );
}

#[test]
fn whitespace_inside_quoted_inline_items_is_preserved() {
    assert_eq!(
        parse("items: [\" padded \", plain ]\n").unwrap(),
        [
            property("items", " padded ", 0),
            property("items", "plain", 1),
        ]
    );
}

#[test]
fn comments_between_dash_list_items_are_skipped() {
    assert_eq!(
        parse("tags:\n  - a\n  # indented\n# unindented\n  - b\n").unwrap(),
        [property("tags", "a", 0), property("tags", "b", 1),]
    );
}

#[test]
fn nested_sequences_and_nested_dash_lists_are_refused() {
    for text in ["items:\n  - [a, b]\n", "items:\n  - first\n    - nested\n"] {
        assert!(matches!(parse(text), Err(MetadataError::Nested { key }) if key == "items"));
    }
}

#[test]
fn blank_lines_and_comments_are_skipped() {
    assert_eq!(
        parse("\n# note\na: 1\n\n").unwrap(),
        [property("a", "1", 0)]
    );
}

#[test]
fn a_key_without_a_value_has_an_empty_value() {
    assert_eq!(
        parse("a:\nb: 1\n").unwrap(),
        [property("a", "", 0), property("b", "1", 0)]
    );
}

#[test]
fn values_that_look_like_numbers_dates_or_booleans_stay_the_text_that_was_written() {
    assert_eq!(
        parse("rating: 007\nread: 2026-11-03\ndone: true\nratio: 1e3\nchoice: yes\n").unwrap(),
        [
            property("rating", "007", 0),
            property("read", "2026-11-03", 0),
            property("done", "true", 0),
            property("ratio", "1e3", 0),
            property("choice", "yes", 0),
        ]
    );
}

#[test]
fn a_property_named_type_is_a_key_like_any_other() {
    assert_eq!(
        parse("type: Buch\nstatus: gelesen\n").unwrap(),
        [
            property("type", "Buch", 0),
            property("status", "gelesen", 0)
        ]
    );
}

#[test]
fn a_nested_mapping_is_refused_with_the_key_named() {
    let error = parse("outer:\n  inner: 1\n").unwrap_err();
    assert_eq!(
        error,
        MetadataError::Nested {
            key: "outer".into()
        }
    );
    let message = error.to_string();
    assert!(
        message.contains("flat keys, scalar values or lists"),
        "{message}"
    );
    assert!(message.contains("outer"), "{message}");
}

#[test]
fn an_inline_mapping_is_refused_with_the_key_named() {
    assert_eq!(
        parse("outer: {a: 1}\n").unwrap_err(),
        MetadataError::Nested {
            key: "outer".into()
        }
    );
}

#[test]
fn a_list_item_that_is_a_mapping_is_refused() {
    assert_eq!(
        parse("items:\n  - a: 1\n").unwrap_err(),
        MetadataError::Nested {
            key: "items".into()
        }
    );
}

#[test]
fn a_nested_list_in_an_inline_list_is_refused() {
    assert_eq!(
        parse("items: [a, [b]]\n").unwrap_err(),
        MetadataError::Nested {
            key: "items".into()
        }
    );
}

#[test]
fn a_repeated_key_is_refused() {
    assert_eq!(
        parse("a: 1\na: 2\n").unwrap_err(),
        MetadataError::DuplicateKey { key: "a".into() }
    );
}

#[test]
fn a_line_that_is_no_key_is_refused_with_its_line() {
    assert_eq!(
        parse("a: 1\njust text\n").unwrap_err(),
        MetadataError::NotAKey { line: 2 }
    );
}

#[test]
fn an_unterminated_inline_list_is_refused() {
    assert_eq!(
        parse("a: [x, y\n").unwrap_err(),
        MetadataError::MalformedList { key: "a".into() }
    );
}

#[test]
fn an_unterminated_quote_in_an_inline_list_is_malformed() {
    assert_eq!(
        parse("a: [\"open]\n").unwrap_err(),
        MetadataError::MalformedList { key: "a".into() }
    );
}

#[test]
fn an_empty_block_has_no_properties() {
    assert!(parse("").unwrap().is_empty());
}

fn list(line: &str) -> Vec<String> {
    let properties = parse(line).unwrap();
    properties.into_iter().map(|p| p.value).collect()
}

#[test]
fn a_doubled_single_quote_is_one_quote() {
    assert_eq!(list("a: ['it''s', b]\n"), ["it's", "b"]);
    assert_eq!(list("a: 'it''s'\n"), ["it's"]);
}

#[test]
fn text_after_a_closing_quote_is_malformed() {
    for line in ["a: ['x' y, z]\n", "a: [\"x\"y]\n"] {
        assert_eq!(
            parse(line).unwrap_err(),
            MetadataError::MalformedList { key: "a".into() },
            "{line}"
        );
    }
}

#[test]
fn a_comma_after_the_last_item_adds_no_item() {
    assert_eq!(list("a: [b, c, ]\n"), ["b", "c"]);
    assert_eq!(list("a: ['b',]\n"), ["b"]);
    assert_eq!(list("a: [b, '']\n"), ["b", ""]);
}
