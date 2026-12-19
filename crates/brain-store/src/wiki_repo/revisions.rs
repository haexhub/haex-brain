//! Revisions of a claim: immutable rows that point at their parent, the structured value of a
//! revision, and its machine-made renderings (R4: a revision DAG, never a running number).

use brain_core::actor::Actor;
use brain_core::claim::{duplicate_key, free_text_key, Atom, Polarity, StructuredValue};
use brain_core::ids::{derive_structured_value_id, ClaimId};
use brain_core::intake::Content;
use brain_core::lang::UnitTable;
use brain_core::ports::Timestamp;
use rusqlite::{params, Connection, Row};
use uuid::Uuid;

use crate::codec::{
    enum_text, exists, from_json, parse_enum, timestamp, to_json, uuid, validate_structured,
    with_savepoint,
};
use crate::db::{Query, Raw};
use crate::error::{invalid, not_found, StoreError, StoreResult};
use crate::time;

/// The comparable form of an atom for the structured lookup: phrases ignore case and spacing,
/// and the kind of the atom stays part of the key, so a controlled term never matches a phrase.
pub fn lookup_key(atom: &Atom) -> String {
    let fold = |text: &str| {
        text.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    match atom {
        Atom::Term(term) => format!("term:{}", fold(term)),
        Atom::Surface(surface) => format!("surface:{}", fold(surface)),
        Atom::Version(version) => format!("version:{}", fold(version)),
        Atom::Measure(measure) => format!("measure:{}", to_json(measure)),
    }
}

/// Who made a revision (provenance of change): the user, a named rule of the code, or a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Author {
    User,
    Code {
        rule: String,
    },
    /// A model identity id, or `agent:<name>` for another agent that proposed through intake.
    Model {
        reference: String,
    },
}

impl Author {
    /// The author of a revision that an actor's proposal produced.
    pub fn of(actor: &Actor) -> Self {
        match actor {
            Actor::User => Self::User,
            Actor::Assistant { model_identity_id } => Self::Model {
                reference: model_identity_id.to_string(),
            },
            Actor::Agent { name, .. } => Self::Model {
                reference: format!("agent:{name}"),
            },
        }
    }

    fn columns(&self) -> (&'static str, &str) {
        match self {
            Self::User => ("user", "user"),
            Self::Code { rule } => ("code", rule),
            Self::Model { reference } => ("model", reference),
        }
    }

    fn from_columns(kind: &str, reference: String) -> StoreResult<Self> {
        match kind {
            "user" => Ok(Self::User),
            "code" => Ok(Self::Code { rule: reference }),
            "model" => Ok(Self::Model { reference }),
            other => Err(StoreError::Corrupt {
                field: "author_kind",
                reason: other.to_owned(),
            }),
        }
    }
}

#[derive(Debug, Clone)]
pub struct NewRevision<'a> {
    pub id: Uuid,
    pub claim_id: ClaimId,
    /// `None` only for the first revision of a claim.
    pub parent: Option<Uuid>,
    pub content: &'a Content,
    pub author: Author,
    pub reason: &'a str,
    pub at: Timestamp,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredRevision {
    pub id: Uuid,
    pub claim_id: ClaimId,
    pub parent: Option<Uuid>,
    pub content: Content,
    /// The comparable form of the content that the duplicate check of intake uses.
    pub duplicate_key: String,
    pub author: Author,
    pub reason: String,
    pub at: Timestamp,
}

fn structured_columns(value: &StructuredValue) -> [Option<String>; 10] {
    [
        Some(to_json(&value.subject)),
        value.property.as_ref().map(to_json),
        Some(to_json(&value.value)),
        Some(to_json(&value.scope)),
        Some(to_json(&value.qualifiers)),
        Some(enum_text(&value.polarity)),
        Some(to_json(&value.qualification)),
        Some(to_json(&value.bound_qualifiers)),
        value.position.as_ref().map(to_json),
        Some(lookup_key(&value.subject)),
    ]
}

fn insert_structured(
    conn: &Connection,
    revision: Uuid,
    value: &StructuredValue,
) -> StoreResult<()> {
    let columns = structured_columns(value);
    conn.execute(
        "INSERT INTO structured_value (id, claim_revision_id, subject, property, value, scope,
                                       qualifiers, polarity, qualification, bound_qualifiers,
                                       position, subject_key, property_key)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            derive_structured_value_id(revision).to_string(),
            revision.to_string(),
            columns[0],
            columns[1],
            columns[2],
            columns[3],
            columns[4],
            columns[5],
            columns[6],
            columns[7],
            columns[8],
            columns[9],
            value.property.as_ref().map(lookup_key),
        ],
    )?;
    Ok(())
}

