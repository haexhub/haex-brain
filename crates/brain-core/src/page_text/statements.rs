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
    let mut statements = Vec::new();
    for leaf in leaves {
        let source = &text[leaf.span.clone()];
        let protected: Vec<Range<usize>> = leaf
            .protected
            .iter()
            .filter(|range| range.start >= leaf.span.start && range.end <= leaf.span.end)
            .map(|range| range.start - leaf.span.start..range.end - leaf.span.start)
            .collect();
        for sentence in rules.sentence_spans_around(source, &protected) {
            let range = leaf.span.start + sentence.start..leaf.span.start + sentence.end;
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
