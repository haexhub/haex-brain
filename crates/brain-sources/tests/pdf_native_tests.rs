//! The native PDF adapter over tiny PDFs the tests build with `lopdf` and over a committed
//! fixture whose expected text the vault's extraction is checked against as well (FR-052, T063n).

mod common;

use brain_core::error::PortError;
use brain_core::ports::PdfTextPort;
use brain_sources::archive::SourcesError;
use brain_sources::pdf_port::{
    archive_pdf, extract_pdf_text, NativePdfText, NATIVE_EXTRACTOR_VERSION,
};
use common::{fetched, new_version, source, World};
use lopdf::content::{Content, Operation};
use lopdf::encryption::{EncryptionState, EncryptionVersion, Permissions};
use lopdf::{dictionary, Document, Object, Stream};

/// A one-page PDF that shows `lines` in a standard font; no lines gives an empty page.
fn pdf(lines: &[&str]) -> Vec<u8> {
    pdf_in_font("F1", lines)
}

/// As [`pdf`], with the text set in the font resource `font` (only `F1` exists).
fn pdf_in_font(font: &str, lines: &[&str]) -> Vec<u8> {
    save(document(font, &[lines]))
}

/// A document with one page per entry of `pages`, each showing its lines.
fn document(font: &str, pages: &[&[&str]]) -> Document {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });
    let resources_id = doc.add_object(dictionary! {
        "Font" => dictionary! { "F1" => font_id },
    });
    let mut kids = Vec::new();
    for lines in pages {
        let mut operations = Vec::new();
        for (index, line) in lines.iter().enumerate() {
            let y = 700 - 20 * i64::try_from(index).unwrap();
            operations.extend([
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec![font.into(), 12.into()]),
                Operation::new("Td", vec![72.into(), y.into()]),
                Operation::new("Tj", vec![Object::string_literal(*line)]),
                Operation::new("ET", vec![]),
            ]);
        }
        let content = Content { operations };
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
        });
        kids.push(Object::from(page_id));
    }
    let count = i64::try_from(kids.len()).unwrap();
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => count,
            "Resources" => resources_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        }),
    );
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    doc
}

fn save(mut doc: Document) -> Vec<u8> {
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    bytes
}

/// `doc` encrypted with RC4 under the given user password.
fn encrypted(mut doc: Document, user_password: &str) -> Vec<u8> {
    doc.trailer.set(
        "ID",
        vec![
            Object::string_literal(b"0123456789abcdef".to_vec()),
            Object::string_literal(b"0123456789abcdef".to_vec()),
        ],
    );
    let state = EncryptionState::try_from(EncryptionVersion::V2 {
        document: &doc,
        owner_password: "owner",
        user_password,
        key_length: 128,
        permissions: Permissions::default(),
    })
    .unwrap();
    doc.encrypt(&state).unwrap();
    save(doc)
}

#[test]
fn text_of_a_generated_pdf_is_extracted_with_the_extractor_version() {
    let text = NativePdfText
        .extract(&pdf(&["The Schwarzschild radius", "r = 2GM/c^2"]))
        .unwrap();
    assert!(
        text.text.contains("Schwarzschild radius"),
        "{:?}",
        text.text
    );
    assert!(text.text.contains("2GM/c^2"), "{:?}", text.text);
    assert_eq!(text.extractor_version, NATIVE_EXTRACTOR_VERSION);
}

#[test]
fn bytes_that_are_no_pdf_fail_as_an_extraction_not_a_crash() {
    for bytes in [
        &b"not a pdf at all"[..],
        b"%PDF-1.5\n1 0 obj\n<< /Type /Catalog",
        b"",
    ] {
        let error = NativePdfText.extract(bytes).unwrap_err();
        assert!(
            matches!(
                error,
                PortError::Failed {
                    port: "PdfTextPort",
                    ..
                }
            ),
            "{error:?}"
        );
    }
}

#[test]
fn a_pdf_that_makes_the_extractor_panic_fails_as_an_extraction() {
    // pdf-extract 0.12 panics on text set in a font the page does not define.
    let error = NativePdfText
        .extract(&pdf_in_font("F9", &["missing font"]))
        .unwrap_err();
    assert_eq!(
        error,
        PortError::Failed {
            port: "PdfTextPort",
            detail: "the PDF extractor stopped on a malformed file".into()
        }
    );
}

