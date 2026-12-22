//! The metadata block at the top of a page text: flat keys with scalar values or lists. A
//! nested value is refused, so a property is always one row per value (data-model "PageVersionProperty").

use std::collections::BTreeSet;

use thiserror::Error;

#[cfg(test)]
#[path = "frontmatter_tests.rs"]
mod frontmatter_tests;

/// One value of one key; `position` is the place of the value in its list, 0 for a scalar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Property {
    pub key: String,
    pub value: String,
    pub position: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MetadataError {
    #[error(
        "metadata must be flat keys, scalar values or lists; the value of \"{key}\" is nested"
    )]
    Nested { key: String },
    #[error("metadata key \"{key}\" is written twice")]
    DuplicateKey { key: String },
    #[error("metadata line {line} is no \"key: value\" line (flat keys, scalar values or lists)")]
    NotAKey { line: usize },
    #[error("metadata list for key \"{key}\" is malformed")]
    MalformedList { key: String },
    #[error("the metadata block starts with --- and never ends")]
    Unterminated,
}

/// The properties of the lines between the two `---` lines of a metadata block.
pub fn parse(block: &str) -> Result<Vec<Property>, MetadataError> {
    let mut properties = Vec::new();
    let mut keys = BTreeSet::new();
    let mut lines = block.lines().enumerate().peekable();
    while let Some((index, line)) = lines.next() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let (key, rest) = match line.split_once(':') {
            Some((key, rest)) if !line.starts_with([' ', '\t', '-']) && !key.trim().is_empty() => {
                (key.trim().to_owned(), rest.trim())
            }
            _ => return Err(MetadataError::NotAKey { line: index + 1 }),
        };
        if !keys.insert(key.clone()) {
            return Err(MetadataError::DuplicateKey { key });
        }
        let values = if rest.is_empty() {
            dash_list(&key, &mut lines)?
        } else if let Some(inner) = rest.strip_prefix('[') {
            inline_list(&key, inner)?
        } else if rest.starts_with('{') {
            return Err(MetadataError::Nested { key });
        } else {
            vec![unquote(rest)]
        };
        for (position, value) in values.into_iter().enumerate() {
            properties.push(Property {
                key: key.clone(),
                value,
                position,
            });
        }
    }
    Ok(properties)
}

/// The `- item` lines that follow a key without a value; an indented `sub: x` line is a nested
/// mapping. A key with neither has one empty value.
fn dash_list<'a>(
    key: &str,
    lines: &mut std::iter::Peekable<impl Iterator<Item = (usize, &'a str)>>,
) -> Result<Vec<String>, MetadataError> {
    let mut values = Vec::new();
    let mut list_indent = None;
    while let Some((_, line)) = lines.peek() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            lines.next();
            continue;
        }
        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or(trimmed.strip_prefix('-').filter(|r| r.is_empty()))
        {
            let indent = line.len() - line.trim_start().len();
            if list_indent.is_some_and(|first| indent > first)
                || looks_like_mapping(item)
                || item.trim_start().starts_with(['[', '{', '-'])
            {
                return Err(MetadataError::Nested { key: key.into() });
            }
            list_indent.get_or_insert(indent);
            values.push(unquote(item.trim()));
            lines.next();
        } else if line.starts_with([' ', '\t']) {
            return Err(MetadataError::Nested { key: key.into() });
        } else {
            break;
        }
    }
    if values.is_empty() {
        values.push(String::new());
    }
    Ok(values)
}

fn inline_list(key: &str, inner: &str) -> Result<Vec<String>, MetadataError> {
    let nested = || MetadataError::Nested { key: key.into() };
    let malformed = || MetadataError::MalformedList { key: key.into() };
    let Some(inner) = inner.trim_end().strip_suffix(']') else {
        return Err(malformed());
    };
    if inner.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut values = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut quoted = false;
    for c in inner.chars() {
        match (c, quote) {
            ('"' | '\'', None) if current.trim().is_empty() => {
                quote = Some(c);
                quoted = true;
                current.clear();
            }
            (c, Some(q)) if c == q => quote = None,
            (',', None) => {
                values.push(if quoted {
                    std::mem::take(&mut current)
                } else {
                    std::mem::take(&mut current).trim().to_owned()
                });
                quoted = false;
            }
            ('[' | ']' | '{' | '}', None) => return Err(nested()),
            (c, _) => current.push(c),
        }
    }
    if quote.is_some() {
        return Err(malformed());
    }
    values.push(if quoted {
        current
    } else {
        current.trim().to_owned()
    });
    Ok(values)
}

fn looks_like_mapping(item: &str) -> bool {
    let item = item.trim();
    !item.starts_with(['"', '\'']) && item.contains(": ")
        || item.ends_with(':')
        || item.starts_with('{')
}

fn unquote(value: &str) -> String {
    let value = value.trim();
    for quote in ['"', '\''] {
        if let Some(inner) = value
            .strip_prefix(quote)
            .and_then(|v| v.strip_suffix(quote))
        {
            return inner.to_owned();
        }
    }
    value.to_owned()
}
