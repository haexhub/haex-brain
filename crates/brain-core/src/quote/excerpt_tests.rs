use super::*;
use crate::error::QuoteError;
use crate::ids::NormalizedSpan;
use crate::lang::{SentenceRules, Vocabulary};
use crate::ports::Timestamp;
use crate::quote::{
    extraction_fingerprint, normalize, verify_quote, ExtractedText, HyphenMode, QuoteSubmission,
    VerificationContext,
};

fn rules(language: &str) -> SentenceRules {
    Vocabulary::builtin()
        .unwrap()
        .language(language)
        .unwrap()
        .sentences
        .clone()
}

fn span_of(text: &str, language: &str, quote: &str) -> NormalizedSpan {
    let context = VerificationContext::new(Timestamp::from_unix_seconds(0), "test-device");
    let submission = QuoteSubmission {
        text: quote,
        language,
    };
    verify_quote(&ExtractedText::new(text), language, &submission, &context)
        .expect("the quote occurs in the text")
        .normalized_span()
}

fn chars(text: &str) -> usize {
    text.chars().count()
}

/// What holds for every excerpt: its text is the normalized text at its offsets, the quote lies
/// fully inside, and it keeps the bound unless the quote alone is longer.
fn checked(text: &str, excerpt: &Excerpt) {
    let normalized = normalize(text, HyphenMode::Keep);
    let span = excerpt.span();
    let quote = excerpt.quote_span();
    assert_eq!(
        excerpt.text(),
        &normalized.as_str()[span.start() as usize..span.end() as usize]
    );
    assert!(span.start() <= quote.start() && quote.end() <= span.end());
    // The original slice reads as the normalized excerpt under the quote check's normal form.
    assert!(text.contains(excerpt.original_text()));
    assert_eq!(
        normalize(excerpt.original_text(), HyphenMode::Keep).as_str(),
        excerpt.text()
    );
    if excerpt.cut() == ExcerptCut::QuoteOnly {
        assert_eq!(span, quote);
        assert!(chars(excerpt.text()) > EXCERPT_MAX_CHARS);
    } else {
        assert!(chars(excerpt.text()) <= EXCERPT_MAX_CHARS);
    }
}

fn excerpt(text: &str, language: &str, quote: &str) -> Excerpt {
    let found = evidence_excerpt(
        &ExtractedText::new(text),
        span_of(text, language, quote),
        &rules(language),
    )
    .unwrap();
    checked(text, &found);
    found
}

fn german(i: usize) -> String {
    format!(
        "Messung {i} ergab z. B. bei Dr. Müller einen Wert von 3,5 m und am {}. Oktober 1.000 Schritte.",
        i % 28 + 1
    )
}

fn english(i: usize) -> String {
    format!("Sample {i} showed, e.g. Water at 3.5 K, i.e. Dr. Smith's value of 1,000 counts.")
}

#[test]
fn a_short_paragraph_is_the_excerpt() {
    let text =
        "Einleitung ohne Bezug.\n\nDie Masse beträgt 5 kg. Sie wurde z. B. gewogen.\n\nSchluss.";
    let found = excerpt(text, "de", "Sie wurde z. B. gewogen");
    assert_eq!(found.cut(), ExcerptCut::Paragraph);
    assert_eq!(
        found.text(),
        "Die Masse beträgt 5 kg. Sie wurde z. B. gewogen."
    );
    assert_eq!(found.lines(), None);
    let text = "Intro.\n\nThe mass is 5 kg, i.e. heavy. It was weighed.\n\nEnd.";
    let found = excerpt(text, "en", "It was weighed");
    assert_eq!(found.cut(), ExcerptCut::Paragraph);
    assert_eq!(
        found.text(),
        "The mass is 5 kg, i.e. heavy. It was weighed."
    );
}

#[test]
fn verifier_spans_with_a_shared_origin_edge_space_work_for_both_excerpt_apis() {
    let text = "¨";
    let span = span_of(text, "de", "¨");

    let found = evidence_excerpt(&ExtractedText::new(text), span, &rules("de")).unwrap();
    checked(text, &found);
    assert_eq!(found.quote_span(), span);

    let found = repository_excerpt(&ExtractedText::new(text), span).unwrap();
    checked(text, &found);
    assert_eq!(found.quote_span(), span);
}

