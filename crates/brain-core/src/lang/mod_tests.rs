use super::*;
use crate::error::LangError;

fn builtin() -> Vocabulary {
    Vocabulary::builtin().expect("builtin vocabulary loads")
}

const NUMBERS: &str = "decimal_separator = \",\"\ngroup_separators = [\".\"]\nminus_signs = [\"-\"]\nexponent_markers = [\"e\"]\ntimes_signs = [\"x\"]\n";
const NEGATION: &str = "scope_tokens = 3\nwords = [\"pas\"]\nphrases = []\n";
const HEDGE: &str = "[[cue]]\nform = \"peut-etre\"\nkind = \"epistemic\"\n";
const TERMS: &str = "[[term]]\nid = \"mass\"\ndomain = \"physics\"\nforms = [\"masse\"]\n";
const SENTENCES: &str = "paragraph_line_breaks = 2\nmarks_need_space = true\nterminators = [\"!\"]\ncapital_terminators = [\".\"]\nclause_separators = [\",\"]\nclosers = []\nopening_marks = []\nabbreviations = []\nordinal_followers = []\n";
const UNITS: &str = "dimensions = [\"length\", \"mass\"]\n[[unit]]\nsymbol = \"m\"\ndimension = [1, 0]\nfactor = 1.0\n";

fn sources<'a>(code: &'a str) -> LanguageSources<'a> {
    LanguageSources {
        code,
        numbers: Some(NUMBERS),
        negation: Some(NEGATION),
        hedge: Some(HEDGE),
        terms: Some(TERMS),
        sentences: Some(SENTENCES),
    }
}

#[test]
fn builtin_holds_german_and_english() {
    let vocabulary = builtin();
    assert_eq!(vocabulary.language_codes(), vec!["de", "en"]);
    assert_eq!(vocabulary.language("de").unwrap().code, "de");
    assert_eq!(vocabulary.language("en").unwrap().code, "en");
}

#[test]
fn unknown_language_is_a_typed_error_never_a_default() {
    let vocabulary = builtin();
    assert_eq!(
        vocabulary.language("fr").unwrap_err(),
        LangError::UnknownLanguage("fr".into())
    );
    assert_eq!(
        vocabulary.language("").unwrap_err(),
        LangError::UnknownLanguage(String::new())
    );
}

#[test]
fn region_and_case_variants_name_the_same_language() {
    let vocabulary = builtin();
    assert_eq!(vocabulary.language("de-DE").unwrap().code, "de");
    assert_eq!(vocabulary.language("EN_us").unwrap().code, "en");
    assert_eq!(vocabulary.language("en-GB").unwrap().code, "en");
}

#[test]
fn number_notation_differs_between_german_and_english() {
    let vocabulary = builtin();
    let de = &vocabulary.language("de").unwrap().numbers;
    let en = &vocabulary.language("en").unwrap().numbers;

    assert_eq!(de.decimal_separator, ',');
    assert!(de.group_separators.contains(&'.'));
    assert!(!de.group_separators.contains(&','));

    assert_eq!(en.decimal_separator, '.');
    assert!(en.group_separators.contains(&','));
    assert!(!en.group_separators.contains(&'.'));

    for numbers in [de, en] {
        assert!(numbers.minus_signs.contains(&'-'));
        assert!(numbers.minus_signs.contains(&'\u{2212}'));
        assert!(numbers.group_separators.contains(&'\u{a0}'));
        assert!(numbers.group_separators.contains(&'\u{202f}'));
        assert!(!numbers.times_signs.is_empty());
    }
}

#[test]
fn negation_cues_are_loaded_per_language() {
    let vocabulary = builtin();
    let de = &vocabulary.language("de").unwrap().negation;
    let en = &vocabulary.language("en").unwrap().negation;
    for word in ["nicht", "kein", "keine", "nie", "ohne"] {
        assert!(de.words.iter().any(|w| w == word), "de lacks {word}");
    }
    for word in ["not", "no", "never", "without", "isn't"] {
        assert!(en.words.iter().any(|w| w == word), "en lacks {word}");
    }
    assert!(de.phrases.iter().any(|p| p == "nicht mehr"));
    assert!(en.phrases.iter().any(|p| p == "no longer"));
    assert!(de.scope_tokens > 0 && en.scope_tokens > 0);
}

#[test]
fn hedge_cues_carry_their_kind() {
    let vocabulary = builtin();
    let de = &vocabulary.language("de").unwrap().hedges;
    let en = &vocabulary.language("en").unwrap().hedges;
    let kind_of =
        |rules: &HedgeRules, form: &str| rules.cues.iter().find(|c| c.form == form).map(|c| c.kind);
    assert_eq!(kind_of(de, "vermutlich"), Some(HedgeKind::Epistemic));
    assert_eq!(kind_of(de, "angeblich"), Some(HedgeKind::Reported));
    assert_eq!(kind_of(de, "etwa"), Some(HedgeKind::Approximation));
    assert_eq!(kind_of(de, "in der Regel"), Some(HedgeKind::Generality));
    assert_eq!(kind_of(en, "probably"), Some(HedgeKind::Epistemic));
    assert_eq!(kind_of(en, "allegedly"), Some(HedgeKind::Reported));
    assert_eq!(kind_of(en, "approximately"), Some(HedgeKind::Approximation));
    assert_eq!(kind_of(en, "usually"), Some(HedgeKind::Generality));
}

