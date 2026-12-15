//! The native PDF adapter over tiny PDFs the tests build with `lopdf` (FR-052).

mod common;

use brain_core::error::PortError;
use brain_core::ports::PdfTextPort;
use brain_sources::archive::SourcesError;
use brain_sources::pdf_port::{archive_pdf, NativePdfText, NATIVE_EXTRACTOR_VERSION};
use common::{fetched, new_version, source, World};
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream};

/// A one-page PDF that shows `lines` in a standard font; no lines gives an empty page.
fn pdf(lines: &[&str]) -> Vec<u8> {
    pdf_in_font("F1", lines)
}

/// As [`pdf`], with the text set in the font resource `font` (only `F1` exists).
fn pdf_in_font(font: &str, lines: &[&str]) -> Vec<u8> {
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
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
            "Resources" => resources_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        }),
    );
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    bytes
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
