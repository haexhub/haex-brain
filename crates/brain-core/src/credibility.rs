//! Credibility of sources and claims (FR-008 to FR-010, FR-044).
//!
//! A source is rated from the kind of its publisher by published rules (`data/credibility`), and the
//! user's rating always outranks a rule. Sources that rely on one another count once, so a
//! repeated report does not look like corroboration. The credibility of a claim is computed from
//! its sources alone, and the explanation it carries is enough to reproduce the level.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::claim::EvidenceStatus;
use crate::error::ValidationError;
use crate::ids::SourceId;
use crate::ports::Timestamp;

const RULES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../data/credibility/rules.toml"
));

/// Independent sources from which a claim counts as corroborated.
const CORROBORATED_FROM: usize = 2;

/// How far a source or claim is trusted. `Unrated` is shown as such and never counted as low.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Unrated,
    Low,
    Medium,
    High,
}

impl Level {
    pub fn label(&self) -> &'static str {
        match self {
            Level::Unrated => "unrated",
            Level::Low => "low",
            Level::Medium => "medium",
            Level::High => "high",
        }
    }
}

/// Who set a rating.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum RatedBy {
    /// The published rule for this kind of publisher, or `unrated` when there is none.
    Rule(String),
    User,
}

/// One rating of a source with the reasons it gives.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rating {
    pub level: Level,
    pub at: Timestamp,
    pub set_by: RatedBy,
    pub reasons: Vec<String>,
}

impl Rating {
    /// A rating the user sets (FR-009): every reason is stated, kept trimmed, and there is at
    /// least one.
    pub fn by_user(
        level: Level,
        reasons: &[String],
        at: Timestamp,
    ) -> Result<Self, ValidationError> {
        let reasons: Vec<String> = reasons.iter().map(|r| r.trim().to_owned()).collect();
        if reasons.is_empty() || reasons.iter().any(String::is_empty) {
            return Err(ValidationError::EmptyField("reasons"));
        }
        Ok(Self {
            level,
            at,
            set_by: RatedBy::User,
            reasons,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Corroboration {
    pub min_independent_sources: usize,
    pub min_level: Level,
    pub raises_to: Level,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct KindRule {
    id: String,
    level: Level,
    reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct RulesFile {
    corroboration: Corroboration,
    #[serde(default)]
    publisher_kind: Vec<KindRule>,
}

/// The published rating rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rules {
    corroboration: Corroboration,
    kinds: BTreeMap<String, KindRule>,
}

fn invalid(reason: impl Into<String>) -> ValidationError {
    ValidationError::InvalidValue {
        field: "credibility rules",
        reason: reason.into(),
    }
}

impl Rules {
    pub fn builtin() -> Result<Self, ValidationError> {
        Self::from_toml(RULES)
    }

    pub fn from_toml(text: &str) -> Result<Self, ValidationError> {
        let file: RulesFile = toml::from_str(text).map_err(|e| invalid(e.to_string()))?;
        let c = file.corroboration;
        if c.min_independent_sources < CORROBORATED_FROM {
            return Err(invalid(format!(
                "corroboration needs at least {CORROBORATED_FROM} independent sources"
            )));
        }
        if c.min_level == Level::Unrated || c.raises_to < c.min_level {
            return Err(invalid(
                "corroboration must raise to at least its minimum level",
            ));
        }
        let mut kinds = BTreeMap::new();
        for rule in file.publisher_kind {
            if rule.id.trim().is_empty() || rule.reason.trim().is_empty() {
                return Err(invalid("a publisher kind needs an id and a reason"));
            }
            if rule.level == Level::Unrated {
                return Err(invalid(format!(
                    "kind {} must not rate as unrated",
                    rule.id
                )));
            }
            if kinds.insert(rule.id.clone(), rule.clone()).is_some() {
                return Err(invalid(format!("kind {} is defined twice", rule.id)));
            }
        }
        Ok(Self {
            corroboration: c,
            kinds,
        })
    }

    pub fn corroboration(&self) -> Corroboration {
        self.corroboration
    }

    /// The rating a source gets from the kind of its publisher; unknown kinds stay unrated.
    pub fn rate_publisher(&self, kind: Option<&str>, at: Timestamp) -> Rating {
        match kind.and_then(|k| self.kinds.get(k)) {
            Some(rule) => Rating {
                level: rule.level,
                at,
                set_by: RatedBy::Rule(rule.id.clone()),
                reasons: vec![rule.reason.clone()],
            },
            None => Rating {
                level: Level::Unrated,
                at,
                set_by: RatedBy::Rule("unrated".into()),
                reasons: vec!["no published rule applies to this kind of publisher".into()],
            },
        }
    }
}

/// All ratings of one source, oldest first. The user's latest rating outranks every rule rating.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RatingHistory {
    entries: Vec<Rating>,
}

impl RatingHistory {
    pub fn new(initial: Rating) -> Self {
        Self {
            entries: vec![initial],
        }
    }

    pub fn entries(&self) -> &[Rating] {
        &self.entries
    }

    pub fn current(&self) -> &Rating {
        self.entries
            .iter()
            .rev()
            .find(|r| r.set_by == RatedBy::User)
            .unwrap_or_else(|| self.entries.last().expect("a history has an entry"))
    }

    pub fn record_rule_rating(&mut self, rating: Rating) {
        self.entries.push(rating);
    }

    pub fn override_by_user(
        &mut self,
        level: Level,
        reason: &str,
        at: Timestamp,
    ) -> Result<(), ValidationError> {
        self.entries
            .push(Rating::by_user(level, &[reason.to_owned()], at)?);
        Ok(())
    }
}

/// A source as far as credibility is concerned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceNode {
    pub id: SourceId,
    /// Sources this one repeats or builds on; they need not be listed themselves.
    pub relies_on: Vec<SourceId>,
    pub rating: Rating,
}

/// The sources behind one independent voice, with their best level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub level: Level,
    pub members: Vec<(SourceId, Rating)>,
}

/// Listed sources, deduplicated by id (user ratings win, then newest) and joined into groups through
/// the `relies_on` links. Deterministic whatever the input order.
fn groups(sources: &[SourceNode]) -> Vec<Group> {
    let mut best: BTreeMap<SourceId, (Rating, BTreeSet<SourceId>)> = BTreeMap::new();
    for source in sources {
        let entry = best
            .entry(source.id)
            .or_insert_with(|| (source.rating.clone(), BTreeSet::new()));
        entry.1.extend(source.relies_on.iter().copied());
        let candidate_user = source.rating.set_by == RatedBy::User;
        let current_user = entry.0.set_by == RatedBy::User;
        let replace = if candidate_user != current_user {
            candidate_user
        } else {
            source.rating.at > entry.0.at
                || (source.rating.at == entry.0.at
                    && (&source.rating.level, &source.rating.reasons)
                        > (&entry.0.level, &entry.0.reasons))
        };
        if replace {
            entry.0 = source.rating.clone();
        }
    }
    let mut links: BTreeMap<SourceId, BTreeSet<SourceId>> = BTreeMap::new();
    for (id, (_, dependencies)) in &best {
        links.entry(*id).or_default();
        for other in dependencies {
            links.entry(*id).or_default().insert(*other);
            links.entry(*other).or_default().insert(*id);
        }
    }
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();
    for start in best.keys() {
        if seen.contains(start) {
            continue;
        }
        let mut members = Vec::new();
        let mut stack = vec![*start];
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            if let Some((rating, _)) = best.get(&id) {
                members.push((id, rating.clone()));
            }
            stack.extend(links[&id].iter().copied());
        }
        members.sort_by_key(|m| m.0);
        let level = members
            .iter()
            .map(|(_, r)| r.level)
            .max()
            .unwrap_or(Level::Unrated);
        result.push(Group { level, members });
    }
    result.sort_by_key(|g| (Reverse(g.level), g.members[0].0));
    result
}

/// Number of independent groups of sources: sources that rely on one another count once.
pub fn independent_count(sources: &[SourceNode]) -> usize {
    groups(sources).len()
}

/// Evidence status of a fact from the number of independent sources. Contested and superseded
/// come from disagreements and replacement, not from here.
pub fn evidence_status(rules: &Rules, sources: &[SourceNode]) -> EvidenceStatus {
    let groups = groups(sources);
    let qualifying = groups
        .iter()
        .filter(|group| group.level >= rules.corroboration.min_level)
        .count();
    if qualifying >= rules.corroboration.min_independent_sources {
        EvidenceStatus::Corroborated
    } else {
        EvidenceStatus::SingleSource
    }
}

fn level_of(groups: &[Group], rule: &Corroboration) -> Level {
    let best = groups
        .iter()
        .map(|g| g.level)
        .max()
        .unwrap_or(Level::Unrated);
    let strong = groups.iter().filter(|g| g.level >= rule.min_level).count();
    if strong >= rule.min_independent_sources {
        best.max(rule.raises_to)
    } else {
        best
    }
}

/// Everything the level of a claim was computed from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Explanation {
    pub groups: Vec<Group>,
    pub corroboration: Corroboration,
    pub level: Level,
}

