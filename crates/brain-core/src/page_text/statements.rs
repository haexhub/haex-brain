//! The statements of a page text: the sentences of its paragraphs and list items, each with the
//! claims it references (FR-103). Headings, tables and code carry none.

use std::ops::Range;

use super::Statement;
use crate::ids::ClaimId;
use crate::lang::SentenceRules;

#[cfg(test)]
#[path = "statements_tests.rs"]
mod statements_tests;

/// The source of one paragraph or list item, with the ranges inside it that no sentence may end
/// in: link and embed text, link destinations, code spans and claim markers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Leaf {
    pub span: Range<usize>,
    pub protected: Vec<Range<usize>>,
}

/// The statements of `leaves`, in text order. `claims` are the claim references of the whole text
/// with their place in it; a statement carries those that lie inside it.
pub(super) fn cut(
    text: &str,
    leaves: &[Leaf],
    claims: &[(Range<usize>, ClaimId)],
    rules: &SentenceRules,
) -> Vec<Statement> {
    let mut statements: Vec<Statement> = Vec::new();
    for leaf in leaves {
        // A marker that stands alone goes to the sentence before it only within its own block.
        let first = statements.len();
        let source = &text[leaf.span.clone()];
        let protected: Vec<Range<usize>> = leaf
            .protected
            .iter()
            .filter(|range| range.start >= leaf.span.start && range.end <= leaf.span.end)
            .map(|range| range.start - leaf.span.start..range.end - leaf.span.start)
            .collect();
        for sentence in rules.sentence_spans_around(source, &protected) {
            let range = leaf.span.start + sentence.start..leaf.span.start + sentence.end;
            if statements.len() > first && claim_only_suffix(text, &range, claims) {
                if let Some(previous) = statements.last_mut() {
                    previous.range.end = range.end;
                    for (_, id) in claims
                        .iter()
                        .filter(|(at, _)| at.start >= range.start && at.end <= range.end)
                    {
                        if !previous.claim_ids.contains(id) {
                            previous.claim_ids.push(*id);
                        }
                    }
                    continue;
                }
            }
            let mut claim_ids: Vec<ClaimId> = Vec::new();
            for (at, id) in claims {
                if at.start >= range.start && at.end <= range.end && !claim_ids.contains(id) {
                    claim_ids.push(*id);
                }
            }
            statements.push(Statement { range, claim_ids });
        }
    }
    statements.sort_by_key(|statement| statement.range.start);
    statements
}

fn claim_only_suffix(text: &str, range: &Range<usize>, claims: &[(Range<usize>, ClaimId)]) -> bool {
    let mut cursor = range.start;
    let mut has_claim = false;
    for (at, _) in claims
        .iter()
        .filter(|(at, _)| at.start >= range.start && at.end <= range.end)
    {
        if !text[cursor..at.start].trim().is_empty() {
            return false;
        }
        cursor = at.end;
        has_claim = true;
    }
    has_claim && text[cursor..range.end].trim().is_empty()
}