/// Appends a revision to a claim. The first revision has no parent; every later one names an
/// existing revision of the same claim, so history is a DAG and nothing is replaced. The content
/// keeps the class of its claim.
pub fn append_revision(
    conn: &Connection,
    units: &UnitTable,
    revision: &NewRevision<'_>,
) -> StoreResult<()> {
    with_savepoint(conn, || {
        if let Content::Structured(value) = revision.content {
            validate_structured(value)?;
        }
        let id = revision.id.to_string();
        if exists(
            &mut Raw(conn),
            "SELECT 1 FROM removed_content WHERE id = ?1",
            &[&id],
        )? {
            return Err(StoreError::Removed {
                what: "claim revision",
                id,
            });
        }
        let (class, ty) = super::claim_class(&mut Raw(conn), revision.claim_id)?;
        if revision.content.class() != class {
            return Err(invalid("content", format!("the claim is {class:?}")));
        }
        check_parent(&mut Raw(conn), revision)?;
        let key = match revision.content {
            Content::Structured(value) => duplicate_key(units, ty, value),
            Content::FreeText(text) => free_text_key(ty, text),
        };
        let text = match revision.content {
            Content::FreeText(text) => Some(text.as_str()),
            Content::Structured(_) => None,
        };
        let (author_kind, author_ref) = revision.author.columns();
        conn.execute(
            "INSERT INTO claim_revision (id, claim_id, parent_revision_id, text, duplicate_key,
                                         author_kind, author_ref, reason, at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                revision.id.to_string(),
                revision.claim_id.to_string(),
                revision.parent.map(|p| p.to_string()),
                text,
                key,
                author_kind,
                author_ref,
                revision.reason,
                time::to_text(revision.at),
            ],
        )?;
        if let Content::Structured(value) = revision.content {
            insert_structured(conn, revision.id, value)?;
        }
        Ok(())
    })
}

fn check_parent(db: &mut impl Query, revision: &NewRevision<'_>) -> StoreResult<()> {
    let claim = revision.claim_id.to_string();
    let Some(parent) = revision.parent else {
        return if exists(
            db,
            "SELECT 1 FROM claim_revision WHERE claim_id = ?1",
            &[&claim],
        )? {
            Err(invalid(
                "parent",
                "a claim with history needs a parent revision",
            ))
        } else {
            Ok(())
        };
    };
    let owner: Option<String> = db.query_row(
        "SELECT claim_id FROM claim_revision WHERE id = ?1",
        &[&parent.to_string()],
        |row| row.get(0),
    )?;
    match owner {
        None => Err(not_found("parent revision", parent)),
        Some(owner) if owner != claim => Err(invalid(
            "parent",
            "the parent revision belongs to another claim",
        )),
        Some(_) => Ok(()),
    }
}

const REVISION_COLUMNS: &str = "claim_revision.id, claim_revision.claim_id,
     claim_revision.parent_revision_id, claim_revision.text, claim_revision.duplicate_key,
     claim_revision.author_kind, claim_revision.author_ref, claim_revision.reason,
     claim_revision.at";

/// A revision and its optional structured value, read from one statement snapshot.
struct RevisionRow {
    id: String,
    claim: String,
    parent: Option<String>,
    text: Option<String>,
    duplicate_key: String,
    kind: String,
    reference: String,
    reason: String,
    at: String,
    structured_subject: Option<String>,
    structured_property: Option<String>,
    structured_value: Option<String>,
    structured_scope: Option<String>,
    structured_qualifiers: Option<String>,
    structured_polarity: Option<String>,
    structured_qualification: Option<String>,
    structured_bound_qualifiers: Option<String>,
    structured_position: Option<String>,
}

fn revision_row(row: &Row<'_>) -> rusqlite::Result<RevisionRow> {
    Ok(RevisionRow {
        id: row.get(0)?,
        claim: row.get(1)?,
        parent: row.get(2)?,
        text: row.get(3)?,
        duplicate_key: row.get(4)?,
        kind: row.get(5)?,
        reference: row.get(6)?,
        reason: row.get(7)?,
        at: row.get(8)?,
        structured_subject: row.get(9)?,
        structured_property: row.get(10)?,
        structured_value: row.get(11)?,
        structured_scope: row.get(12)?,
        structured_qualifiers: row.get(13)?,
        structured_polarity: row.get(14)?,
        structured_qualification: row.get(15)?,
        structured_bound_qualifiers: row.get(16)?,
        structured_position: row.get(17)?,
    })
}

fn revision_from(row: RevisionRow) -> StoreResult<StoredRevision> {
    let content = match row.text {
        Some(text) => Content::FreeText(text),
        None => {
            let (
                Some(subject),
                property,
                Some(value),
                Some(scope),
                Some(qualifiers),
                Some(polarity),
                Some(qualification),
                Some(bound_qualifiers),
                position,
            ) = (
                row.structured_subject,
                row.structured_property,
                row.structured_value,
                row.structured_scope,
                row.structured_qualifiers,
                row.structured_polarity,
                row.structured_qualification,
                row.structured_bound_qualifiers,
                row.structured_position,
            )
            else {
                return Err(StoreError::Corrupt {
                    field: "structured_value",
                    reason: format!(
                        "revision {} has neither text nor a structured value",
                        row.id
                    ),
                });
            };
            Content::Structured(StructuredValue {
                subject: from_json("subject", &subject)?,
                property: property.map(|p| from_json("property", &p)).transpose()?,
                value: from_json("value", &value)?,
                scope: from_json("scope", &scope)?,
                qualifiers: from_json("qualifiers", &qualifiers)?,
                polarity: parse_enum::<Polarity>("polarity", &polarity)?,
                qualification: from_json("qualification", &qualification)?,
                bound_qualifiers: from_json("bound_qualifiers", &bound_qualifiers)?,
                position: position.map(|p| from_json("position", &p)).transpose()?,
            })
        }
    };
    Ok(StoredRevision {
        id: uuid("revision id", &row.id)?,
        claim_id: ClaimId::from_uuid(uuid("claim id", &row.claim)?),
        parent: row
            .parent
            .map(|p| uuid("parent revision id", &p))
            .transpose()?,
        content,
        duplicate_key: row.duplicate_key,
        author: Author::from_columns(&row.kind, row.reference)?,
        reason: row.reason,
        at: timestamp("revision time", &row.at)?,
    })
}

