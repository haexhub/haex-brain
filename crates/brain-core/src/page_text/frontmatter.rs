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
    let mut rest = inner.trim_start();
    while !rest.is_empty() {
        let (value, after) = match rest.chars().next() {
            Some(quote @ ('"' | '\'')) => {
                let (value, after) = quoted_item(&rest[1..], quote).ok_or_else(malformed)?;
                let after = after.trim_start();
                if !after.is_empty() && !after.starts_with(',') {
                    return Err(malformed());
                }
                (value, after)
            }
            _ => {
                let (item, after) = rest.split_at(rest.find(',').unwrap_or(rest.len()));
                if item.contains(['[', ']', '{', '}']) {
                    return Err(nested());
                }
                (item.trim().to_owned(), after)
            }
        };
        values.push(value);
        // A comma after the last item adds none.
        rest = after.strip_prefix(',').unwrap_or(after).trim_start();
    }
    Ok(values)
}

/// The item up to its closing `quote`, and what follows that. Two single quotes inside a
/// single-quoted item are one, as in YAML.
fn quoted_item(text: &str, quote: char) -> Option<(String, &str)> {
    let mut value = String::new();
    let mut rest = text;
    loop {
        let (part, after) = rest.split_once(quote)?;
        value.push_str(part);
        match after.strip_prefix('\'') {
            Some(after) if quote == '\'' => {
                value.push(quote);
                rest = after;
            }
            _ => return Some((value, after)),
        }
    }
}

fn looks_like_mapping(item: &str) -> bool {
    let item = item.trim();
    !item.starts_with(['"', '\'']) && item.contains(": ")
        || item.ends_with(':')
        || item.starts_with('{')
}

fn unquote(value: &str) -> String {
    let value = value.trim();
    let between = |quote: char| value.strip_prefix(quote)?.strip_suffix(quote);
    match (between('"'), between('\'')) {
        (Some(inner), _) => inner.to_owned(),
        (_, Some(inner)) => inner.replace("''", "'"),
        _ => value.to_owned(),
    }
}