impl Explanation {
    /// The level these groups give under `rules`, without the sources themselves.
    pub fn reproduce(&self, rules: &Rules) -> Level {
        level_of(&self.groups, &rules.corroboration)
    }
}

/// The credibility of a claim and how it came about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimCredibility {
    pub level: Level,
    pub independent_sources: usize,
    pub explanation: Explanation,
}

impl ClaimCredibility {
    /// A plain-text account of the level; the same sources always give the same text.
    pub fn explain(&self) -> String {
        let e = &self.explanation;
        let n = self.independent_sources;
        let mut text = format!("{n} independent source{}\n", if n == 1 { "" } else { "s" });
        for (index, group) in e.groups.iter().enumerate() {
            let _ = writeln!(text, "group {}: {}", index + 1, group.level.label());
            for (id, rating) in &group.members {
                let by = match &rating.set_by {
                    RatedBy::User => "set by the user".to_owned(),
                    RatedBy::Rule(rule) => format!("rule {rule}"),
                };
                let _ = writeln!(
                    text,
                    "  {id}: {} ({by}: {})",
                    rating.level.label(),
                    rating.reasons.join("; ")
                );
            }
        }
        let c = &e.corroboration;
        let _ = writeln!(
            text,
            "corroboration: {} independent sources at {} or above raise the claim to {}",
            c.min_independent_sources,
            c.min_level.label(),
            c.raises_to.label()
        );
        let _ = write!(text, "credibility: {}", e.level.label());
        text
    }
}

/// Credibility of a claim from the sources that support it.
pub fn claim_credibility(rules: &Rules, sources: &[SourceNode]) -> ClaimCredibility {
    let groups = groups(sources);
    let level = level_of(&groups, &rules.corroboration);
    ClaimCredibility {
        level,
        independent_sources: groups.len(),
        explanation: Explanation {
            groups,
            corroboration: rules.corroboration,
            level,
        },
    }
}

#[cfg(test)]
#[path = "credibility_tests.rs"]
mod credibility_tests;