#[test]
fn sentence_selection_prefers_the_longest_fitting_side() {
    let first = format!("L{}.", "l".repeat(748));
    let middle = format!("MIDDLE{}.", "m".repeat(693));
    let last = format!("R{}.", "r".repeat(698));
    let text = [first.as_str(), middle.as_str(), last.as_str()].join(" ");
    let found = excerpt(&text, "en", "MIDDLE");

    assert_eq!(found.cut(), ExcerptCut::Sentences);
    assert_eq!(found.text(), format!("{first} {middle}"));
    assert_eq!(chars(found.text()), 1451);
}

/// Whole sentences: the excerpt starts at the start of a generated sentence and ends at the end
/// of one, and one more sentence on either side would break the bound.
fn assert_longest_whole_run(found: &Excerpt, all: &[String], first_word: &str, last: &str) {
    assert_eq!(found.cut(), ExcerptCut::Sentences);
    let text = found.text();
    assert!(text.starts_with(first_word), "{text}");
    assert!(text.ends_with(last), "{text}");
    let first = all
        .iter()
        .position(|s| text.starts_with(s.as_str()))
        .unwrap();
    let count = all[first..]
        .iter()
        .scan(0, |len, s| {
            *len += s.len() + 1;
            Some(*len)
        })
        .position(|len| len > text.len())
        .unwrap()
        + 1;
    let run = all[first..first + count].join(" ");
    assert_eq!(text, run);
    let before = first.checked_sub(1).map(|i| chars(&all[i]) + 1);
    let after = all.get(first + count).map(|s| chars(s) + 1);
    for extra in [before, after].into_iter().flatten() {
        assert!(chars(text) + extra > EXCERPT_MAX_CHARS);
    }
}

#[test]
fn a_long_german_paragraph_is_cut_to_whole_sentences_despite_abbreviations_and_numbers() {
    let all: Vec<String> = (0..40).map(german).collect();
    let text = format!("Vorher.\n\n{}\n\nNachher.", all.join(" "));
    let found = excerpt(&text, "de", "Messung 20 ergab z. B. bei Dr. Müller");
    assert_longest_whole_run(&found, &all, "Messung ", "Schritte.");
}

#[test]
fn a_long_english_paragraph_is_cut_to_whole_sentences_despite_abbreviations_and_numbers() {
    let all: Vec<String> = (0..40).map(english).collect();
    let text = all.join(" ");
    let found = excerpt(&text, "en", "Sample 33 showed, e.g. Water");
    assert_longest_whole_run(&found, &all, "Sample ", "counts.");
}

#[test]
fn a_quote_spanning_sentences_keeps_both_sentences_whole() {
    let all: Vec<String> = (0..40).map(german).collect();
    let text = all.join(" ");
    let found = excerpt(&text, "de", "1.000 Schritte. Messung 11 ergab");
    assert_longest_whole_run(&found, &all, "Messung ", "Schritte.");
    assert!(found.text().contains("Messung 10 ergab"));
    assert!(found.text().contains("Messung 11 ergab"));
}

#[test]
fn sentences_in_quotation_marks_keep_their_closing_marks() {
    let quoted = |i: usize| format!("\u{201e}Messung {i} ist z. B. mit 3,5 m gültig.\u{201c}");
    let all: Vec<String> = (0..60).map(quoted).collect();
    let text = all.join(" ");
    let found = excerpt(&text, "de", "Messung 30 ist");
    assert_longest_whole_run(&found, &all, "\u{201e}Messung ", "gültig.\u{201c}");
}

#[test]
fn a_quote_longer_than_the_bound_is_its_own_excerpt() {
    let all: Vec<String> = (0..40).map(english).collect();
    let text = all.join(" ");
    let quote = all[3..30].join(" ");
    assert!(chars(&quote) > EXCERPT_MAX_CHARS);
    let found = excerpt(&text, "en", &quote);
    assert_eq!(found.cut(), ExcerptCut::QuoteOnly);
    assert_eq!(found.text(), quote);
}

