use uuid::Uuid;

use super::{parse, ClaimRef, LinkRef, PageTextError, MAX_TEXT_BYTES};
use crate::ids::ClaimId;
use crate::lang::{SentenceRules, Vocabulary};

const CLAIM_A: &str = "0192f1d6-7c1a-7b3e-9d6e-5a1c2b3d4e5f";
const CLAIM_B: &str = "0192f1d6-7c1a-7b3e-9d6e-5a1c2b3d4e60";

fn rules() -> SentenceRules {
    Vocabulary::builtin()
        .unwrap()
        .language("de")
        .unwrap()
        .sentences
        .clone()
}

fn id(text: &str) -> ClaimId {
    ClaimId::from_uuid(Uuid::parse_str(text).unwrap())
}

fn link(target: &str, heading: Option<&str>, alias: Option<&str>, embed: bool) -> LinkRef {
    LinkRef {
        target: target.into(),
        heading: heading.map(Into::into),
        alias: alias.map(Into::into),
        embed,
    }
}

fn parsed(text: &str) -> super::ParsedText {
    parse(text, &rules()).unwrap()
}

#[test]
fn wiki_links_give_a_row_with_heading_alias_and_embed() {
    let text = "[[Page]] [[Page|Alias]] [[Page#Section|Alias]] [[Page#Section]] ![[Page]]";
    assert_eq!(
        parsed(text).links,
        [
            link("Page", None, None, false),
            link("Page", None, Some("Alias"), false),
            link("Page", Some("Section"), Some("Alias"), false),
            link("Page", Some("Section"), None, false),
            link("Page", None, None, true),
        ]
    );
}

#[test]
fn the_same_link_written_twice_is_one_row() {
    assert_eq!(parsed("[[Page]] and again [[Page]]").links.len(), 1);
}

#[test]
fn a_nested_ordinary_link_does_not_close_its_wiki_alias() {
    let result = parsed("[[Page|an ![ordinary](https://example.org/image.png) alias]]");
    assert_eq!(
        result.links,
        [link("Page", None, Some("an ordinary alias"), false)]
    );
}

#[test]
fn a_link_to_a_section_of_the_own_page_is_no_row() {
    assert!(parsed("see [[#Section]]").links.is_empty());
}

#[test]
fn spaces_around_a_target_and_a_heading_are_dropped() {
    assert_eq!(
        parsed("[[ Page # Section ]]").links,
        [link("Page", Some("Section"), None, false)]
    );
}

#[test]
fn a_section_link_does_not_make_its_heading_a_tag() {
    let result = parsed("[[Page#Section]] and [a #b](https://example.org)");
    assert!(result.tags.is_empty());
}

#[test]
fn claim_references_in_text_and_as_embed_are_rows() {
    let text = format!("A fact {{{{claim:{CLAIM_A}}}}} here.\n\n![[claim:{CLAIM_B}]]");
    assert_eq!(
        parsed(&text).claim_refs,
        [
            ClaimRef {
                claim_id: id(CLAIM_A),
                embed: false
            },
            ClaimRef {
                claim_id: id(CLAIM_B),
                embed: true
            },
        ]
    );
}

#[test]
fn a_claim_embed_is_a_claim_reference_and_no_page_link() {
    let result = parsed(&format!("![[claim:{CLAIM_A}]]"));
    assert!(result.links.is_empty());
    assert_eq!(result.claim_refs.len(), 1);
}

#[test]
fn a_malformed_claim_marker_stays_plain_text() {
    let result = parsed("x {{claim:not-an-id}} {{claim:}} {{claim}}");
    assert!(result.claim_refs.is_empty());
}

#[test]
fn a_malformed_claim_candidate_does_not_hide_a_later_valid_marker() {
    let text = format!(
        "{{{{claim:{} trailing}}}} {{{{claim:{CLAIM_A}}}}}",
        "x".repeat(36)
    );
    assert_eq!(parsed(&text).claim_refs.len(), 1);
}

#[test]
fn claim_references_in_code_are_ignored() {
    let text = format!("`{{{{claim:{CLAIM_A}}}}}`\n\n```\n{{{{claim:{CLAIM_A}}}}}\n```\n");
    assert!(parsed(&text).claim_refs.is_empty());
}

#[test]
fn links_and_tags_in_code_are_ignored() {
    let text = "`[[Page]] #tag`\n\n```\n[[Page]] #tag\n```\n\n    [[Page]] #tag\n";
    let result = parsed(text);
    assert!(result.links.is_empty());
    assert!(result.tags.is_empty());
}

#[test]
fn tags_are_read_in_text_and_in_headings_in_order_without_repeats() {
    let result = parsed("# Title #first\n\nText #second and #first and (#third) and #a/b-c_d.");
    assert_eq!(result.tags, ["first", "second", "third", "a/b-c_d"]);
}

#[test]
fn a_tag_is_lowercased() {
    assert_eq!(parsed("#Rust #RUST").tags, ["rust"]);
}

#[test]
fn a_heading_marker_a_number_and_a_word_part_are_no_tags() {
    let result =
        parsed("# Heading\n\n#2024 and C#, a#b, # alone, https://example.org/#frag, \\#escaped");
    assert!(result.tags.is_empty(), "{:?}", result.tags);
}

#[test]
fn a_tag_after_emphasis_is_read_only_when_a_space_separates_it() {
    assert_eq!(parsed("*b* #yes").tags, ["yes"]);
    assert!(parsed("*b*#no").tags.is_empty());
}

#[test]
fn a_tag_run_continues_across_inline_formatting() {
    assert_eq!(parsed("A #fo**ob**ar tag.").tags, ["foobar"]);
}

