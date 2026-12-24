//! The two markers of page text that the Markdown parser does not know: `#tag` and
//! `{{claim:<id>}}`. They are read from the text of one `Text` event, never from code, so a
//! marker inside a code span or block is not one.

use std::ops::Range;

use uuid::Uuid;

use crate::ids::ClaimId;

const CLAIM_OPEN: &str = "{{claim:";
const CLAIM_CLOSE: &str = "}}";
/// Characters after which a `#` may start a tag.
const BEFORE_TAG: &[char] = &['(', '[', '{', '"', '\''];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Marker {
    /// A tag name as written, digits only included, and where it ends in the page text.
    Tag { name: String, end: usize },
    /// A claim reference and where its `{{...}}` lies in the page text.
    Claim { id: ClaimId, range: Range<usize> },
}

/// The id of a claim written as `claim:<id>` in an embed, or `None` when it is not one.
pub(super) fn claim_target(target: &str) -> Option<ClaimId> {
    parse_claim_id(target.strip_prefix("claim:")?)
}

fn parse_claim_id(text: &str) -> Option<ClaimId> {
    // A claim id is written in its hyphenated form only, so one id has one spelling.
    if text.len() != 36 {
        return None;
    }
    Uuid::try_parse(text).ok().map(ClaimId::from_uuid)
}

/// The markers in `text`, which starts at `offset` of the page text. `before` is the character
/// that precedes it in the same block, `None` at the start of a block.
pub(super) fn scan(text: &str, offset: usize, before: Option<char>) -> Vec<Marker> {
    let mut found = Vec::new();
    let mut prev = before;
    let mut chars = text.char_indices();
    while let Some((i, c)) = chars.next() {
        if text[i..].starts_with(CLAIM_OPEN) {
            let inner_start = i + CLAIM_OPEN.len();
            let id_end = inner_start + 36;
            if text.get(id_end..id_end + CLAIM_CLOSE.len()) == Some(CLAIM_CLOSE) {
                if let Some(id) = parse_claim_id(&text[inner_start..id_end]) {
                    let end = id_end + CLAIM_CLOSE.len();
                    found.push(Marker::Claim {
                        id,
                        range: offset + i..offset + end,
                    });
                    // Skip the marker; the next character follows a `}`.
                    while chars.clone().next().is_some_and(|(j, _)| j < end) {
                        chars.next();
                    }
                    prev = Some('}');
                    continue;
                }
            }
        } else if c == '#' && prev.is_none_or(|p| p.is_whitespace() || BEFORE_TAG.contains(&p)) {
            let name: String = text[i + 1..]
                .chars()
                .take_while(|c| is_tag_char(*c))
                .collect();
            if !name.is_empty() {
                let end = offset + i + 1 + name.len();
                found.push(Marker::Tag { name, end });
            }
        }
        prev = Some(c);
    }
    found
}

pub(super) fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '/')
}
