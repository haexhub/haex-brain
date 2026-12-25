//! Units, dimension vectors and conversion factors (data: `data/vocab/units.toml`), independent
//! of language. `si = value * factor + offset`.

use std::collections::BTreeSet;

use serde::Deserialize;

use super::numbers::superscript;

#[cfg(test)]
#[path = "units_tests.rs"]
mod units_tests;

/// Two quantities of one dimension are the same when their coherent SI values differ by no more
/// than this fraction: it absorbs binary rounding noise (an exact conversion stays exact) and
/// nothing else, so a rounded conversion is a different quantity.
const SAME_QUANTITY_TOLERANCE: f64 = 1e-9;
const MAX_UNIT_NESTING: usize = 32;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prefix {
    pub symbols: Vec<String>,
    pub factor: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnitDef {
    pub symbol: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Exponents of the base dimensions of [`UnitTable::dimensions`], in that order.
    pub dimension: Vec<i32>,
    pub factor: f64,
    #[serde(default)]
    pub offset: f64,
    #[serde(default)]
    pub prefixable: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnitTable {
    pub dimensions: Vec<String>,
    #[serde(rename = "prefix", default)]
    pub prefixes: Vec<Prefix>,
    #[serde(rename = "unit")]
    pub units: Vec<UnitDef>,
}

impl UnitTable {
    /// The unit with this symbol or alias, without any prefix.
    pub fn find(&self, symbol: &str) -> Option<&UnitDef> {
        self.units
            .iter()
            .find(|unit| unit.symbol == symbol || unit.aliases.iter().any(|a| a == symbol))
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        if self.dimensions.is_empty() {
            return Err("dimensions must not be empty".into());
        }
        let mut seen = BTreeSet::new();
        for prefix in &self.prefixes {
            if !(prefix.factor > 0.0 && prefix.factor.is_finite()) {
                return Err(format!(
                    "prefix {:?} needs a positive factor",
                    prefix.symbols
                ));
            }
            for symbol in &prefix.symbols {
                if symbol.is_empty() || !seen.insert(("prefix", symbol.as_str())) {
                    return Err(format!(
                        "prefix symbol {symbol:?} is empty or appears twice"
                    ));
                }
            }
        }
        for unit in &self.units {
            if unit.dimension.len() != self.dimensions.len() {
                return Err(format!(
                    "unit {:?} has {} dimension exponents, expected {}",
                    unit.symbol,
                    unit.dimension.len(),
                    self.dimensions.len()
                ));
            }
            if !(unit.factor > 0.0 && unit.factor.is_finite()) || !unit.offset.is_finite() {
                return Err(format!(
                    "unit {:?} needs a positive finite factor",
                    unit.symbol
                ));
            }
            for symbol in std::iter::once(&unit.symbol).chain(&unit.aliases) {
                if symbol.is_empty() || !seen.insert(("unit", symbol.as_str())) {
                    return Err(format!("unit symbol {symbol:?} is empty or appears twice"));
                }
            }
        }
        Ok(())
    }
}

/// A unit expression resolved against the table: its dimension vector and how to reach the
/// coherent SI unit (`si = value * factor + offset`).
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedUnit {
    pub dimension: Vec<i32>,
    pub factor: f64,
    /// Non-zero only for a bare unit such as `°C`; in a compound a degree is a difference.
    pub offset: f64,
}

impl ParsedUnit {
    pub fn to_si(&self, value: f64) -> f64 {
        value * self.factor + self.offset
    }

    pub fn same_dimension(&self, other: &Self) -> bool {
        self.dimension == other.dimension
    }

    fn dimensionless(dimensions: usize) -> Self {
        Self {
            dimension: vec![0; dimensions],
            factor: 1.0,
            offset: 0.0,
        }
    }

    fn times(&self, other: &Self, power: i32) -> Option<Self> {
        let dimension = self
            .dimension
            .iter()
            .zip(&other.dimension)
            .map(|(a, b)| b.checked_mul(power).and_then(|v| a.checked_add(v)))
            .collect::<Option<Vec<_>>>()?;
        let factor = self.factor * other.factor.powi(power);
        (factor.is_finite() && factor > 0.0).then_some(Self {
            dimension,
            factor,
            offset: 0.0,
        })
    }
}

impl UnitTable {
    /// Reads a unit expression such as `km`, `m/s²`, `kg·m/s^2` or `J/(kg K)`. `None` when any
    /// part is not in the table; a symbol is a table symbol or alias, or a prefix and a prefixable
    /// one.
    pub fn parse(&self, text: &str) -> Option<ParsedUnit> {
        let chars: Vec<char> = text.trim().chars().collect();
        let mut parser = UnitParser {
            table: self,
            chars: &chars,
            pos: 0,
            depth: 0,
        };
        let unit = parser.expression()?;
        (parser.pos == chars.len()).then_some(unit)
    }

    /// Whether two quantities are the same amount of the same dimension (see
    /// [`SAME_QUANTITY_TOLERANCE`]).
    pub fn same_quantity(a: f64, a_unit: &ParsedUnit, b: f64, b_unit: &ParsedUnit) -> bool {
        if !a_unit.same_dimension(b_unit) {
            return false;
        }
        let (a, b) = (a_unit.to_si(a), b_unit.to_si(b));
        Self::same_si_amount(a, b)
    }

    /// [`Self::same_quantity`] for two amounts already in the same coherent SI unit.
    pub fn same_si_amount(a: f64, b: f64) -> bool {
        a.is_finite()
            && b.is_finite()
            && (a - b).abs() <= SAME_QUANTITY_TOLERANCE * a.abs().max(b.abs())
    }

    /// The unit a symbol names, with or without a prefix. `None` when unknown or ambiguous.
    fn resolve_symbol(&self, symbol: &str) -> Option<ParsedUnit> {
        let build = |unit: &UnitDef, prefix: f64| {
            let factor = unit.factor * prefix;
            (factor.is_finite() && factor > 0.0).then(|| ParsedUnit {
                dimension: unit.dimension.clone(),
                factor,
                offset: if prefix == 1.0 { unit.offset } else { 0.0 },
            })
        };
        if let Some(unit) = self.find(symbol) {
            return build(unit, 1.0);
        }
        let mut found: Vec<ParsedUnit> = Vec::new();
        for prefix in &self.prefixes {
            for prefix_symbol in &prefix.symbols {
                let Some(rest) = symbol.strip_prefix(prefix_symbol.as_str()) else {
                    continue;
                };
                if let Some(unit) = self.find(rest).filter(|unit| unit.prefixable) {
                    if let Some(parsed) = build(unit, prefix.factor) {
                        found.push(parsed);
                    }
                }
            }
        }
        let first = found.first()?.clone();
        found.iter().all(|other| *other == first).then_some(first)
    }
}

struct UnitParser<'a> {
    table: &'a UnitTable,
    chars: &'a [char],
    pos: usize,
    depth: usize,
}

impl UnitParser<'_> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn skip_spaces(&mut self) -> bool {
        let start = self.pos;
        while self.peek().is_some_and(char::is_whitespace) {
            self.pos += 1;
        }
        self.pos > start
    }

    /// `atom (('/' | '·' | '*' | space) atom)*`, left to right.
    fn expression(&mut self) -> Option<ParsedUnit> {
        let mut result = ParsedUnit::dimensionless(self.table.dimensions.len());
        let mut power: i32 = 1;
        let mut count = 0;
        loop {
            let (atom, exponent) = self.atom()?;
            result = result.times(&atom, power.checked_mul(exponent)?)?;
            count += 1;
            if count == 1 && power == 1 && exponent == 1 && self.at_end_of_expression() {
                return Some(ParsedUnit {
                    offset: atom.offset,
                    ..result
                });
            }
            let spaced = self.skip_spaces();
            match self.peek() {
                Some('/') => {
                    self.pos += 1;
                    self.skip_spaces();
                    power = -1;
                }
                Some('·' | '⋅' | '*') => {
                    self.pos += 1;
                    self.skip_spaces();
                    power = 1;
                }
                Some(c) if spaced && c != ')' => power = 1,
                _ => return Some(result),
            }
        }
    }

    fn at_end_of_expression(&self) -> bool {
        self.pos == self.chars.len()
    }

    /// A symbol or a parenthesised expression, with its exponent.
    fn atom(&mut self) -> Option<(ParsedUnit, i32)> {
        let unit = if self.peek() == Some('(') {
            self.depth += 1;
            if self.depth > MAX_UNIT_NESTING {
                return None;
            }
            self.pos += 1;
            let inner = self.expression()?;
            self.skip_spaces();
            if self.peek() != Some(')') {
                return None;
            }
            self.pos += 1;
            self.depth -= 1;
            inner
        } else {
            let start = self.pos;
            while self
                .peek()
                .is_some_and(|c| c.is_alphabetic() || matches!(c, '°' | '%' | 'µ' | 'μ'))
            {
                self.pos += 1;
            }
            if self.pos == start {
                return None;
            }
            let symbol: String = self.chars[start..self.pos].iter().collect();
            self.table.resolve_symbol(&symbol)?
        };
        Some((unit, self.exponent()?))
    }

    /// `^2`, `^-1`, `²` or `⁻¹` after an atom; 1 when there is none, `None` when malformed.
    fn exponent(&mut self) -> Option<i32> {
        if self.peek() == Some('^') {
            self.pos += 1;
            let mut text = String::new();
            if matches!(self.peek(), Some('-' | '+' | '−')) {
                if self.peek() != Some('+') {
                    text.push('-');
                }
                self.pos += 1;
            }
            while let Some(c) = self.peek().filter(char::is_ascii_digit) {
                text.push(c);
                self.pos += 1;
            }
            return text.parse().ok();
        }
        let mut text = String::new();
        while let Some(c) = self.peek().and_then(superscript) {
            text.push(c);
            self.pos += 1;
        }
        if text.is_empty() {
            Some(1)
        } else {
            text.parse().ok()
        }
    }
}
