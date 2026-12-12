//! Number notation of one language (data: `data/vocab/<lang>/numbers.toml`).

use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NumberFormat {
    pub decimal_separator: char,
    pub group_separators: Vec<char>,
    pub minus_signs: Vec<char>,
    pub exponent_markers: Vec<char>,
    pub times_signs: Vec<char>,
}

impl NumberFormat {
    pub(super) fn validate(&self) -> Result<(), String> {
        if self.group_separators.contains(&self.decimal_separator) {
            return Err("the decimal separator is also a group separator".into());
        }
        if self.minus_signs.contains(&self.decimal_separator) {
            return Err("the decimal separator is also a minus sign".into());
        }
        if self.minus_signs.is_empty() {
            return Err("minus_signs must not be empty".into());
        }
        if self.exponent_markers.is_empty() {
            return Err("exponent_markers must not be empty".into());
        }
        Ok(())
    }
}
