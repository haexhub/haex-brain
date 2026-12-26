//! Reading a proposal given as JSON into the facade's [`ProposalInput`], as the vault's
//! `brain_propose` receives it from the model (contracts/chat-tools.md). The page and the frame
//! pages are named by title in the wiki of the named expert, the content is either `structured`
//! or `free_text`, and each quote names its source by locator; a quote from a repository names
//! both `revision` and `path`.
//!
//! ```json
//! {
//!   "expert": "Physik",
//!   "page": "Pendel",
//!   "type": "measured_value",
//!   "frame_independent": true,
//!   "structured": {
//!     "subject": { "kind": "surface", "value": "Pendel" },
//!     "property": { "kind": "term", "value": "mass" },
//!     "value": { "kind": "measure", "value": { "value": 0.5, "unit": "kg" } }
//!   },
//!   "quotes": [{ "source": "pendel.txt", "text": "…", "language": "de" }]
//! }
//! ```

use brain_core::actor::Actor;
use brain_core::claim::{
    ClaimType, FactRelease, OrderRelation, Polarity, Position, StructuredValue,
};
use brain_core::ids::{ClaimId, RepositoryPath};
use brain_core::intake::{Content, FrameBasis, FrameLink};
use brain_core::lang::{BoundRelation, HedgeKind};
use brain_store::db::Query;
use brain_store::source_repo::SourceType;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;
use uuid::Uuid;

use crate::error::{KbError, KbResult};
use crate::pages::find_page;
use crate::propose::{ProposalInput, QuoteInput};
use crate::sources::{RepositoryFile, SourceRequest};

#[cfg(test)]
#[path = "proposal_input_tests.rs"]
mod tests;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProposalJson {
    expert: String,
    page: String,
    #[serde(rename = "type")]
    ty: ClaimType,
    #[serde(default, deserialize_with = "deserialize_strict_optional_structured")]
    structured: Option<StructuredValue>,
    free_text: Option<String>,
    #[serde(default, deserialize_with = "deserialize_strict_optional_position")]
    position: Option<Position>,
    #[serde(default)]
    frame_independent: bool,
    #[serde(default)]
    frames: Vec<FrameEntry>,
    #[serde(default)]
    derived: bool,
    #[serde(default)]
    derived_from: Vec<Uuid>,
    release: Option<FactRelease>,
    #[serde(default)]
    quotes: Vec<QuoteEntry>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictMeasure {
    value: f64,
    #[serde(default)]
    unit: String,
    #[serde(default)]
    uncertainty: Option<f64>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum StrictAtom {
    Term(String),
    Surface(String),
    Measure(StrictMeasure),
    Version(String),
}

#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictPartialDate {
    year: i32,
    #[serde(default)]
    month: Option<u8>,
    #[serde(default)]
    day: Option<u8>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictPosition {
    holder: String,
    #[serde(default)]
    given_on: Option<StrictPartialDate>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum StrictClaimValue {
    Measure(StrictMeasure),
    Term(String),
    Text(String),
    Expression(String),
    Date(StrictPartialDate),
    Order {
        relation: OrderRelation,
        other: StrictAtom,
    },
    Steps(Vec<String>),
}

#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictStructuredValue {
    subject: StrictAtom,
    #[serde(default)]
    property: Option<StrictAtom>,
    value: StrictClaimValue,
    #[serde(default)]
    scope: Vec<StrictAtom>,
    #[serde(default)]
    qualifiers: Vec<StrictAtom>,
    #[serde(default)]
    polarity: Polarity,
    #[serde(default)]
    qualification: BTreeSet<HedgeKind>,
    #[serde(default)]
    bound_qualifiers: BTreeSet<BoundRelation>,
    #[serde(default)]
    position: Option<StrictPosition>,
}

fn deserialize_strict_optional_structured<'de, D>(
    deserializer: D,
) -> Result<Option<StructuredValue>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;
    value
        .map(|value| {
            let _: StrictStructuredValue =
                serde_json::from_value(value.clone()).map_err(serde::de::Error::custom)?;
            serde_json::from_value(value).map_err(serde::de::Error::custom)
        })
        .transpose()
}

