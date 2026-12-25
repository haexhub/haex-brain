//! Text of an HTML page (FR-099): the text the quote check and the evidence excerpt read, never
//! the raw HTML. Block elements (paragraphs, headings, list items, table cells, line breaks)
//! become paragraph breaks, a blank line, which the sentence rules of every language read as a
//! paragraph boundary. Inline whitespace collapses to one space as a browser shows it, except
//! inside `<pre>`; the no-break space stays a character. Scripts, styles, the title, templates
//! and other text a page never shows are left out, comments and markup are removed, and
//! character references are decoded by the `html5ever` tokenizer.
//!
//! Only the tokenizer runs, not the tree builder: misnested or unclosed markup still yields its
//! text in document order. Bytes are decoded by the caller.

use std::cell::RefCell;

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::states::RawKind;
use html5ever::tokenizer::{
    BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};

#[cfg(test)]
#[path = "html_tests.rs"]
mod html_tests;

/// Recorded with the fingerprint of every text this module extracts; changes whenever its
/// output for the same page can change.
pub const HTML_EXTRACTOR_VERSION: &str = "html-text/4 (html5ever 0.39)";

/// The text of an HTML page, with block elements as paragraph breaks.
pub fn html_to_text(html: &str) -> String {
    html_to_text_with_mode(html, false)
}

/// Text of an XHTML document. Unlike HTML, XML honors the self-closing flag on raw elements.
pub fn xhtml_to_text(xhtml: &str) -> String {
    html_to_text_with_mode(xhtml, true)
}

fn html_to_text_with_mode(html: &str, xhtml: bool) -> String {
    let queue = BufferQueue::default();
    queue.push_back(StrTendril::from_slice(html));
    let tokenizer = Tokenizer::new(
        TextSink {
            text: RefCell::new(PageText::default()),
            xhtml,
        },
        TokenizerOpts::default(),
    );
    // The sink never asks to run a script, so one feed reads the whole input.
    let _ = tokenizer.feed(&queue);
    tokenizer.end();
    tokenizer.sink.text.take().finish()
}

/// Elements whose start and end both break the paragraph.
fn is_block(name: &str) -> bool {
    matches!(
        name,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "body"
            | "br"
            | "caption"
            | "dd"
            | "details"
            | "dialog"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hgroup"
            | "hr"
            | "html"
            | "legend"
            | "li"
            | "main"
            | "menu"
            | "nav"
            | "ol"
            | "p"
            | "pre"
            | "section"
            | "summary"
            | "table"
            | "tbody"
            | "td"
            | "tfoot"
            | "th"
            | "thead"
            | "tr"
            | "ul"
    )
}

/// Elements whose content is raw text the tokenizer must not read as markup, and is never
/// shown as page text.
fn raw_kind(name: &str) -> Option<RawKind> {
    match name {
        "script" => Some(RawKind::ScriptData),
        "style" | "xmp" | "iframe" | "noembed" | "noframes" => Some(RawKind::Rawtext),
        "title" | "textarea" => Some(RawKind::Rcdata),
        _ => None,
    }
}

#[derive(Default)]
struct TextSink {
    text: RefCell<PageText>,
    xhtml: bool,
}

impl TokenSink for TextSink {
    type Handle = ();

    fn process_token(&self, token: Token, _line_number: u64) -> TokenSinkResult<()> {
        let mut text = self.text.borrow_mut();
        match token {
            Token::TagToken(tag) => return text.tag(&tag, self.xhtml),
            Token::CharacterTokens(chars) => text.characters(&chars),
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

/// Counts an element that opens or closes; an end tag without its start tag changes nothing.
fn count(open: &mut usize, start: bool) {
    *open = if start {
        *open + 1
    } else {
        open.saturating_sub(1)
    };
}

/// Browsers nest no deeper either.
const MAX_FOREIGN_DEPTH: usize = 512;

#[derive(Default)]
struct PageText {
    out: String,
    /// Inside a raw-text element: its characters are skipped until its end tag.
    raw_open: bool,
    suppress_raw: bool,
    /// Open `<template>` elements: their content is inert.
    templates: usize,
    /// Open `<svg>` and `<math>` elements, inside which `<style/>` closes itself in HTML too, and
    /// the elements in them whose content is HTML again.
    foreign: Vec<String>,
    /// Open `<pre>` elements: whitespace inside stays as written.
    preformatted: usize,
    pending_space: bool,
    pending_break: bool,
}

impl PageText {
    fn tag(&mut self, tag: &Tag, xhtml: bool) -> TokenSinkResult<()> {
        let name: &str = &tag.name;
        let start = tag.kind == TagKind::StartTag;
        if self.raw_open {
            // In raw text the only tag the tokenizer emits is the matching end tag.
            self.raw_open = false;
            self.suppress_raw = false;
            return TokenSinkResult::Continue;
        }
        let closes_itself = tag.self_closing && (xhtml || self.in_foreign());
        // An `<svg/>` closes itself as well, although it stands in HTML.
        if !tag.self_closing {
            self.track_foreign(name, start);
        }
        if start {
            if let Some(kind) = raw_kind(name) {
                if !closes_itself {
                    self.raw_open = true;
                    self.suppress_raw = matches!(
                        name,
                        "script" | "style" | "title" | "iframe" | "noembed" | "noframes"
                    );
                    return TokenSinkResult::RawData(kind);
                }
            }
        }
        if name == "template" {
            if !closes_itself {
                count(&mut self.templates, start);
            }
            return TokenSinkResult::Continue;
        }
        if self.templates > 0 {
            return TokenSinkResult::Continue;
        }
        if name == "pre" && !closes_itself {
            count(&mut self.preformatted, start);
        }
        if is_block(name) {
            self.pending_break = true;
        }
        TokenSinkResult::Continue
    }

    /// Whether the innermost of the open `foreign` elements holds SVG or MathML, not HTML.
    fn in_foreign(&self) -> bool {
        self.foreign
            .last()
            .is_some_and(|name| matches!(name.as_str(), "svg" | "math"))
    }

    fn track_foreign(&mut self, name: &str, start: bool) {
        if !start {
            if let Some(open) = self.foreign.iter().rposition(|open| open == name) {
                self.foreign.truncate(open);
            }
            return;
        }
        let holds_html = match self.foreign.last().map(String::as_str) {
            Some("svg") => matches!(name, "foreignobject" | "desc"),
            Some("math") => matches!(name, "mi" | "mo" | "mn" | "ms" | "mtext"),
            _ => false,
        };
        let opens = holds_html || matches!(name, "svg" | "math");
        // Every end tag looks through the open ones, so their number is limited.
        if opens && self.foreign.len() < MAX_FOREIGN_DEPTH {
            self.foreign.push(name.to_owned());
        }
    }

    fn characters(&mut self, chars: &str) {
        if self.suppress_raw || self.templates > 0 {
            return;
        }
        if self.preformatted > 0 {
            if !chars.is_empty() {
                self.flush();
                self.out.push_str(chars);
            }
            return;
        }
        for c in chars.chars() {
            // HTML collapses ASCII whitespace only; a no-break space is a character.
            if matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}') {
                self.pending_space = true;
            } else {
                self.flush();
                self.out.push(c);
            }
        }
    }

    /// Writes the break or space that waits before the next character; none at the start.
    fn flush(&mut self) {
        if !self.out.is_empty() {
            if self.pending_break {
                self.out.push_str("\n\n");
            } else if self.pending_space {
                self.out.push(' ');
            }
        }
        self.pending_break = false;
        self.pending_space = false;
    }

    fn finish(self) -> String {
        self.out
    }
}
