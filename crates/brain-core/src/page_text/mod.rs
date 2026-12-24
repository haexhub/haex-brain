//! The text of a wiki page (Story 10, FR-101 to FR-110): CommonMark with tables, footnotes,
//! strikethrough, task lists, wiki links, a metadata block, `#tag` and `{{claim:<id>}}`.
//!
//! [`parse`] reads a text into the rows a page version stores and the statements a reader marks
//! as verified or as the owner's own note. It is pure: the same text gives the same result, and a
//! text that holds raw HTML outside code, is longer than [`MAX_TEXT_BYTES`] or has a nested
//! metadata value is refused as a whole, so nothing of it is stored.

use std::collections::BTreeSet;
use std::ops::Range;

use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};
use thiserror::Error;

use crate::ids::ClaimId;
use crate::lang::SentenceRules;

mod frontmatter;
mod markers;
mod statements;

pub use frontmatter::{MetadataError, Property};

use markers::Marker;
use statements::Leaf;

#[cfg(test)]
mod mod_tests;

/// The longest text of one page version: 256 KiB (FR-108).
pub const MAX_TEXT_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PageTextError {
    #[error("the text is {bytes} bytes; a page version holds at most 256 KiB of text")]
    TooLong { bytes: usize },
    #[error("raw HTML is not allowed outside code (line {line}, byte {offset})")]
    RawHtml { line: usize, offset: usize },
    #[error(transparent)]
    Metadata(#[from] MetadataError),
}

/// A `[[Page]]`, `[[Page#Section|Alias]]` or `![[Page]]`. `target` is the page title as written,
/// without the spaces around it; the store derives the page id from it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct LinkRef {
    pub target: String,
    pub heading: Option<String>,
    pub alias: Option<String>,
    pub embed: bool,
}

/// A `{{claim:<id>}}` or `![[claim:<id>]]`. The claim may not exist; reading resolves it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ClaimRef {
    pub claim_id: ClaimId,
    pub embed: bool,
}

/// One sentence of a paragraph or list item. `range` lies on the page text. It is verified while
/// it references an integrated claim and an own note when it references none (FR-103); that is
/// decided when the page is read, because a claim's status changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statement {
    pub range: Range<usize>,
    pub claim_ids: Vec<ClaimId>,
}

/// Everything a page version derives from its text. Every list is in text order and has no
/// repeated row.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedText {
    pub links: Vec<LinkRef>,
    pub claim_refs: Vec<ClaimRef>,
    pub tags: Vec<String>,
    pub properties: Vec<Property>,
    pub statements: Vec<Statement>,
}

fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_WIKILINKS
}

/// A wiki link or embed whose text is still being read.
struct OpenWikiLink {
    destination: String,
    alias_wanted: bool,
    embed: bool,
    shown: String,
    range: Range<usize>,
}

/// A paragraph or list item (or another block) whose inline events are being collected.
#[derive(Default)]
struct OpenBlock {
    collects: bool,
    span: Option<Range<usize>>,
    protected: Vec<Range<usize>>,
}

#[derive(Default)]
struct Walk {
    parsed: ParsedText,
    seen_links: BTreeSet<LinkRef>,
    seen_claims: BTreeSet<ClaimRef>,
    seen_tags: BTreeSet<String>,
    claim_places: Vec<(Range<usize>, ClaimId)>,
    leaves: Vec<Leaf>,
    blocks: Vec<OpenBlock>,
    wiki: Option<OpenWikiLink>,
    /// Depth of the links and images whose text is no marker text.
    link_depth: usize,
    /// Whether the text is that of a code block, which holds no marker.
    in_code_block: bool,
    /// The character before the next text of the same block.
    before: Option<char>,
    /// A tag name may continue across Markdown emphasis events such as `#fo**ob**ar`.
    pending_tag: Option<String>,
}

/// Reads `text`, or says why it cannot be a page version. `rules` cut the sentences, so they are
/// those of the page's language.
pub fn parse(text: &str, rules: &SentenceRules) -> Result<ParsedText, PageTextError> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(PageTextError::TooLong { bytes: text.len() });
    }
    let mut walk = Walk::default();
    let mut body = 0;
    if let Some((block, end)) = metadata_block(text)? {
        walk.parsed.properties = frontmatter::parse(&block)?;
        body = end;
    }
    for (event, range) in Parser::new_ext(&text[body..], options()).into_offset_iter() {
        walk.event(text, event, range.start + body..range.end + body)?;
    }
    walk.flush_pending_tag();
    walk.parsed.statements = statements::cut(text, &walk.leaves, &walk.claim_places, rules);
    Ok(walk.parsed)
}

