//! Spike for Story 10 (T144): which events `pulldown-cmark` 0.13 gives for the page syntax.
//!
//! The assertions pin the outcome recorded in research.md R18: the events are usable as they are,
//! so the parser needs no fallback. `#tag` and `{{claim:id}}` are not syntax of the crate; they
//! are found by scanning `Text` events, which never carry code spans, code blocks or raw HTML.

use pulldown_cmark::{CowStr, Event, LinkType, Options, Parser, Tag, TagEnd};

fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_WIKILINKS
}

fn events(text: &str) -> Vec<Event<'_>> {
    Parser::new_ext(text, options()).collect()
}

/// (is_embed, destination, shown text) of every wiki link and embed in `text`.
fn wiki_targets(text: &str) -> Vec<(bool, String, String)> {
    let mut found = Vec::new();
    let mut open: Option<(bool, String, String)> = None;
    for event in events(text) {
        match event {
            Event::Start(Tag::Link {
                link_type: LinkType::WikiLink { .. },
                dest_url,
                ..
            }) => {
                open = Some((false, dest_url.to_string(), String::new()));
            }
            Event::Start(Tag::Image {
                link_type: LinkType::WikiLink { .. },
                dest_url,
                ..
            }) => {
                open = Some((true, dest_url.to_string(), String::new()));
            }
            Event::Text(shown) => {
                if let Some((_, _, label)) = open.as_mut() {
                    label.push_str(&shown);
                }
            }
            Event::End(TagEnd::Link | TagEnd::Image) => found.extend(open.take()),
            _ => {}
        }
    }
    found
}

/// The text a scan for `#tag` and `{{claim:id}}` sees: `Text` events only, joined per block, so a
/// reference split by emphasis or a link stays whole. Code spans and raw HTML never contribute.
fn scanned_text(text: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut current = String::new();
    let mut in_code_block = false;
    for event in events(text) {
        match event {
            Event::Start(Tag::CodeBlock(_)) => in_code_block = true,
            Event::End(TagEnd::CodeBlock) => in_code_block = false,
            Event::Text(part) if !in_code_block => current.push_str(&part),
            Event::End(
                TagEnd::Emphasis
                | TagEnd::Strong
                | TagEnd::Strikethrough
                | TagEnd::Link
                | TagEnd::Image,
            ) => {}
            Event::End(_) if !current.is_empty() => blocks.push(std::mem::take(&mut current)),
            _ => {}
        }
    }
    blocks
}

fn wiki(embed: bool, dest: &str, shown: &str) -> Vec<(bool, String, String)> {
    vec![(embed, dest.to_string(), shown.to_string())]
}

#[test]
fn a_plain_wiki_link_is_a_link_event_with_the_page_as_destination() {
    assert_eq!(wiki_targets("[[Page]]"), wiki(false, "Page", "Page"));
}

#[test]
fn a_wiki_link_with_alias_keeps_the_page_as_destination_and_shows_the_alias() {
    assert_eq!(wiki_targets("[[Page|Alias]]"), wiki(false, "Page", "Alias"));
}

#[test]
fn a_section_link_arrives_as_one_destination_split_at_the_hash() {
    let found = wiki_targets("[[Page#Section|Alias]]");
    assert_eq!(found, wiki(false, "Page#Section", "Alias"));
    assert_eq!(found[0].1.split_once('#'), Some(("Page", "Section")));
}

#[test]
fn an_embed_is_an_image_event_of_the_wiki_link_type() {
    assert_eq!(wiki_targets("![[Page]]"), wiki(true, "Page", "Page"));
}

#[test]
fn a_claim_embed_carries_the_claim_prefix_in_the_destination() {
    assert_eq!(
        wiki_targets("![[claim:abc]]"),
        wiki(true, "claim:abc", "claim:abc")
    );
}

#[test]
fn links_inside_code_are_not_link_events() {
    assert!(wiki_targets("`[[Page]]`").is_empty());
    assert!(wiki_targets("```\n[[Page]]\n```").is_empty());
}

#[test]
fn a_tag_and_a_claim_reference_stay_plain_text() {
    assert_eq!(scanned_text("a #tag b"), ["a #tag b"]);
    assert_eq!(scanned_text("# Head #tag"), ["Head #tag"]);
    assert_eq!(scanned_text("x {{claim:abc}} y"), ["x {{claim:abc}} y"]);
}

#[test]
fn a_claim_reference_in_a_code_span_or_fenced_block_is_not_scanned_text() {
    assert!(scanned_text("`{{claim:abc}}`").is_empty());
    let fenced = "```\n{{claim:abc}}\n```";
    let events = events(fenced);
    assert!(matches!(events[0], Event::Start(Tag::CodeBlock(_))));
    // A fenced block's content is a Text event inside a code block, so a scan has to skip it.
    assert!(events
        .iter()
        .any(|e| matches!(e, Event::Text(t) if t.contains("{{claim:abc}}"))));
    assert!(scanned_text(fenced).is_empty());
}

#[test]
fn text_around_markup_is_split_into_several_events_so_a_scan_joins_them() {
    let blocks = scanned_text("see [a] {{claim:abc}} & *b* #tag");
    assert_eq!(blocks, ["see [a] {{claim:abc}} & b #tag"]);
}

#[test]
fn raw_html_is_an_inline_or_block_html_event_never_text_and_a_code_span_is_not() {
    assert!(events("a <b>x</b> c")
        .iter()
        .any(|e| matches!(e, Event::InlineHtml(_))));
    assert!(events("<div>x</div>\n\ny")
        .iter()
        .any(|e| matches!(e, Event::Html(_))));
    let in_code = events("`<b>`");
    assert!(!in_code
        .iter()
        .any(|e| matches!(e, Event::InlineHtml(_) | Event::Html(_))));
    assert!(in_code
        .iter()
        .any(|e| matches!(e, Event::Code(CowStr::Borrowed("<b>")))));
}

#[test]
fn frontmatter_is_one_yaml_style_metadata_block_with_the_body_after_it() {
    let events = events("---\na: b\n---\n\nbody");
    assert!(matches!(events[0], Event::Start(Tag::MetadataBlock(_))));
    assert!(matches!(&events[1], Event::Text(t) if &**t == "a: b\n"));
    assert!(matches!(events[2], Event::End(TagEnd::MetadataBlock(_))));
}
