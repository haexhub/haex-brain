use super::spell_out;
use lopdf::content::Operation;
use lopdf::{dictionary, Object, Stream};

#[test]
fn text_after_an_inline_image_survives_the_text_only_rewrite() {
    let operations = vec![
        Operation::new("Tj", vec![Object::string_literal("Before")]),
        Operation::new("'", vec![Object::string_literal("Trigger")]),
        Operation::new(
            "BI",
            vec![Object::Stream(Stream::new(dictionary! {}, vec![0x7f]))],
        ),
        Operation::new("Tj", vec![Object::string_literal("After")]),
    ];

    let rewritten = spell_out(operations);
    assert!(rewritten
        .iter()
        .any(|op| { op.operator == "Tj" && op.operands == [Object::string_literal("After")] }));
    assert!(!rewritten.iter().any(|op| op.operator == "BI"));
}
