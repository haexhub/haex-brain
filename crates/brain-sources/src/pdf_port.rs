//! PDF documents (FR-052). The text comes from `PdfTextPort`: in the vault its own extractor, in
//! the command-line tool [`NativePdfText`]. The quote check runs against that text, and its
//! page boundaries, where the extractor reports them, give the page count and a quote's page.
//! The original file and its text are kept only as a full copy (FR-096). A PDF from which no
//! usable text comes (no letter or digit at all, as with a scan without a text layer) is refused
//! as a source with that reason.

use std::panic::{catch_unwind, AssertUnwindSafe};

use brain_core::error::PortError;
use brain_core::ports::{PdfText, PdfTextPort, PortResult};

use crate::archive::{Archiver, Reading, SourceFetch, SourceRef, SourcesError, SourcesResult};

/// Extractor version recorded for text from [`NativePdfText`].
pub const NATIVE_EXTRACTOR_VERSION: &str = concat!(
    "brain-sources ",
    env!("CARGO_PKG_VERSION"),
    " / pdf-extract 0.12"
);

/// Text is usable when it holds at least one letter or digit.
fn has_usable_text(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

/// Fetches the PDF and extracts its text through the port; without a content type from the
/// fetch, it is recorded as `application/pdf`. Bytes that a version of the source already holds
/// are no new version, but their text is extracted again for the quote check of a re-check.
pub fn archive_pdf(
    archiver: &Archiver<'_>,
    pdf: &dyn PdfTextPort,
    source: &SourceRef<'_>,
) -> SourcesResult<SourceFetch> {
    archive_pdf_with_empty_text(archiver, pdf, source, false)
}

/// Fetches a PDF for re-checking, preserving an empty extraction as evidence that its former
/// quotes are no longer present. Initial acquisition still uses [`archive_pdf`] and refuses it.
pub fn archive_pdf_for_recheck(
    archiver: &Archiver<'_>,
    pdf: &dyn PdfTextPort,
    source: &SourceRef<'_>,
) -> SourcesResult<SourceFetch> {
    archive_pdf_with_empty_text(archiver, pdf, source, true)
}

fn archive_pdf_with_empty_text(
    archiver: &Archiver<'_>,
    pdf: &dyn PdfTextPort,
    source: &SourceRef<'_>,
    allow_empty_text: bool,
) -> SourcesResult<SourceFetch> {
    let mut retrieved = archiver.fetch_permitted(source.locator)?;
    let extracted = pdf.extract(&retrieved.fetched.bytes)?;
    extracted.check_pages()?;
    if !allow_empty_text && !has_usable_text(&extracted.text) {
        return Err(SourcesError::NoUsableText {
            locator: source.locator.to_owned(),
        });
    }
    let content_type = &mut retrieved.fetched.metadata.content_type;
    content_type.get_or_insert_with(|| "application/pdf".to_owned());
    let reading = Reading {
        text: extracted.text,
        extractor_version: extracted.extractor_version,
        path: None,
        page_starts: extracted.page_starts,
    };
    archiver.store(source, retrieved, reading)
}

/// `PdfTextPort` over `pdf-extract`, at the version haex-vault uses, for the command-line tool.
#[derive(Debug, Clone, Copy, Default)]
pub struct NativePdfText;

fn failed(detail: String) -> PortError {
    PortError::Failed {
        port: "PdfTextPort",
        detail,
    }
}

impl PdfTextPort for NativePdfText {
    /// A malformed file can make `pdf-extract` panic; that panic is caught and reported as a
    /// failed extraction instead of ending the process.
    fn extract(&self, bytes: &[u8]) -> PortResult<PdfText> {
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            pdf_extract::extract_text_from_mem(bytes)
        }));
        match outcome {
            Ok(Ok(text)) => Ok(PdfText {
                text,
                extractor_version: NATIVE_EXTRACTOR_VERSION.to_owned(),
                page_starts: None,
            }),
            Ok(Err(error)) => Err(failed(format!("cannot read the PDF: {error}"))),
            Err(_) => Err(failed(
                "the PDF extractor stopped on a malformed file".into(),
            )),
        }
    }
}
