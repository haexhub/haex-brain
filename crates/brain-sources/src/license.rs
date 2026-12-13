//! License status from what a source states (FR-076, FR-077): a known license, read from an SPDX
//! identifier, a license name or a Creative Commons statement in English or German, or
//! `unknown`. Nothing is assumed: a statement that names no license, names one this module does
//! not know, combines several (an SPDX expression with `OR`/`AND`) or contradicts itself is
//! `unknown`. The terms of a known license (redistribution, quotation, attribution, share-alike)
//! are those the license text itself grants or asks for; the shared rule in
//! `brain_core::package::license` decides what may leave.

use std::sync::LazyLock;

use brain_core::package::license::{KnownLicense, LicenseStatus};
use regex::Regex;

#[cfg(test)]
#[path = "license_tests.rs"]
mod license_tests;

#[derive(Debug, Clone, Copy)]
struct Terms {
    redistribution: bool,
    quotation: bool,
    attribution: bool,
    share_alike: bool,
}

/// Copies and quotes allowed when the notice is kept.
const NOTICE: Terms = Terms {
    redistribution: true,
    quotation: true,
    attribution: true,
    share_alike: false,
};
/// As [`NOTICE`], and changed versions stay under the same license.
const COPYLEFT: Terms = Terms {
    share_alike: true,
    ..NOTICE
};
/// No conditions at all.
const NONE: Terms = Terms {
    attribution: false,
    ..NOTICE
};
/// "All rights reserved" grants no redistribution. It does not forbid quoting, which the law
/// allows without a grant, so quotation stays allowed under the shared rule.
const RESERVED: Terms = Terms {
    redistribution: false,
    quotation: true,
    attribution: false,
    share_alike: false,
};

/// Software licenses by SPDX identifier. Creative Commons identifiers are read by the Creative
/// Commons reader instead, so their name has one spelling.
const SPDX: [(&str, Terms); 17] = [
    ("MIT", NOTICE),
    ("Apache-2.0", NOTICE),
    ("BSD-2-Clause", NOTICE),
    ("BSD-3-Clause", NOTICE),
    ("GPL-2.0-only", COPYLEFT),
    ("GPL-2.0-or-later", COPYLEFT),
    ("GPL-3.0-only", COPYLEFT),
    ("GPL-3.0-or-later", COPYLEFT),
    ("LGPL-2.1-only", COPYLEFT),
    ("LGPL-2.1-or-later", COPYLEFT),
    ("LGPL-3.0-only", COPYLEFT),
    ("LGPL-3.0-or-later", COPYLEFT),
    ("AGPL-3.0-only", COPYLEFT),
    ("AGPL-3.0-or-later", COPYLEFT),
    ("MPL-2.0", COPYLEFT),
    ("Unlicense", NONE),
    ("0BSD", NONE),
];

fn license(name: &str, terms: Terms) -> KnownLicense {
    KnownLicense {
        name: name.to_owned(),
        allows_redistribution: terms.redistribution,
        allows_quotation: terms.quotation,
        requires_attribution: terms.attribution,
        requires_share_alike: terms.share_alike,
    }
}

/// One mention of a license in a statement: a license this module knows, or `None` for a
/// mention it cannot read (an unlisted identifier, an expression, impossible terms).
type Finding = Option<KnownLicense>;

/// The license a source states, or `unknown`.
pub fn license_from_statement(statement: &str) -> LicenseStatus {
    let mut findings = spdx_findings(statement);
    findings.extend(name_findings(statement));
    findings.extend(creative_commons_findings(&words(statement)));
    decide(findings)
}

/// Known only when every mention reads and all of them name the same license.
fn decide(findings: Vec<Finding>) -> LicenseStatus {
    let mut found: Option<KnownLicense> = None;
    for finding in findings {
        let Some(license) = finding else {
            return LicenseStatus::Unknown;
        };
        match &found {
            Some(previous) if *previous != license => return LicenseStatus::Unknown,
            Some(_) => {}
            None => found = Some(license),
        }
    }
    found.map_or(LicenseStatus::Unknown, LicenseStatus::Known)
}

fn spdx_lookup(id: &str, ignore_case: bool) -> Option<KnownLicense> {
    SPDX.iter()
        .find(|(name, _)| {
            if ignore_case {
                name.eq_ignore_ascii_case(id)
            } else {
                *name == id
            }
        })
        .map(|(name, terms)| license(name, *terms))
}