#[test]
fn a_paragraph_without_sentence_boundaries_is_cut_at_words_around_the_quote() {
    let text: String = (0..600)
        .map(|i| format!("wort{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    let found = excerpt(&text, "de", "wort300 wort301");
    assert_eq!(found.cut(), ExcerptCut::Words);
    let normalized = normalize(&text, HyphenMode::Keep);
    let (start, end) = (found.span().start() as usize, found.span().end() as usize);
    let n = normalized.as_str();
    assert!(start == 0 || n[..start].ends_with(' '));
    assert!(end == n.len() || n[end..].starts_with(' '));
    let (before, after) = found.text().split_once("wort300 wort301").unwrap();
    // Context on both sides, close to evenly shared.
    assert!(
        chars(before).abs_diff(chars(after)) <= 10,
        "{before}|{after}"
    );
    assert!(chars(found.text()) > EXCERPT_MAX_CHARS - 10);
}

#[test]
fn a_quote_spanning_paragraphs_takes_the_paragraphs_that_hold_it() {
    let text = "Erster Absatz endet hier.\n\nZweiter Absatz beginnt jetzt.\n\nDritter.";
    let found = excerpt(text, "de", "endet hier. Zweiter Absatz");
    assert_eq!(found.cut(), ExcerptCut::Paragraphs);
    assert_eq!(
        found.text(),
        "Erster Absatz endet hier. Zweiter Absatz beginnt jetzt."
    );
}

#[test]
fn long_paragraphs_around_a_quote_spanning_them_are_cut_to_whole_sentences() {
    let first: Vec<String> = (0..20).map(german).collect();
    let second: Vec<String> = (20..40).map(german).collect();
    let text = format!("{}\n\n{}", first.join(" "), second.join(" "));
    let found = excerpt(&text, "de", "1.000 Schritte. Messung 20 ergab");
    let all: Vec<String> = (0..40).map(german).collect();
    assert_longest_whole_run(&found, &all, "Messung ", "Schritte.");
}

#[test]
fn the_bound_counts_unicode_scalar_values_not_bytes() {
    let body = format!("Ä{}.", "ö".repeat(1498));
    assert_eq!(chars(&body), EXCERPT_MAX_CHARS);
    assert!(body.len() > EXCERPT_MAX_CHARS);
    let text = format!("{body}\n\nNächster Absatz.");
    let found = excerpt(&text, "de", "Äöö");
    assert_eq!(found.cut(), ExcerptCut::Paragraph);
    assert_eq!(found.text(), body);

    let body = format!("Ä{}.", "ö".repeat(1499));
    let text = format!("{body}\n\nNächster Absatz.");
    let found = excerpt(&text, "de", "Äöö");
    assert_ne!(found.cut(), ExcerptCut::Paragraph);
}

#[test]
fn the_bound_is_measured_on_the_normalized_text() {
    // Runs of whitespace count as one character, as they read in the excerpt.
    let body = format!("Die {}Masse.", "   \t ".repeat(2000));
    let text = format!("{body}\n\nAnderes.");
    let found = excerpt(&text, "de", "Die Masse");
    assert_eq!(found.cut(), ExcerptCut::Paragraph);
    assert_eq!(found.text(), "Die Masse.");
}

#[test]
fn a_repository_quote_takes_the_whole_lines_that_hold_it() {
    let file = "fn main() {\n    let c = 299_792_458;\n    println!(\"{c}\");\n}\n";
    let span = span_of(file, "en", "c = 299_792_458;");
    let found = repository_excerpt(&ExtractedText::new(file), span).unwrap();
    checked(file, &found);
    assert_eq!(found.cut(), ExcerptCut::Lines);
    assert_eq!(found.text(), "let c = 299_792_458;");
    assert_eq!(found.lines(), Some(LineSpan { first: 2, last: 2 }));

    let span = span_of(file, "en", "299_792_458; println!");
    let found = repository_excerpt(&ExtractedText::new(file), span).unwrap();
    checked(file, &found);
    assert_eq!(found.text(), "let c = 299_792_458; println!(\"{c}\");");
    assert_eq!(found.lines(), Some(LineSpan { first: 2, last: 3 }));
}

#[test]
fn a_long_repository_line_is_cut_at_words_and_keeps_its_line_number() {
    let long_line: String = (0..700)
        .map(|i| format!("v{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    let file = format!("// header\n{long_line}\n// end\n");
    let span = span_of(&file, "en", "v350 v351");
    let found = repository_excerpt(&ExtractedText::new(&file), span).unwrap();
    checked(&file, &found);
    assert_eq!(found.cut(), ExcerptCut::Words);
    assert_eq!(found.lines(), Some(LineSpan { first: 2, last: 2 }));

    let quote: String = (100..600)
        .map(|i| format!("v{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    let found =
        repository_excerpt(&ExtractedText::new(&file), span_of(&file, "en", &quote)).unwrap();
    checked(&file, &found);
    assert_eq!(found.cut(), ExcerptCut::QuoteOnly);
    assert_eq!(found.lines(), Some(LineSpan { first: 2, last: 2 }));
}

#[test]
fn a_span_that_does_not_lie_on_the_normalized_text_is_refused() {
    let text = "Größe ist 5 m.";
    let rules = rules("de");
    let span = |start, end| NormalizedSpan::new(start, end).unwrap();
    // Beyond the text, inside a multibyte character, and ending on a space.
    for bad in [span(0, 1000), span(1, 3), span(5, 7), span(6, 8)] {
        assert_eq!(
            evidence_excerpt(&ExtractedText::new(text), bad, &rules),
            Err(QuoteError::InvalidSpan),
            "{bad:?}"
        );
        assert_eq!(
            repository_excerpt(&ExtractedText::new(text), bad),
            Err(QuoteError::InvalidSpan)
        );
    }
}

#[test]
fn every_cut_has_its_stored_name() {
    let names: Vec<&str> = [
        ExcerptCut::Paragraph,
        ExcerptCut::Paragraphs,
        ExcerptCut::Sentences,
        ExcerptCut::Words,
        ExcerptCut::QuoteOnly,
        ExcerptCut::Lines,
    ]
    .into_iter()
    .map(ExcerptCut::as_str)
    .collect();
    assert_eq!(
        names,
        [
            "paragraph",
            "paragraphs",
            "sentences",
            "words",
            "quote_only",
            "lines"
        ]
    );
}

#[test]
fn a_very_long_paragraph_is_handled_in_one_pass() {
    // Several thousand sentences in one paragraph: the cut must not compare every sentence with
    // every other one or rescan the text per sentence.
    let all: Vec<String> = (0..4000).map(english).collect();
    let text = all.join(" ");
    let found = excerpt(&text, "en", "Sample 2500 showed");
    assert_longest_whole_run(&found, &all, "Sample ", "counts.");
}

#[test]
fn a_quote_of_exactly_the_bound_is_kept_and_one_character_more_is_its_own_excerpt() {
    let text: String = (0..900)
        .map(|i| format!("w{i:03}"))
        .collect::<Vec<_>>()
        .join(" ");
    let middle: Vec<String> = (101..400).map(|i| format!("w{i:03}")).collect();
    // Starts inside "w100" and ends inside "w400": 4 + 1494 + 2 characters.
    let at_bound = format!("100 {} w", middle.join(" "));
    assert_eq!(chars(&at_bound), EXCERPT_MAX_CHARS);
    let found = excerpt(&text, "de", &at_bound);
    assert_eq!(found.cut(), ExcerptCut::Words);
    assert_eq!(found.text(), at_bound);

    let over = format!("{at_bound}4");
    let found = excerpt(&text, "de", &over);
    assert_eq!(found.cut(), ExcerptCut::QuoteOnly);
    assert_eq!(found.text(), over);
}

#[test]
fn a_repository_quote_ending_in_a_line_end_hyphen_stays_on_its_line() {
    // The hyphen's original range includes the line break after it.
    let file = "let x = alpha-\nbeta;\nnext();\n";
    let found =
        repository_excerpt(&ExtractedText::new(file), span_of(file, "en", "x = alpha-")).unwrap();
    checked(file, &found);
    assert_eq!(found.lines(), Some(LineSpan { first: 1, last: 1 }));
    assert_eq!(found.text(), "let x = alpha-");
    assert_eq!(found.original_text(), "let x = alpha-");
}

#[test]
fn ligatures_invisible_marks_and_windows_line_ends_are_read_like_the_quote_check() {
    let text = "Vorher.\r\n\r\nWir \u{fb01}nden die Ge\u{ad}schwindigkeit.\r\n\r\nNachher.";
    let found = excerpt(text, "de", "finden die Geschwindigkeit");
    assert_eq!(found.cut(), ExcerptCut::Paragraph);
    assert_eq!(found.text(), "Wir finden die Geschwindigkeit.");
}

#[test]
fn one_prepared_text_serves_the_quote_check_the_fingerprint_and_the_excerpt() {
    let text = format!(
        "{}\n\nDie Masse betr\u{e4}gt 5 kg, gemessen am 3. Oktober. {}\n\n{}",
        german(1),
        german(2),
        german(3)
    );
    let context = VerificationContext::new(Timestamp::from_unix_seconds(0), "test-device");
    let submission = QuoteSubmission {
        text: "Die Masse betr\u{e4}gt 5 kg",
        language: "de",
    };
    let shared = ExtractedText::new(text.as_str());
    let verified = verify_quote(&shared, "de", &submission, &context).unwrap();
    let fingerprint = extraction_fingerprint(&shared, "test/1").unwrap();
    let excerpt = evidence_excerpt(&shared, verified.normalized_span(), &rules("de")).unwrap();

    let fresh = || ExtractedText::new(text.as_str());
    assert_eq!(
        verify_quote(&fresh(), "de", &submission, &context).unwrap(),
        verified
    );
    assert_eq!(
        extraction_fingerprint(&fresh(), "test/1").unwrap(),
        fingerprint
    );
    assert_eq!(
        evidence_excerpt(&fresh(), verified.normalized_span(), &rules("de")).unwrap(),
        excerpt
    );
}

#[test]
fn a_repository_excerpt_keeps_the_original_indentation_and_line_breaks() {
    let file = "fn main() {\n    if ready {\n        launch();\n    }\n}\n";
    let found = repository_excerpt(
        &ExtractedText::new(file),
        span_of(file, "en", "ready { launch();"),
    )
    .unwrap();
    checked(file, &found);
    assert_eq!(found.text(), "if ready { launch();");
    assert_eq!(found.original_text(), "if ready {\n        launch();");
    assert_eq!(found.lines(), Some(LineSpan { first: 2, last: 3 }));
}

#[test]
fn the_original_excerpt_keeps_ligatures_paragraph_breaks_and_windows_line_ends() {
    let text = "Vorher.\r\n\r\nWir \u{fb01}nden das.\r\n\r\nUnd mehr.\r\n\r\nNachher.";
    let found = excerpt(text, "de", "finden das. Und");
    assert_eq!(found.cut(), ExcerptCut::Paragraphs);
    assert_eq!(found.text(), "Wir finden das. Und mehr.");
    assert_eq!(
        found.original_text(),
        "Wir \u{fb01}nden das.\r\n\r\nUnd mehr."
    );
}

#[test]
fn a_word_cut_never_splits_the_expansion_of_one_source_character() {
    // U+FDFA is one character that NFKC expands into four words; a word cut whose budget runs
    // out inside that expansion must not start or end between those words.
    for k in (190..230).chain(370..410) {
        let words: Vec<String> = (0..600).map(|i| format!("wort{i}")).collect();
        let text = words
            .join(" ")
            .replace(&format!(" {} ", words[k]), " \u{fdfa} ");
        // `excerpt` also checks that the original slice normalizes to the excerpt text.
        let found = excerpt(&text, "de", "wort300 wort301");
        assert_eq!(found.cut(), ExcerptCut::Words);
        let extracted = ExtractedText::new(text.as_str());
        let normalized = extracted.normalized();
        let (start, end) = (found.span().start() as usize, found.span().end() as usize);
        let origin = normalized.original_range(start..end).unwrap();
        assert_eq!(
            normalized.normalized_range_for_original(origin),
            Some(start..end),
            "the cut near the ligature at word {k} lies inside its expansion"
        );
    }
}
