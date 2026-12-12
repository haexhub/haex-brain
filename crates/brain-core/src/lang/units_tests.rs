use crate::lang::{UnitTable, Vocabulary};

fn table() -> UnitTable {
    Vocabulary::builtin().unwrap().units().clone()
}

fn si(text: &str, value: f64) -> f64 {
    let table = table();
    let unit = table
        .parse(text)
        .unwrap_or_else(|| panic!("unit {text:?} should parse"));
    unit.to_si(value)
}

fn assert_close(actual: f64, expected: f64) {
    let tolerance = expected.abs() * 1e-12;
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} is not {expected}"
    );
}

#[test]
fn a_plain_unit_converts_to_the_coherent_si_unit() {
    assert_close(si("m", 3.0), 3.0);
    assert_close(si("km", 3.0), 3000.0);
    assert_close(si("cm", 150.0), 1.5);
    assert_close(si("g", 500.0), 0.5);
    assert_close(si("kg", 2.0), 2.0);
    assert_close(si("mg", 1.0), 1e-6);
    assert_close(si("h", 2.0), 7200.0);
    assert_close(si("min", 2.0), 120.0);
}

#[test]
fn prefix_and_unit_are_told_apart_from_whole_symbols() {
    let table = table();
    // `min` is the minute, not milli-inch; `cd` the candela, `h` the hour and `d` the day.
    assert_eq!(
        table.parse("min").unwrap().dimension,
        table.parse("s").unwrap().dimension
    );
    assert_eq!(
        table.parse("cd").unwrap().dimension,
        vec![0, 0, 0, 0, 0, 0, 1]
    );
    assert_close(si("ms", 1.0), 1e-3);
    assert_close(si("µs", 1.0), 1e-6);
    assert_close(si("us", 1.0), 1e-6);
    assert!(table.parse("mmin").is_none(), "min takes no prefix");
    assert!(table.parse("kin").is_none(), "in takes no prefix");
}

#[test]
fn compound_units_have_the_product_of_their_dimension_vectors() {
    let table = table();
    let acceleration = table.parse("m/s²").unwrap();
    assert_eq!(acceleration.dimension, vec![1, 0, -2, 0, 0, 0, 0]);
    assert_eq!(acceleration, table.parse("m/s^2").unwrap());
    assert_eq!(acceleration, table.parse("m s^-2").unwrap());
    assert_eq!(acceleration, table.parse("m·s⁻²").unwrap());

    let newton = table.parse("N").unwrap();
    let from_base = table.parse("kg·m/s²").unwrap();
    assert_eq!(newton.dimension, from_base.dimension);
    assert_close(from_base.to_si(1.0), newton.to_si(1.0));

    let heat = table.parse("J/(kg·K)").unwrap();
    assert_eq!(heat.dimension, vec![2, 0, -2, 0, -1, 0, 0]);
    assert_eq!(heat, table.parse("J/(kg K)").unwrap());
}

#[test]
fn exact_conversions_stay_exact() {
    assert_close(si("in", 1.0), si("mm", 25.4));
    assert_close(si("mi", 1.0), si("m", 1609.344));
    assert_close(si("lb", 1.0), si("g", 453.59237));
    assert_close(si("ft", 3.0), si("in", 36.0));
    assert_close(si("km/h", 36.0), si("m/s", 10.0));
    assert_close(si("eV", 1.0), 1.602176634e-19);
    assert_close(si("km²", 1.0), 1e6);
}

#[test]
fn temperatures_carry_an_offset_only_as_a_bare_unit() {
    assert_close(si("°C", 0.0), 273.15);
    assert_close(si("degC", 100.0), 373.15);
    assert_close(si("K", 273.15), 273.15);
    assert_close(si("°F", 32.0), 273.15);
    // In a compound a degree is a difference: the offset does not apply.
    assert_close(si("W/(m·°C)", 1.0), 1.0);
}

#[test]
fn unknown_or_malformed_units_do_not_parse() {
    let table = table();
    for text in ["", "Schritte", "steps", "m/", "/s", "(m", "m)", "m^", "kgm"] {
        assert!(table.parse(text).is_none(), "{text:?}");
    }
}

#[test]
fn dimensions_decide_whether_two_quantities_can_be_compared() {
    let table = table();
    let metre = table.parse("m").unwrap();
    let kilogram = table.parse("kg").unwrap();
    assert!(metre.same_dimension(&table.parse("ft").unwrap()));
    assert!(!metre.same_dimension(&kilogram));
}

#[test]
fn quantities_are_equal_when_their_si_values_agree_to_rounding_noise() {
    let table = table();
    let a = (9.81, table.parse("m/s²").unwrap());
    let b = (981.0, table.parse("cm/s²").unwrap());
    assert!(UnitTable::same_quantity(a.0, &a.1, b.0, &b.1));
    assert!(!UnitTable::same_quantity(9.81, &a.1, 9.8, &a.1));
    let km = table.parse("km").unwrap();
    let m = table.parse("m").unwrap();
    assert!(UnitTable::same_quantity(1.6, &km, 1600.0, &m));
    assert!(
        !UnitTable::same_quantity(1.0, &table.parse("mi").unwrap(), 1.6, &km),
        "a rounded conversion is not an exact one"
    );
    assert!(!UnitTable::same_quantity(
        1.0,
        &m,
        1.0,
        &table.parse("kg").unwrap()
    ));
}

#[test]
fn percent_and_its_words_are_dimensionless_units() {
    let table = table();
    for text in ["%", "percent", "Prozent"] {
        let unit = table.parse(text).unwrap();
        assert!(unit.dimension.iter().all(|e| *e == 0));
        assert_close(unit.to_si(4.2), 0.042);
    }
}

#[test]
fn an_exponent_that_overflows_the_dimensions_is_no_unit() {
    let table = table();
    assert!(table.parse("s/m^-2147483648").is_none());
    assert!(table.parse("N^2147483647").is_none());
    assert!(table.parse("m^2").is_some());
    assert!(table.parse("m^-2").is_some());
}

#[test]
fn a_scale_that_underflows_to_zero_is_no_unit() {
    let table = table();
    assert!(table.parse("km^-200").is_none());
    assert!(
        table.parse("km^200").is_none(),
        "a scale beyond the float range"
    );
    assert_close(si("km^-2", 1.0), 1e-6);
}

#[test]
fn deeply_nested_parentheses_are_no_unit_and_do_not_overflow_the_stack() {
    let table = table();
    let depth = 200_000;
    let text = format!("{}m{}", "(".repeat(depth), ")".repeat(depth));
    assert!(table.parse(&text).is_none());
    assert!(table.parse("J/(kg·K)").is_some());
    assert!(table.parse("((m))").is_some());
}

#[test]
fn a_non_finite_amount_is_never_the_same_quantity() {
    let table = table();
    let m = table.parse("m").unwrap();
    let km = table.parse("km").unwrap();
    assert!(!UnitTable::same_quantity(f64::INFINITY, &m, 1.5, &m));
    assert!(!UnitTable::same_quantity(
        f64::INFINITY,
        &m,
        f64::INFINITY,
        &m
    ));
    assert!(!UnitTable::same_quantity(f64::NAN, &m, f64::NAN, &m));
    assert!(!UnitTable::same_quantity(1.5, &m, 1e308, &km));
    assert!(!UnitTable::same_quantity(1e308, &km, 1e308, &km));
    assert!(UnitTable::same_quantity(1.5, &m, 0.0015, &km));
}