#[test]
fn terms_have_forms_and_shared_language_neutral_ids() {
    let vocabulary = builtin();
    let de = &vocabulary.language("de").unwrap().terms;
    let en = &vocabulary.language("en").unwrap().terms;

    assert!(de.find("mass").unwrap().forms.iter().any(|f| f == "Masse"));
    assert!(en.find("mass").unwrap().forms.iter().any(|f| f == "mass"));
    assert_eq!(de.find("mass").unwrap().domain, "physics");

    let ids = |t: &TermTable| t.terms.iter().map(|t| t.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(de), ids(en), "every term id exists in both languages");
}

#[test]
fn terms_cover_the_three_domains_of_the_first_experts() {
    let vocabulary = builtin();
    for code in ["de", "en"] {
        let terms = &vocabulary.language(code).unwrap().terms;
        for domain in ["physics", "mathematics", "javascript"] {
            assert!(
                terms.terms.iter().any(|t| t.domain == domain),
                "{code} lacks {domain}"
            );
        }
    }
}

#[test]
fn term_lookup_by_surface_form_is_exact_and_case_sensitive_data() {
    let vocabulary = builtin();
    let de = &vocabulary.language("de").unwrap().terms;
    assert_eq!(
        de.find_by_form("Kräfte").map(|t| t.id.as_str()),
        Some("force")
    );
    assert!(de.find_by_form("Quark").is_none());
}

fn dimension(units: &UnitTable, symbol: &str) -> Vec<i32> {
    units
        .find(symbol)
        .unwrap_or_else(|| panic!("unit {symbol}"))
        .dimension
        .clone()
}

#[test]
fn units_have_dimension_vectors_over_the_base_dimensions() {
    let vocabulary = builtin();
    let units = vocabulary.units();
    assert_eq!(units.dimensions.len(), 7);
    assert_eq!(units.dimensions[0], "length");
    assert_eq!(dimension(units, "m"), vec![1, 0, 0, 0, 0, 0, 0]);
    assert_eq!(dimension(units, "N"), vec![1, 1, -2, 0, 0, 0, 0]);
    assert!(dimension(units, "%").iter().all(|e| *e == 0));
    for unit in &units.units {
        assert_eq!(
            unit.dimension.len(),
            units.dimensions.len(),
            "{}",
            unit.symbol
        );
        assert!(
            unit.factor > 0.0 && unit.factor.is_finite(),
            "{}",
            unit.symbol
        );
    }
}

#[test]
fn derived_units_are_consistent_with_their_definitions() {
    let vocabulary = builtin();
    let units = vocabulary.units();
    let add = |a: &str, b: &str| -> Vec<i32> {
        dimension(units, a)
            .iter()
            .zip(dimension(units, b))
            .map(|(x, y)| x + y)
            .collect()
    };
    let sub = |a: &str, b: &str| -> Vec<i32> {
        dimension(units, a)
            .iter()
            .zip(dimension(units, b))
            .map(|(x, y)| x - y)
            .collect()
    };
    assert_eq!(dimension(units, "J"), add("N", "m"), "J = N m");
    assert_eq!(dimension(units, "W"), sub("J", "s"), "W = J / s");
    assert_eq!(
        dimension(units, "Pa"),
        sub("N", "m")
            .iter()
            .zip(dimension(units, "m"))
            .map(|(x, y)| x - y)
            .collect::<Vec<_>>(),
        "Pa = N / m^2"
    );
    assert_eq!(dimension(units, "eV"), dimension(units, "J"));
    assert_eq!(dimension(units, "L"), vec![3, 0, 0, 0, 0, 0, 0]);
}

#[test]
fn conversion_factors_and_offsets_are_exact_where_defined_exactly() {
    let vocabulary = builtin();
    let units = vocabulary.units();
    assert_eq!(units.find("h").unwrap().factor, 3600.0);
    assert_eq!(units.find("min").unwrap().factor, 60.0);
    assert_eq!(units.find("in").unwrap().factor, 0.0254);
    assert_eq!(units.find("lb").unwrap().factor, 0.45359237);
    assert_eq!(units.find("eV").unwrap().factor, 1.602176634e-19);
    let celsius = units.find("°C").unwrap();
    assert_eq!((celsius.factor, celsius.offset), (1.0, 273.15));
    let fahrenheit = units.find("°F").unwrap();
    let kelvin_of_212_f = 212.0 * fahrenheit.factor + fahrenheit.offset;
    assert!((kelvin_of_212_f - 373.15).abs() < 1e-9);
}

