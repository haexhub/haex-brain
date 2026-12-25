use brain_core::error::QuoteError;
use brain_core::lang::Vocabulary;
use brain_core::ports::Timestamp;
use brain_core::quote::{
    evidence_excerpt, verify_quote, ExcerptCut, ExtractedText, QuoteSubmission,
    VerificationContext, VerifiedQuote,
};

use super::*;

const GERMAN_PAGE: &str = r#"<!DOCTYPE html>
<html lang="de">
<head>
  <meta charset="utf-8">
  <title>Pendel &ndash; Lexikon</title>
  <style>p { color: red; } /* Die Masse ist geheim. */</style>
  <script>var hinweis = "Die Masse beträgt 9 kg"; if (a < b) { x(); }</script>
</head>
<body>
  <h1>Das mathematische Pendel</h1>
  <p>Die <b>Masse</b> des Pendels betr&auml;gt
     <a href="/einheiten">0,50&nbsp;kg</a>, die L&#228;nge 1,00 m.</p>
  <p>Ein zweiter Absatz &amp; mehr.</p>
  <!-- Ein Kommentar, der nie gelesen wird. -->
</body>
</html>"#;

const ENGLISH_PAGE: &str = r##"<html><body>
<h2>Pendulum</h2>
<p>The <em>period</em> of a pendulum depends on its <a href="#len">length</a>.
It does not depend on the mass.</p>
<ul><li>First item</li><li>Second item</li></ul>
<table><tr><td>Cell one</td><td>Cell two</td></tr></table>
<p>Line one<br>Line two</p>
<noscript>Enable scripts.</noscript>
<template><p>Never shown.</p></template>
</body></html>"##;

fn verify(text: &str, language: &str, quote: &str) -> Result<VerifiedQuote, QuoteError> {
    verify_quote(
        &ExtractedText::new(text),
        language,
        &QuoteSubmission {
            text: quote,
            language,
        },
        &VerificationContext::new(Timestamp::from_unix_seconds(0), "test-device"),
    )
}

fn paragraphs(text: &str) -> Vec<&str> {
    text.split("\n\n").collect()
}

#[test]
fn a_german_quote_across_inline_markup_and_entities_is_found() {
    let text = html_to_text(GERMAN_PAGE);
    let found = verify(
        &text,
        "de",
        "Die Masse des Pendels beträgt 0,50 kg, die Länge 1,00 m.",
    )
    .unwrap();
    assert_eq!(
        found.exact_text(),
        "Die Masse des Pendels beträgt 0,50\u{a0}kg, die Länge 1,00 m."
    );
}

#[test]
fn an_english_quote_across_inline_markup_is_found() {
    let text = html_to_text(ENGLISH_PAGE);
    verify(
        &text,
        "en",
        "The period of a pendulum depends on its length. It does not depend",
    )
    .unwrap();
}

#[test]
fn block_elements_become_paragraphs_and_inline_whitespace_collapses() {
    assert_eq!(
        paragraphs(&html_to_text(GERMAN_PAGE)),
        [
            "Das mathematische Pendel",
            "Die Masse des Pendels beträgt 0,50\u{a0}kg, die Länge 1,00 m.",
            "Ein zweiter Absatz & mehr.",
        ]
    );
    assert_eq!(
        paragraphs(&html_to_text(ENGLISH_PAGE)),
        [
            "Pendulum",
            "The period of a pendulum depends on its length. It does not depend on the mass.",
            "First item",
            "Second item",
            "Cell one",
            "Cell two",
            "Line one",
            "Line two",
            "Enable scripts.",
        ]
    );
}

#[test]
fn a_paragraph_excerpt_ends_at_the_block_boundary() {
    let vocabulary = Vocabulary::builtin().unwrap();
    for (page, language, quote, paragraph) in [
        (
            GERMAN_PAGE,
            "de",
            "Masse des Pendels",
            "Die Masse des Pendels beträgt 0,50 kg, die Länge 1,00 m.",
        ),
        (ENGLISH_PAGE, "en", "Second", "Second item"),
    ] {
        let text = html_to_text(page);
        let span = verify(&text, language, quote).unwrap().normalized_span();
        let rules = &vocabulary.language(language).unwrap().sentences;
        let excerpt = evidence_excerpt(&ExtractedText::new(text.as_str()), span, rules).unwrap();
        assert_eq!(excerpt.cut(), ExcerptCut::Paragraph, "{quote}");
        assert_eq!(excerpt.text(), paragraph);
    }
}

#[test]
fn script_style_title_comment_and_template_text_is_never_matched() {
    let text = html_to_text(GERMAN_PAGE);
    for hidden in [
        "Die Masse beträgt 9 kg",
        "color: red",
        "geheim",
        "Lexikon",
        "Kommentar",
    ] {
        assert_eq!(
            verify(&text, "de", hidden),
            Err(QuoteError::NotFound),
            "{hidden}"
        );
    }
    assert!(!html_to_text(ENGLISH_PAGE).contains("Never shown"));
    assert!(!text.contains('<') && !text.contains('{'), "{text}");
}

