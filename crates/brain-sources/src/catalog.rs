//! The shipped catalog of suggested sources (FR-114, `data/sources/catalog.toml`). It permits
//! nothing: the host adds a suggestion's address to the settings when the user asks for it.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::pattern::AddressPattern;

#[cfg(test)]
#[path = "catalog_tests.rs"]
mod catalog_tests;

const CATALOG: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../data/sources/catalog.toml"
));

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    #[serde(rename(deserialize = "topic"))]
    pub topics: Vec<Topic>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Topic {
    pub id: String,
    pub name_de: String,
    pub name_en: String,
    #[serde(rename(deserialize = "source"))]
    pub sources: Vec<Suggestion>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suggestion {
    pub name: String,
    /// An address pattern (FR-113).
    pub address: String,
    pub language: String,
    /// A kind of the credibility rules.
    pub publisher_kind: String,
    /// Stated only where `license_url` proves it (FR-077).
    pub license: Option<String>,
    pub license_url: Option<String>,
}

impl Catalog {
    pub fn builtin() -> &'static Self {
        static BUILTIN: LazyLock<Catalog> = LazyLock::new(|| {
            // The file is compiled in, and a test reads it.
            toml::from_str(CATALOG).expect("the shipped source catalog is valid")
        });
        &BUILTIN
    }

    /// The kind of publisher of `locator`, when a suggestion covers it.
    pub fn publisher_kind(&self, locator: &str) -> Option<&str> {
        self.topics
            .iter()
            .flat_map(|topic| &topic.sources)
            .find(|suggestion| {
                AddressPattern::parse(&suggestion.address)
                    .is_ok_and(|pattern| pattern.matches(locator))
            })
            .map(|suggestion| suggestion.publisher_kind.as_str())
    }
}