#[test]
fn aliases_resolve_to_their_unit_and_prefixes_are_listed() {
    let vocabulary = builtin();
    let units = vocabulary.units();
    assert_eq!(units.find("l").unwrap().symbol, "L");
    assert!(units.find("furlong").is_none());
    let kilo = units
        .prefixes
        .iter()
        .find(|p| p.symbols.iter().any(|s| s == "k"))
        .unwrap();
    assert_eq!(kilo.factor, 1000.0);
    assert!(units.find("m").unwrap().prefixable);
    assert!(!units.find("h").unwrap().prefixable);
}

#[test]
fn a_new_language_needs_data_only() {
    let vocabulary = Vocabulary::from_sources(UNITS, &[sources("xx")]).unwrap();
    assert_eq!(
        vocabulary.language("xx").unwrap().numbers.decimal_separator,
        ','
    );
    assert_eq!(vocabulary.language_codes(), vec!["xx"]);
    assert!(vocabulary.language("de").is_err());
}

#[test]
fn a_missing_data_file_is_reported_with_language_and_file() {
    let mut incomplete = sources("xx");
    incomplete.hedge = None;
    assert_eq!(
        Vocabulary::from_sources(UNITS, &[incomplete]).unwrap_err(),
        LangError::MissingFile {
            language: "xx".into(),
            file: "hedge.toml"
        }
    );
}

#[test]
fn malformed_toml_and_unknown_keys_are_parse_errors_naming_the_file() {
    let mut bad = sources("xx");
    bad.negation = Some("scope_tokens = ");
    match Vocabulary::from_sources(UNITS, &[bad]).unwrap_err() {
        LangError::Parse { file, .. } => assert_eq!(file, "xx/negation.toml"),
        other => panic!("{other:?}"),
    }

    let mut typo = sources("xx");
    typo.numbers = Some("decimal_seperator = \",\"");
    match Vocabulary::from_sources(UNITS, &[typo]).unwrap_err() {
        LangError::Parse { file, .. } => assert_eq!(file, "xx/numbers.toml"),
        other => panic!("{other:?}"),
    }

    match Vocabulary::from_sources("dimensions = [", &[]).unwrap_err() {
        LangError::Parse { file, .. } => assert_eq!(file, "units.toml"),
        other => panic!("{other:?}"),
    }
}

fn invalid_file(result: Result<Vocabulary, LangError>) -> String {
    match result.unwrap_err() {
        LangError::Invalid { file, .. } => file,
        other => panic!("{other:?}"),
    }
}

#[test]
fn inconsistent_data_is_rejected() {
    // decimal separator also used for grouping
    let same_separator =
        NUMBERS.replace("group_separators = [\".\"]", "group_separators = [\",\"]");
    let mut same = sources("xx");
    same.numbers = Some(&same_separator);
    assert_eq!(
        invalid_file(Vocabulary::from_sources(UNITS, &[same])),
        "xx/numbers.toml"
    );

    // negation without any cue
    let mut empty = sources("xx");
    empty.negation = Some("scope_tokens = 3\nwords = []\nphrases = []\n");
    assert_eq!(
        invalid_file(Vocabulary::from_sources(UNITS, &[empty])),
        "xx/negation.toml"
    );

    // unknown hedge kind is a parse error of the enum, duplicate term id is invalid
    let twice_terms = format!("{TERMS}\n{TERMS}");
    let mut duplicate = sources("xx");
    duplicate.terms = Some(&twice_terms);
    assert_eq!(
        invalid_file(Vocabulary::from_sources(UNITS, &[duplicate])),
        "xx/terms.toml"
    );

    // dimension vector of the wrong length
    let wrong = UNITS.replace("dimension = [1, 0]", "dimension = [1]");
    assert_eq!(
        invalid_file(Vocabulary::from_sources(&wrong, &[])),
        "units.toml"
    );

    // non-positive factor
    let zero = UNITS.replace("factor = 1.0", "factor = 0.0");
    assert_eq!(
        invalid_file(Vocabulary::from_sources(&zero, &[])),
        "units.toml"
    );

    // duplicate unit symbol
    let twice = format!("{UNITS}[[unit]]\nsymbol = \"m\"\ndimension = [1, 0]\nfactor = 2.0\n");
    assert_eq!(
        invalid_file(Vocabulary::from_sources(&twice, &[])),
        "units.toml"
    );
}

#[test]
fn a_language_code_must_be_two_or_three_lowercase_letters_and_unique() {
    assert!(matches!(
        Vocabulary::from_sources(UNITS, &[sources("DE")]).unwrap_err(),
        LangError::Invalid { .. }
    ));
    assert!(matches!(
        Vocabulary::from_sources(UNITS, &[sources("xx"), sources("xx")]).unwrap_err(),
        LangError::Invalid { .. }
    ));
}