fn deserialize_strict_optional_position<'de, D>(
    deserializer: D,
) -> Result<Option<Position>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;
    value
        .map(|value| {
            let _: StrictPosition =
                serde_json::from_value(value.clone()).map_err(serde::de::Error::custom)?;
            serde_json::from_value(value).map_err(serde::de::Error::custom)
        })
        .transpose()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FrameEntry {
    /// Title of a frame page in the same wiki.
    page: String,
    /// The frame was inferred rather than stated by the source.
    #[serde(default)]
    inferred: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct QuoteEntry {
    source: String,
    text: String,
    language: String,
    revision: Option<String>,
    path: Option<String>,
}

/// Reads the structure of a claim, as `structured` holds it in a proposal. A field it does not
/// know is refused.
pub fn structured_value(value: &Value) -> KbResult<StructuredValue> {
    deserialize_strict_optional_structured(value)
        .map_err(|error| KbError::Invalid(format!("invalid structure: {error}")))?
        .ok_or_else(|| KbError::Invalid("no structure".into()))
}

fn parse(proposal: &Value) -> KbResult<ProposalJson> {
    ProposalJson::deserialize(proposal)
        .map_err(|error| KbError::Invalid(format!("invalid proposal: {error}")))
}

fn content(proposal: &ProposalJson) -> KbResult<Content> {
    match (&proposal.structured, &proposal.free_text) {
        (Some(value), None) => Ok(Content::Structured(value.clone())),
        (None, Some(text)) => Ok(Content::FreeText(text.clone())),
        _ => Err(KbError::Invalid(
            "a proposal has either `structured` or `free_text`".into(),
        )),
    }
}

/// The request for a locator: a web page for `http(s)://`, a PDF by its extension, a file of a
/// repository when a commit and path are given, otherwise a text file.
fn request(locator: &str, file: Option<RepositoryFile>) -> SourceRequest {
    let lower = locator.trim().to_lowercase();
    let ty = if file.is_some() {
        SourceType::Repository
    } else if lower.ends_with(".pdf") {
        SourceType::Pdf
    } else if lower.starts_with("http://") || lower.starts_with("https://") {
        SourceType::Web
    } else {
        SourceType::TextFile
    };
    SourceRequest {
        locator: locator.trim().to_owned(),
        ty,
        file,
    }
}

fn quote(entry: &QuoteEntry) -> KbResult<QuoteInput> {
    let file = match (&entry.revision, &entry.path) {
        (Some(revision), Some(path)) => Some(RepositoryFile {
            revision: revision.clone(),
            path: RepositoryPath::parse(path)
                .map_err(|error| KbError::Invalid(format!("path {path:?}: {error}")))?,
        }),
        (None, None) => None,
        _ => {
            return Err(KbError::Invalid(
                "a repository quote needs both `revision` and `path`".into(),
            ))
        }
    };
    Ok(QuoteInput {
        source: request(&entry.source, file),
        text: entry.text.clone(),
        language: entry.language.clone(),
    })
}

/// Reads `proposal` and finds its page and frame pages for `actor`, ready for
/// [`crate::propose::propose`]. Malformed input is refused as invalid; a page that does not exist
/// is not found.
pub fn proposal_input(
    db: &mut impl Query,
    actor: &Actor,
    proposal: &Value,
) -> KbResult<ProposalInput> {
    let proposal = parse(proposal)?;
    let page = find_page(db, actor, &proposal.expert, &proposal.page)?;
    let mut frames = Vec::new();
    for frame in &proposal.frames {
        frames.push(FrameLink {
            frame: find_page(db, actor, &proposal.expert, &frame.page)?.id,
            basis: if frame.inferred {
                FrameBasis::Inferred
            } else {
                FrameBasis::StatedBySource
            },
        });
    }
    Ok(ProposalInput {
        page: page.id,
        ty: proposal.ty,
        content: content(&proposal)?,
        position: proposal.position.clone(),
        quotes: proposal.quotes.iter().map(quote).collect::<KbResult<_>>()?,
        frame_independent: proposal.frame_independent,
        frames,
        derived: proposal.derived,
        derived_from: proposal
            .derived_from
            .iter()
            .copied()
            .map(ClaimId::from_uuid)
            .collect(),
        release: proposal.release.unwrap_or(FactRelease::None),
    })
}