/// Every revision of a claim, oldest first (by time, then id).
pub fn revisions(db: &mut impl Query, claim: ClaimId) -> StoreResult<Vec<StoredRevision>> {
    let rows = db.query_map(
        &format!(
            "SELECT {REVISION_COLUMNS}, structured_value.subject, structured_value.property,
                    structured_value.value, structured_value.scope, structured_value.qualifiers,
                    structured_value.polarity, structured_value.qualification,
                    structured_value.bound_qualifiers, structured_value.position
             FROM claim_revision
             LEFT JOIN structured_value ON structured_value.claim_revision_id = claim_revision.id
             WHERE claim_id = ?1
               AND NOT EXISTS (SELECT 1 FROM removed_content WHERE id = claim_revision.id
                               AND kind = 'claim_revision')
             ORDER BY claim_revision.at, claim_revision.id"
        ),
        &[&claim.to_string()],
        revision_row,
    )?;
    rows.into_iter().map(revision_from).collect()
}

const CURRENT_FILTER: &str = "claim_id = ?1 AND NOT EXISTS (
    SELECT 1 FROM claim_revision child WHERE child.parent_revision_id = claim_revision.id)";

/// The revision no other revision names as its parent. When concurrent edits left several, the
/// latest by time and then id is the current one.
pub fn current_revision(
    db: &mut impl Query,
    claim: ClaimId,
) -> StoreResult<Option<StoredRevision>> {
    db.query_row(
        &format!(
            "SELECT {REVISION_COLUMNS}, structured_value.subject, structured_value.property,
                    structured_value.value, structured_value.scope, structured_value.qualifiers,
                    structured_value.polarity, structured_value.qualification,
                    structured_value.bound_qualifiers, structured_value.position
             FROM claim_revision
             LEFT JOIN structured_value ON structured_value.claim_revision_id = claim_revision.id
             WHERE {CURRENT_FILTER}
             ORDER BY claim_revision.at DESC, claim_revision.id DESC LIMIT 1"
        ),
        &[&claim.to_string()],
        revision_row,
    )?
    .map(revision_from)
    .transpose()
}

/// The duplicate key of the current revision of a claim.
pub(crate) fn current_key(db: &mut impl Query, claim: ClaimId) -> StoreResult<String> {
    db.query_row(
        &format!(
            "SELECT duplicate_key FROM claim_revision WHERE {CURRENT_FILTER}
             ORDER BY at DESC, id DESC LIMIT 1"
        ),
        &[&claim.to_string()],
        |row| row.get(0),
    )?
    .ok_or_else(|| not_found("revision of claim", claim))
}

#[derive(Debug, Clone)]
pub struct NewRendering<'a> {
    pub id: Uuid,
    pub revision_id: Uuid,
    pub text: &'a str,
    pub language: &'a str,
    /// The model record that produced it, once model records exist.
    pub model_record_id: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredRendering {
    pub id: Uuid,
    pub revision_id: Uuid,
    pub text: String,
    pub language: String,
    /// Always true: a rendering is never evidence (FR-038).
    pub machine_made: bool,
    pub model_record_id: Option<String>,
}

pub fn add_rendering(conn: &Connection, rendering: &NewRendering<'_>) -> StoreResult<()> {
    conn.execute(
        "INSERT INTO rendering (id, claim_revision_id, text, language, machine_made, model_record_id)
         VALUES (?1, ?2, ?3, ?4, 1, ?5)",
        params![
            rendering.id.to_string(),
            rendering.revision_id.to_string(),
            rendering.text,
            rendering.language,
            rendering.model_record_id,
        ],
    )?;
    Ok(())
}

pub fn renderings(db: &mut impl Query, revision: Uuid) -> StoreResult<Vec<StoredRendering>> {
    let rows = db.query_map(
        "SELECT id, text, language, machine_made, model_record_id FROM rendering
         WHERE claim_revision_id = ?1 ORDER BY id",
        &[&revision.to_string()],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, bool>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        },
    )?;
    rows.into_iter()
        .map(|(id, text, language, machine_made, model_record_id)| {
            Ok(StoredRendering {
                id: uuid("rendering id", &id)?,
                revision_id: revision,
                text,
                language,
                machine_made,
                model_record_id,
            })
        })
        .collect()
}
