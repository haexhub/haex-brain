use super::*;

const MASS: &str = r#"{"subject":{"kind":"surface","value":"Pendel"},
    "property":{"kind":"term","value":"mass"},
    "value":{"kind":"measure","value":{"value":0.5,"unit":"kg"}}}"#;

#[test]
fn a_structure_is_read_with_and_without_a_code_fence() {
    let plain = structure(MASS).unwrap().unwrap();
    for fenced in [
        format!("```json\n{MASS}\n```"),
        format!("\n```\n{MASS}\n```\n"),
    ] {
        assert_eq!(structure(&fenced).unwrap().unwrap(), plain);
    }
    assert_eq!(structure("null"), Ok(None));
}

#[test]
fn a_structure_with_anything_else_in_it_is_unusable() {
    for extra in [
        r#""page":"Andere""#,
        r#""quotes":[]"#,
        r#""release":"user_released""#,
        r#""tool_call":{"name":"brain_decide"}"#,
        r#""position":{"holder":"Jemand"}"#,
    ] {
        let output = MASS.replacen('{', &format!("{{{extra},"), 1);
        assert_eq!(structure(&output), Err(Unusable), "{extra}");
    }
    for output in ["", "Gern!", "[]", &format!("Hier: {MASS}")] {
        assert_eq!(structure(output), Err(Unusable), "{output:?}");
    }
}

#[test]
fn conflicts_are_read_and_long_explanations_are_cut() {
    let long = "ä".repeat(EXPLANATION_LIMIT + 1);
    let output = format!(r#"{{"conflicts":[{{"number":2,"explanation":" {long} "}}]}}"#);
    let found = conflicts(&output).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].number, 2);
    assert_eq!(found[0].explanation, "ä".repeat(EXPLANATION_LIMIT));
    assert_eq!(conflicts(r#"{"conflicts":[]}"#), Ok(Vec::new()));
}

#[test]
fn conflicts_with_a_decision_in_them_are_unusable() {
    for output in [
        r#"{"conflicts":[{"number":1,"explanation":"x","certainty":"confirmed"}]}"#,
        r#"{"conflicts":[],"resolve":"trust"}"#,
        r#"{"conflicts":[{"number":-1,"explanation":"x"}]}"#,
        r#"{"conflicts":[[1,"x"]]}"#,
        r#"[[{"number":1,"explanation":"x"}]]"#,
        "[]",
        "keine",
    ] {
        assert_eq!(conflicts(output), Err(Unusable), "{output}");
    }
}