#[test]
fn a_generated_pdf_is_fingerprinted_and_yields_its_text() {
    const PAPER: &str = "https://example.org/paper.pdf";
    let world = World::new();
    world.permit.allow(PAPER);
    let original = pdf(&["Event horizon"]);
    world
        .fetch
        .respond(PAPER, fetched(PAPER, &original, Some("application/pdf")));
    let fetch = archive_pdf(&world.archiver(), &NativePdfText, &source(PAPER, &[])).unwrap();
    let version = new_version(&fetch);
    assert_eq!(version.archive_hash, brain_core::ids::BlobId::of(&original));
    assert!(fetch.extraction.text.original().contains("Event horizon"));
    assert_eq!(
        fetch.extraction.fingerprint.extractor_version(),
        NATIVE_EXTRACTOR_VERSION
    );
    assert!(world.blobs.is_empty());
}

#[test]
fn a_pdf_with_an_empty_page_is_refused_as_without_usable_text() {
    const SCAN: &str = "https://example.org/scan.pdf";
    let world = World::new();
    world.permit.allow(SCAN);
    world.fetch.respond(SCAN, fetched(SCAN, &pdf(&[]), None));
    let error = archive_pdf(&world.archiver(), &NativePdfText, &source(SCAN, &[])).unwrap_err();
    assert_eq!(
        error,
        SourcesError::NoUsableText {
            locator: SCAN.into()
        }
    );
    assert!(world.blobs.is_empty());
}

/// Two pages, each with one line shown by `Tj` and the next ones by `'` and `"`, as
/// Ghostscript writes them; page 1 holds German text in WinAnsi encoding.
const FIXTURE: &[u8] = include_bytes!("fixtures/pdf/next-line-operators.pdf");
/// The text the fixture gives, byte for byte; T064 checks the vault against the same file.
const FIXTURE_TEXT: &str = include_str!("fixtures/pdf/next-line-operators.txt");

const FIXTURE_LINES: [&str; 6] = [
    "Ein Lichtjahr ist eine Längeneinheit der Astronomie.",
    "Es misst etwa 9,46 Billionen Kilometer.",
    "Größen dieser Art zählen nicht zur Zeit.",
    "The speed of light in vacuum is exact.",
    "It is 299792458 metres per second.",
    "Nothing travels faster than light.",
];

#[test]
fn every_line_of_the_fixture_is_extracted_including_next_line_operators() {
    let text = NativePdfText.extract(FIXTURE).unwrap();
    for line in FIXTURE_LINES {
        assert!(
            text.text.contains(line),
            "{line:?} missing in {:?}",
            text.text
        );
    }
}

#[test]
fn the_fixture_text_equals_the_committed_expected_text() {
    let text = NativePdfText.extract(FIXTURE).unwrap();
    assert_eq!(text.text, FIXTURE_TEXT);
    assert_eq!(text.extractor_version, NATIVE_EXTRACTOR_VERSION);
    assert_eq!(extract_pdf_text(FIXTURE).unwrap(), text);
}

#[test]
fn the_page_starts_match_the_page_count_and_a_quote_on_page_2_gets_page_2() {
    let text = NativePdfText.extract(FIXTURE).unwrap();
    text.check_pages().unwrap();
    assert_eq!(text.page_count(), Some(2));
    let starts = text.page_starts.clone().unwrap();
    assert!(text.text[..starts[1]].contains(FIXTURE_LINES[2]));
    assert!(!text.text[starts[1]..].contains(FIXTURE_LINES[2]));
    for (index, line) in FIXTURE_LINES.iter().enumerate() {
        let at = text.text.find(line).unwrap();
        assert_eq!(text.page_of(at), Some(index / 3 + 1), "{line:?}");
        assert_eq!(
            text.page_of(at + line.len() - 1),
            Some(index / 3 + 1),
            "{line:?}"
        );
    }
}

#[test]
fn an_empty_page_between_two_keeps_the_page_starts_rising() {
    let text = NativePdfText
        .extract(&save(document("F1", &[&["Alpha"], &[], &["Omega"]])))
        .unwrap();
    text.check_pages().unwrap();
    assert_eq!(text.page_count(), Some(3));
    assert_eq!(text.page_of(text.text.find("Alpha").unwrap()), Some(1));
    assert_eq!(text.page_of(text.text.find("Omega").unwrap()), Some(3));
}

