use super::{spell_out, spell_out_pages};
use lopdf::content::Operation;
use lopdf::{dictionary, Document, Object, Stream};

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

#[test]
fn contents_shared_by_pages_are_rewritten_once() {
    let mut doc = Document::with_version("1.5");
    let shared = doc.add_object(Stream::new(dictionary! {}, b"(Eins) '".to_vec()));
    let own = doc.add_object(Stream::new(dictionary! {}, b"(Zwei) Tj".to_vec()));
    let mut page = |contents: Vec<Object>| {
        doc.add_object(dictionary! { "Type" => "Page", "Contents" => contents })
    };
    let pages = [
        page(vec![shared.into()]),
        page(vec![shared.into()]),
        page(vec![shared.into(), own.into()]),
        page(vec![own.into()]),
    ];
    let before = doc.objects.len();

    spell_out_pages(&mut doc, &pages).unwrap();

    assert_eq!(
        doc.objects.len(),
        before + 2,
        "one stream for each contents"
    );
    let contents = pages.map(|page| doc.get_page_contents(page));
    assert_eq!(contents[0], contents[1]);
    assert_ne!(contents[0], contents[2]);
    assert_eq!(contents[3], [own]);
    let text = |page| String::from_utf8(doc.get_page_content(page).unwrap()).unwrap();
    assert!(!text(pages[2]).contains('\''));
    assert!(text(pages[2]).contains("Zwei"));
}