#[test]
fn numeric_and_named_entities_are_decoded() {
    assert_eq!(
        html_to_text("<p>&#228;&#xE4;&auml;&Auml;&szlig; &lt;b&gt; &quot;x&quot; &hellip;</p>"),
        "äääÄß <b> \"x\" …"
    );
}

#[test]
fn preformatted_text_keeps_its_lines_and_indentation() {
    let text = html_to_text("<p>Code:</p><pre>fn main() {\n    run();\n}</pre><p>Done.</p>");
    assert_eq!(text, "Code:\n\nfn main() {\n    run();\n}\n\nDone.");
}

#[test]
fn a_page_without_markup_or_text_gives_plain_or_empty_text() {
    assert_eq!(html_to_text(""), "");
    assert_eq!(html_to_text("<div><p> </p></div>"), "");
    assert_eq!(html_to_text("Nur Text."), "Nur Text.");
}

#[test]
fn unclosed_and_misnested_markup_still_yields_its_text() {
    assert_eq!(
        html_to_text("<p>Eins <b>zwei <i>drei</b> vier<p>Fünf"),
        "Eins zwei drei vier\n\nFünf"
    );
}

#[test]
fn the_extractor_version_names_the_tokenizer() {
    assert!(HTML_EXTRACTOR_VERSION.contains("html5ever"));
}

#[test]
fn a_self_closing_raw_element_in_xhtml_does_not_swallow_the_text_after_it() {
    assert_eq!(
        xhtml_to_text("<p>Eins<script src=\"a.js\"/> zwei<style/> drei<title/> vier.</p>"),
        "Eins zwei drei vier."
    );
    assert_eq!(
        xhtml_to_text("<p>Eins<script>var x = 1;</script> zwei.</p>"),
        "Eins zwei."
    );
}

#[test]
fn a_self_closing_script_in_html_still_opens_raw_text_as_browsers_do() {
    assert_eq!(
        html_to_text("<p>Eins<script/>var x = \"versteckt\";</script> zwei.</p>"),
        "Eins zwei."
    );
}

#[test]
fn the_fallback_text_of_iframe_noembed_and_noframes_is_dropped() {
    for element in ["iframe", "noembed", "noframes"] {
        let page =
            format!("<p>Vorher.</p><{element}>Kein <b>Rahmen</b>.</{element}><p>Nachher.</p>");
        assert_eq!(html_to_text(&page), "Vorher.\n\nNachher.", "{element}");
    }
}

#[test]
fn textarea_and_xmp_text_stays_visible_as_written() {
    for element in ["textarea", "xmp"] {
        let page = format!("<p>Vorher.</p><{element}>a <b>fett</b></{element}><p>Nachher.</p>");
        assert_eq!(
            html_to_text(&page),
            "Vorher.\n\na <b>fett</b>\n\nNachher.",
            "{element}"
        );
    }
}

#[test]
fn a_raw_element_inside_a_template_does_not_hide_the_text_after_the_template() {
    let page = "<template><script>var t = \"<template>\";</script></template><p>Danach.</p>";
    assert_eq!(html_to_text(page), "Danach.");
}

#[test]
fn an_element_that_closes_itself_in_xhtml_or_svg_hides_nothing_after_it() {
    for element in ["template", "style", "script"] {
        let page = format!("<p>Eins <{element}/> zwei.</p>");
        assert_eq!(xhtml_to_text(&page), "Eins zwei.", "{element}");
        let page = format!("<p>Eins <svg><{element}/></svg> zwei.</p>");
        assert_eq!(html_to_text(&page), "Eins zwei.", "{element}");
    }
    assert_eq!(
        xhtml_to_text("<pre/><p>Eins\n  zwei.</p>"),
        "Eins zwei.",
        "no preformatted text is open"
    );
    assert_eq!(
        html_to_text("<p>Eins<svg/><script/>var x;</script> zwei.</p>"),
        "Eins zwei.",
        "after the svg the page is HTML again"
    );
}

#[test]
fn html_inside_svg_or_math_is_read_as_html_again() {
    for (outer, inner) in [("svg", "foreignObject"), ("svg", "desc"), ("math", "mtext")] {
        let page = format!(
            "<{outer}><{inner}><script/>versteckt</script><p>Eins.</p></{inner}>\
             <style/><text>Zwei.</text></{outer}><script/>versteckt</script><p>Drei.</p>"
        );
        assert_eq!(html_to_text(&page), "Eins.\n\nZwei.\n\nDrei.", "{inner}");
    }
}