#[test]
fn a_document_without_pages_reports_no_pages_and_is_refused_as_without_text() {
    let text = NativePdfText.extract(&save(document("F1", &[]))).unwrap();
    assert_eq!((text.text.as_str(), text.page_starts), ("", None));
    const EMPTY: &str = "https://example.org/empty.pdf";
    let world = World::new();
    world.permit.allow(EMPTY);
    let bytes = save(document("F1", &[]));
    world.fetch.respond(EMPTY, fetched(EMPTY, &bytes, None));
    let error = archive_pdf(&world.archiver(), &NativePdfText, &source(EMPTY, &[])).unwrap_err();
    assert_eq!(
        error,
        SourcesError::NoUsableText {
            locator: EMPTY.into()
        }
    );
}

#[test]
fn a_file_encrypted_without_a_user_password_is_read() {
    let bytes = encrypted(document("F1", &[&["Sealed but readable"]]), "");
    let text = NativePdfText.extract(&bytes).unwrap();
    assert!(text.text.contains("Sealed but readable"), "{:?}", text.text);
}

#[test]
fn a_file_that_needs_a_user_password_fails_as_an_extraction() {
    let bytes = encrypted(document("F1", &[&["Secret"]]), "letmein");
    let error = NativePdfText.extract(&bytes).unwrap_err();
    assert!(
        matches!(
            error,
            PortError::Failed {
                port: "PdfTextPort",
                ..
            }
        ),
        "{error:?}"
    );
}

#[test]
fn next_line_operators_are_read_when_the_contents_are_a_referenced_array() {
    let mut doc = document("F1", &[&["First"], &["Second"]]);
    let pages = doc.get_pages();
    let streams = ["BT /F1 12 Tf 14 TL 72 700 Td (Eins) Tj", "(Zwei) ' ET"]
        .map(|part| Object::from(doc.add_object(Stream::new(dictionary! {}, part.into()))));
    let array = doc.add_object(Object::Array(streams.to_vec()));
    // Both pages share the array, so rewriting one must not change the other.
    for page in pages.values() {
        let page = doc.get_object_mut(*page).unwrap().as_dict_mut().unwrap();
        page.set("Contents", array);
    }
    let text = NativePdfText.extract(&save(doc)).unwrap();
    for word in ["Eins", "Zwei"] {
        assert_eq!(text.text.matches(word).count(), 2, "{:?}", text.text);
    }
}

#[test]
fn a_form_that_draws_itself_fails_as_an_extraction_and_not_the_process() {
    let mut doc = document("F1", &[&["Text"]]);
    let page = doc.get_pages()[&1];
    let form = doc.new_object_id();
    let resources = dictionary! { "XObject" => dictionary! { "X" => form } };
    let dict = dictionary! { "Subtype" => "Form", "Resources" => resources.clone() };
    let stream = Stream::new(dict, b"/X Do".to_vec());
    doc.objects.insert(form, Object::Stream(stream));
    let content = doc.add_object(Stream::new(dictionary! {}, b"/X Do".to_vec()));
    let page = doc.get_object_mut(page).unwrap().as_dict_mut().unwrap();
    page.set("Resources", resources);
    page.set("Contents", content);
    let error = NativePdfText.extract(&save(doc)).unwrap_err();
    assert!(
        matches!(&error, PortError::Failed { detail, .. } if detail.contains("nested too deep")),
        "{error:?}"
    );
}

#[test]
fn a_page_that_unpacks_to_more_than_the_limit_fails_as_an_extraction() {
    let mut doc = document("F1", &[&["Text"]]);
    let page = doc.get_pages()[&1];
    let mut content = Stream::new(dictionary! {}, vec![b' '; 65 * 1024 * 1024]);
    content.compress().unwrap();
    let content = doc.add_object(content);
    let page = doc.get_object_mut(page).unwrap().as_dict_mut().unwrap();
    page.set("Contents", content);
    let bytes = save(doc);
    assert!(bytes.len() < 1024 * 1024, "{}", bytes.len());
    let error = NativePdfText.extract(&bytes).unwrap_err();
    assert!(
        matches!(&error, PortError::Failed { detail, .. } if detail.contains("the limit")),
        "{error:?}"
    );
}