static SPDX_TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)SPDX-License-Identifier:[ \t]*([^\r\n]*)").expect("valid SPDX tag pattern")
});

/// `SPDX-License-Identifier:` lines (identifiers compared without case, as SPDX does), and a
/// whole statement that is one identifier in its exact spelling, so that a plain word such as
/// the German "mit" is never read as a license.
fn spdx_findings(statement: &str) -> Vec<Finding> {
    let mut findings: Vec<Finding> = SPDX_TAG
        .captures_iter(statement)
        .map(|captures| {
            let tokens: Vec<&str> = captures[1]
                .split_whitespace()
                .filter(|token| !matches!(*token, "*/" | "-->"))
                .collect();
            match tokens.as_slice() {
                [id] if is_creative_commons_id(id) => single_creative_commons(id),
                [id] => spdx_lookup(id, true),
                _ => None,
            }
        })
        .collect();
    let whole = statement.trim();
    if !whole.is_empty() && !whole.contains(char::is_whitespace) {
        if let Some(found) = spdx_lookup(whole, false) {
            findings.push(Some(found));
        }
    }
    findings
}

fn is_creative_commons_id(id: &str) -> bool {
    id.get(..2)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("cc"))
}

fn single_creative_commons(id: &str) -> Finding {
    let parts: Vec<&str> = id.split('-').collect();
    let valid = match parts.as_slice() {
        [cc0] if cc0.eq_ignore_ascii_case("CC0") => true,
        [cc0, version] if cc0.eq_ignore_ascii_case("CC0") && *version == "1.0" => true,
        [cc, by, rest @ ..] if cc.eq_ignore_ascii_case("CC") && by.eq_ignore_ascii_case("BY") => {
            let mut terms = rest.iter().copied().peekable();
            let mut valid = true;
            while matches!(terms.peek(), Some(term) if ["NC", "SA", "ND"].iter().any(|allowed| term.eq_ignore_ascii_case(allowed)))
            {
                terms.next();
            }
            if let Some(version) = terms.next() {
                valid &= is_version(version) && terms.next().is_none();
            }
            valid && terms.next().is_none()
        }
        _ => false,
    };
    if !valid {
        return None;
    }
    match creative_commons_findings(&words(id)).as_slice() {
        [finding] => finding.clone(),
        _ => None,
    }
}

static NAMES: LazyLock<[(Regex, KnownLicense); 3]> = LazyLock::new(|| {
    let pattern = |expression: &str| Regex::new(expression).expect("valid license pattern");
    [
        (
            pattern(r"\bMIT(?:-Lizenz|[ \t]+(?i:Lizenz|License))\b"),
            license("MIT", NOTICE),
        ),
        (
            pattern(r"(?i)\bapache(?:\s+license|[ -]lizenz),?\s+(?:version\s+)?2\.0\b"),
            license("Apache-2.0", NOTICE),
        ),
        (
            pattern(r"(?i)\ball\s+rights\s+reserved\b|\balle\s+rechte\s+vorbehalten\b"),
            license("all rights reserved", RESERVED),
        ),
    ]
});

fn name_findings(statement: &str) -> Vec<Finding> {
    let findings: Vec<Finding> = NAMES
        .iter()
        .filter(|(pattern, _)| pattern.is_match(statement))
        .map(|(_, license)| Some(license.clone()))
        .collect();
    if !findings.is_empty()
        && words(statement)
            .iter()
            .any(|word| matches!(word.as_str(), "or" | "and"))
    {
        vec![None]
    } else {
        findings
    }
}

/// Lowercase words; everything but letters, digits and inner dots separates them.
fn words(statement: &str) -> Vec<String> {
    statement
        .to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '.'))
        .map(|word| word.trim_matches('.'))
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Element {
    By,
    NonCommercial,
    ShareAlike,
    NoDerivatives,
}

