//! Units, dimension vectors and conversion factors (data: `data/vocab/units.toml`), independent
//! of language. `si = value * factor + offset`.

use std::collections::BTreeSet;

use serde::Deserialize;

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