/// The metadata block at the top of `text` and where it ends. The parser would take a block
/// between two `---` lines for metadata anywhere, so only this function asks it for one; below
/// the top such lines are ordinary Markdown.
fn metadata_block(text: &str) -> Result<Option<(String, usize)>, MetadataError> {
    if text
        .lines()
        .next()
        .is_none_or(|line| line.trim_end() != "---")
    {
        return Ok(None);
    }
    let with_metadata = options() | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut events = Parser::new_ext(text, with_metadata).into_offset_iter();
    let Some((Event::Start(Tag::MetadataBlock(_)), Range { start: 0, end })) = events.next() else {
        return Err(MetadataError::Unterminated);
    };
    let mut block = String::new();
    for (event, _) in events {
        let Event::Text(part) = event else { break };
        block.push_str(&part);
    }
    Ok(Some((block, end)))
}

impl Walk {
    fn event(
        &mut self,
        text: &str,
        event: Event,
        range: Range<usize>,
    ) -> Result<(), PageTextError> {
        match &event {
            Event::Text(_) => {}
            Event::Start(Tag::Emphasis | Tag::Strong | Tag::Strikethrough)
            | Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough) => {}
            _ => self.flush_pending_tag(),
        }
        match event {
            Event::Html(_) | Event::InlineHtml(_) => {
                let before = &text[..range.start];
                return Err(PageTextError::RawHtml {
                    line: before.matches('\n').count() + 1,
                    offset: range.start,
                });
            }
            Event::Start(tag) => self.start(tag, range),
            Event::End(tag) => self.end(tag),
            Event::Text(part) => self.text(text, &part, range),
            Event::Code(_) => {
                self.extend(&range, true);
                self.before = Some('`');
            }
            Event::SoftBreak | Event::HardBreak => {
                self.extend(&range, false);
                self.before = Some('\n');
            }
            _ => self.extend(&range, false),
        }
        Ok(())
    }

    fn start(&mut self, tag: Tag, range: Range<usize>) {
        match tag {
            Tag::Link {
                link_type: LinkType::WikiLink { has_pothole },
                dest_url,
                ..
            } => self.open_wiki(dest_url.to_string(), has_pothole, false, range),
            Tag::Image {
                link_type: LinkType::WikiLink { has_pothole },
                dest_url,
                ..
            } => self.open_wiki(dest_url.to_string(), has_pothole, true, range),
            Tag::Link { .. } | Tag::Image { .. } => {
                self.extend(&range, true);
                self.link_depth += 1;
            }
            Tag::Emphasis | Tag::Strong | Tag::Strikethrough => self.extend(&range, false),
            block => {
                if matches!(block, Tag::Item) {
                    // A parent item can continue after a nested list. Close its current text
                    // segment before entering the child so its span cannot swallow the child.
                    if let Some(index) = self.blocks.iter().rposition(|open| open.collects) {
                        self.flush_block(index);
                    }
                }
                self.in_code_block |= matches!(block, Tag::CodeBlock(_));
                self.before = None;
                self.blocks.push(OpenBlock {
                    collects: matches!(block, Tag::Paragraph | Tag::Item),
                    ..OpenBlock::default()
                });
            }
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Link | TagEnd::Image if self.wiki.is_some() && self.link_depth == 0 => {
                self.close_wiki()
            }
            TagEnd::Link | TagEnd::Image => self.link_depth = self.link_depth.saturating_sub(1),
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough => {}
            _ => {
                self.before = None;
                self.in_code_block = false;
                if let Some(block) = self.blocks.pop() {
                    if let (true, Some(span)) = (block.collects, block.span) {
                        self.leaves.push(Leaf {
                            span,
                            protected: block.protected,
                        });
                    }
                }
            }
        }
    }

    fn flush_block(&mut self, index: usize) {
        let block = &mut self.blocks[index];
        if let Some(span) = block.span.take() {
            self.leaves.push(Leaf {
                span,
                protected: std::mem::take(&mut block.protected),
            });
        }
    }

    /// The inline source of the innermost block grows by `range`; a `protected` one is a range no
    /// sentence may end in.
    fn extend(&mut self, range: &Range<usize>, protected: bool) {
        let Some(block) = self.blocks.last_mut() else {
            return;
        };
        let span = block.span.get_or_insert(range.clone());
        span.start = span.start.min(range.start);
        span.end = span.end.max(range.end);
        if protected {
            block.protected.push(range.clone());
        }
    }

    fn open_wiki(
        &mut self,
        destination: String,
        alias_wanted: bool,
        embed: bool,
        range: Range<usize>,
    ) {
        self.extend(&range, true);
        self.wiki = Some(OpenWikiLink {
            destination,
            alias_wanted,
            embed,
            shown: String::new(),
            range,
        });
    }

    fn close_wiki(&mut self) {
        let Some(open) = self.wiki.take() else { return };
        self.before = Some(']');
        if let Some(id) = markers::claim_target(&open.destination) {
            self.add_claim(id, open.embed, open.range);
            return;
        }
        let (target, heading) = match open.destination.split_once('#') {
            Some((target, heading)) => (target.trim(), Some(heading.trim().to_owned())),
            None => (open.destination.trim(), None),
        };
        if target.is_empty() {
            return;
        }
        let link = LinkRef {
            target: target.to_owned(),
            heading: heading.filter(|heading| !heading.is_empty()),
            alias: open.alias_wanted.then(|| open.shown.trim().to_owned()),
            embed: open.embed,
        };
        if self.seen_links.insert(link.clone()) {
            self.parsed.links.push(link);
        }
    }

    fn add_claim(&mut self, id: ClaimId, embed: bool, range: Range<usize>) {
        let reference = ClaimRef {
            claim_id: id,
            embed,
        };
        self.claim_places.push((range, id));
        if self.seen_claims.insert(reference.clone()) {
            self.parsed.claim_refs.push(reference);
        }
    }

    fn text(&mut self, source: &str, part: &str, range: Range<usize>) {
        self.extend(&range, false);
        if let Some(open) = self.wiki.as_mut() {
            open.shown.push_str(part);
            return;
        }
        // A text that differs from its source was unescaped (`\#`, `&amp;`), so its offsets do
        // not lie on the page text and it is no marker text.
        let plain = self.link_depth == 0 && !self.in_code_block && part.len() == range.len();
        if !plain {
            self.flush_pending_tag();
        }
        if plain {
            // The backslash of an escaped `\#` is dropped from the text but is not a space.
            let escaped = source[..range.start].ends_with('\\');
            let mut before = if escaped { Some('\\') } else { self.before };
            let mut start = 0;
            if let Some(mut pending) = self.pending_tag.take() {
                let prefix_end = part
                    .char_indices()
                    .find(|(_, c)| !markers::is_tag_char(*c))
                    .map_or(part.len(), |(index, _)| index);
                pending.push_str(&part[..prefix_end]);
                if prefix_end == part.len() {
                    self.pending_tag = Some(pending);
                    self.before = part.chars().last().or(self.before);
                    return;
                }
                self.add_tag(pending);
                start = prefix_end;
                before = part[..start].chars().last().or(before);
            }
            let found = markers::scan(&part[start..], range.start + start, before);
            for marker in found {
                match marker {
                    // The next part may go on with a name that ends this one.
                    Marker::Tag { name, end } if end == range.end => self.pending_tag = Some(name),
                    Marker::Tag { name, .. } => self.add_tag(name),
                    Marker::Claim { id, range } => {
                        if let Some(block) = self.blocks.last_mut() {
                            block.protected.push(range.clone());
                        }
                        self.add_claim(id, false, range);
                    }
                }
            }
        }
        self.before = part.chars().last().filter(|_| plain).or(Some('\u{1}'));
    }

    /// Tags are lowercased, and a number alone is none.
    fn add_tag(&mut self, name: String) {
        let tag = name.to_lowercase();
        if tag.chars().any(|c| !c.is_ascii_digit()) && self.seen_tags.insert(tag.clone()) {
            self.parsed.tags.push(tag);
        }
    }

    fn flush_pending_tag(&mut self) {
        if let Some(tag) = self.pending_tag.take() {
            self.add_tag(tag);
        }
    }
}