/// Spellings of the license elements in English, German and the short form.
const ELEMENTS: [(&[&str], Element); 18] = [
    (&["by"], Element::By),
    (&["attribution"], Element::By),
    (&["namensnennung"], Element::By),
    (&["nc"], Element::NonCommercial),
    (&["noncommercial"], Element::NonCommercial),
    (&["non", "commercial"], Element::NonCommercial),
    (&["nicht", "kommerziell"], Element::NonCommercial),
    (&["sa"], Element::ShareAlike),
    (&["sharealike"], Element::ShareAlike),
    (&["share", "alike"], Element::ShareAlike),
    (
        &["weitergabe", "unter", "gleichen", "bedingungen"],
        Element::ShareAlike,
    ),
    (&["nd"], Element::NoDerivatives),
    (&["noderivatives"], Element::NoDerivatives),
    (&["noderivs"], Element::NoDerivatives),
    (&["no", "derivatives"], Element::NoDerivatives),
    (&["no", "derivative", "works"], Element::NoDerivatives),
    (&["keine", "bearbeitungen"], Element::NoDerivatives),
    (&["keine", "bearbeitung"], Element::NoDerivatives),
];

fn starts_with(words: &[String], phrase: &[&str]) -> bool {
    words.len() >= phrase.len() && words.iter().zip(phrase).all(|(word, part)| word == part)
}

fn element_at(words: &[String]) -> Option<(Element, usize)> {
    ELEMENTS
        .iter()
        .filter(|(phrase, _)| starts_with(words, phrase))
        .max_by_key(|(phrase, _)| phrase.len())
        .map(|(phrase, element)| (*element, phrase.len()))
}

fn is_version(word: &str) -> bool {
    matches!(word.as_bytes(), [major, b'.', minor] if major.is_ascii_digit() && minor.is_ascii_digit())
}

/// Every Creative Commons mention: CC0, or "Creative Commons"/"CC" followed by its elements and
/// an optional version.
fn creative_commons_findings(words: &[String]) -> Vec<Finding> {
    let mut findings = Vec::new();
    let mut index = 0;
    while index < words.len() {
        let rest = &words[index..];
        if starts_with(rest, &["cc0"])
            || starts_with(rest, &["cc", "zero"])
            || starts_with(rest, &["creative", "commons", "zero"])
        {
            let prefix = if starts_with(rest, &["creative", "commons", "zero"]) {
                3
            } else if starts_with(rest, &["cc", "zero"]) {
                2
            } else {
                1
            };
            let explicit_version = rest.get(prefix).filter(|word| is_version(word));
            findings.push(
                if explicit_version.is_some_and(|version| version != "1.0") {
                    Some(None)
                } else {
                    Some(license("CC0 1.0", NONE))
                },
            );
            let version_count = if explicit_version.is_some() { 1 } else { 0 };
            index += prefix + version_count;
            continue;
        }
        let prefix = if starts_with(rest, &["creative", "commons"]) {
            2
        } else if starts_with(rest, &["cc"]) {
            1
        } else {
            index += 1;
            continue;
        };
        if prefix == 1 && index > 0 {
            let licensing_context = words[..index]
                .iter()
                .rev()
                .take(5)
                .any(|word| matches!(word.as_str(), "license" | "licensed" | "under"));
            if !licensing_context {
                index += 1;
                continue;
            }
        }
        let (finding, consumed) = creative_commons_terms(&rest[prefix..]);
        findings.extend(finding);
        index += prefix + consumed;
    }
    findings
}

/// Reads the elements after "Creative Commons"; `None` when no element follows (a mere mention
/// of Creative Commons states no license).
fn creative_commons_terms(words: &[String]) -> (Option<Finding>, usize) {
    let mut elements = Vec::new();
    let mut consumed = 0;
    while let Some((element, length)) = element_at(&words[consumed..]) {
        elements.push(element);
        consumed += length;
    }
    if elements.is_empty() {
        return (None, 0);
    }
    let version = words.get(consumed).filter(|word| is_version(word)).cloned();
    consumed += usize::from(version.is_some());
    let has = |wanted| elements.contains(&wanted);
    if !has(Element::By) || (has(Element::ShareAlike) && has(Element::NoDerivatives)) {
        return (Some(None), consumed);
    }
    let mut name = String::from("CC BY");
    for (element, suffix) in [
        (Element::NonCommercial, "-NC"),
        (Element::ShareAlike, "-SA"),
        (Element::NoDerivatives, "-ND"),
    ] {
        if has(element) {
            name.push_str(suffix);
        }
    }
    if let Some(version) = version {
        name.push(' ');
        name.push_str(&version);
    }
    // Every Creative Commons license allows verbatim copies; NC limits them to non-commercial
    // use, which the name carries. ND forbids changed versions, not verbatim copies or quotes.
    let terms = Terms {
        share_alike: has(Element::ShareAlike),
        ..NOTICE
    };
    (Some(Some(license(&name, terms))), consumed)
}