#[test]
fn raw_html_outside_code_is_refused_with_its_position() {
    for text in ["a <b>x</b> c", "<div>x</div>\n\ny"] {
        assert!(
            matches!(parse(text, &rules()), Err(PageTextError::RawHtml { .. })),
            "{text}"
        );
    }
    let Err(PageTextError::RawHtml { line, offset }) = parse("one\n\ntwo <b>x</b>", &rules())
    else {
        panic!("expected raw HTML");
    };
    assert_eq!((line, offset), (3, 9));
}

#[test]
fn the_refusal_of_raw_html_says_why() {
    let error = parse("<i>x</i>", &rules()).unwrap_err();
    assert!(error.to_string().contains("raw HTML"), "{error}");
}

#[test]
fn html_written_in_code_or_as_an_autolink_is_accepted() {
    for text in [
        "`<b>`",
        "```html\n<div>x</div>\n```",
        "<https://example.org>",
        "a < b and 3 > 2",
    ] {
        assert!(parse(text, &rules()).is_ok(), "{text}");
    }
}

#[test]
fn a_text_of_exactly_256_kib_is_accepted_and_one_byte_more_is_refused() {
    assert_eq!(MAX_TEXT_BYTES, 262_144);
    let at_limit = "a".repeat(MAX_TEXT_BYTES);
    assert!(parse(&at_limit, &rules()).is_ok());
    let error = parse(&format!("{at_limit}a"), &rules()).unwrap_err();
    assert_eq!(error, PageTextError::TooLong { bytes: 262_145 });
    assert!(
        error.to_string().contains("at most 256 KiB of text"),
        "{error}"
    );
}

#[test]
fn the_size_is_counted_in_bytes_not_characters() {
    let text = "ä".repeat(MAX_TEXT_BYTES / 2 + 1);
    assert!(matches!(
        parse(&text, &rules()),
        Err(PageTextError::TooLong { .. })
    ));
}

#[test]
fn identical_input_gives_identical_results() {
    let text = format!(
        "---\nk: v\n---\n\n# H #t\n\nSatz eins {{{{claim:{CLAIM_A}}}}}. Siehe [[B|b]] und ![[C]].\n"
    );
    assert_eq!(parsed(&text), parsed(&text));
}

#[test]
fn metadata_properties_come_with_the_body() {
    let result = parsed("---\ntitle: Foo\ntags: [a, b]\n---\n\nBody #t\n");
    assert_eq!(result.properties.len(), 3);
    assert_eq!(result.tags, ["t"]);
}

#[test]
fn a_nested_metadata_value_refuses_the_save() {
    let error = parse("---\nouter:\n  inner: 1\n---\n\nBody", &rules()).unwrap_err();
    assert!(matches!(error, PageTextError::Metadata(_)));
    assert!(error.to_string().contains("outer"), "{error}");
}

#[test]
fn an_unterminated_metadata_block_refuses_the_save() {
    let error = parse("---\ntitle: Foo\n\nBody", &rules()).unwrap_err();
    assert!(matches!(error, PageTextError::Metadata(_)));
}

#[test]
fn text_without_a_metadata_block_has_no_properties() {
    assert!(parsed("Body only").properties.is_empty());
}

#[test]
fn an_empty_text_parses_to_nothing() {
    let result = parsed("");
    assert!(result.links.is_empty() && result.claim_refs.is_empty() && result.tags.is_empty());
    assert!(result.properties.is_empty() && result.statements.is_empty());
}

#[test]
fn odd_input_is_read_or_refused_and_never_panics() {
    let big = format!("[[A]] #t {{{{claim:{CLAIM_A}}}}}. ").repeat(MAX_TEXT_BYTES / 60);
    for text in [
        "[[",
        "]]",
        "[[]]",
        "![[",
        "{{claim:",
        "{{claim:}}",
        "#",
        "##",
        "\\",
        "- ",
        "> ",
        "---",
        "---\n---",
        "ä[[ö#ü|ß]]ä",
        "[[a|]]",
        "[[#]]",
        "[[|x]]",
        "* [[A]]\n  * #b\n    * {{claim:x}}",
        "a\r\nb\r\n\r\nc",
        big.as_str(),
    ] {
        let _ = parse(text, &rules());
    }
}

#[test]
fn a_block_between_rules_further_down_is_text_and_no_metadata() {
    let text = "Vorher.\n\n---\nstatus: draft #tag\n---\n\nNachher.";
    let read = parsed(text);
    assert_eq!(read.properties, []);
    assert_eq!(read.tags, ["tag"]);
}

#[test]
fn only_the_first_block_is_metadata_and_offsets_stay_on_the_whole_text() {
    let text = "---\na: b\n---\nEin Satz.\n\n---\nc: d\n---\n";
    let read = parsed(text);
    assert_eq!(read.properties.len(), 1);
    assert_eq!(&text[read.statements[0].range.clone()], "Ein Satz.");
    let html = "---\na: b\n---\n<b>x</b>";
    assert_eq!(
        parse(html, &rules()).unwrap_err(),
        PageTextError::RawHtml {
            line: 4,
            offset: 13
        }
    );
}

#[test]
fn a_tag_continued_across_formatting_is_read_whole() {
    assert_eq!(parsed("#fo**OB**ar").tags, ["foobar"]);
    assert_eq!(parsed("#20**er**").tags, ["20er"]);
    assert_eq!(
        parsed("#ab, ab").tags,
        ["ab"],
        "the tag ends before the comma"
    );
    assert_eq!(parsed("#ab x ab**c**").tags, ["ab"]);
    assert_eq!(parsed("#ab&amp;cd").tags, ["ab"]);
}
