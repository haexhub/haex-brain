//! PDF documents (FR-052). The text comes from `PdfTextPort`, in the vault from
//! [`extract_pdf_text`], which [`NativePdfText`] wraps as a port. The quote
//! check runs against that text, and its page boundaries give the page count and a quote's page.
//! The original file and its text are kept only as a full copy (FR-096). A PDF from which no
//! usable text comes (no letter or digit at all, as with a scan without a text layer) is refused
//! as a source with that reason.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use brain_core::error::PortError;
use brain_core::ports::{PdfText, PdfTextPort, PortResult};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, ObjectId, Stream};
use pdf_extract::{
    output_doc, ConvertToFmt, MediaBox, OutputDev, OutputError, PlainTextOutput, Transform,
};

use crate::archive::{Archiver, Reading, SourceFetch, SourceRef, SourcesError, SourcesResult};
use crate::{pdf_forms, pdf_limits};

#[cfg(test)]
#[path = "pdf_port_tests.rs"]
mod tests;

/// Extractor version recorded for text from [`extract_pdf_text`], in both hosts. It names the
/// behaviour, not the crate release, so that only a change of the extracted text changes it.
pub const NATIVE_EXTRACTOR_VERSION: &str =
    "pdf-text/3 (pdf-extract 0.12 per page on lopdf 0.42, ' and \" spelled out)";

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

/// `PdfTextPort` over [`extract_pdf_text`].
#[derive(Debug, Clone, Copy, Default)]
pub struct NativePdfText;

impl PdfTextPort for NativePdfText {
    fn extract(&self, bytes: &[u8]) -> PortResult<PdfText> {
        extract_pdf_text(bytes)
    }
}

fn failed(detail: impl std::fmt::Display) -> PortError {
    PortError::Failed {
        port: "PdfTextPort",
        detail: detail.to_string(),
    }
}

/// The text of a PDF, page by page, as the vault extracts it (research R7): the vault's brain
/// entry point (T064) calls this routine, so the same file gives the same text, page starts and
/// extractor version on every device. The whole text is returned, never cut, since a
/// quote is checked against all of it (FR-037).
///
/// A file encrypted without a user password is opened with the empty one. The pages are
/// joined with a blank line, and `page_starts` holds the byte offset of each page; a document
/// without pages reports none. A malformed file can make `pdf-extract` panic; that panic is
/// caught and reported as a failed extraction instead of ending the process.
pub fn extract_pdf_text(bytes: &[u8]) -> PortResult<PdfText> {
    let pages = match catch_unwind(AssertUnwindSafe(|| pages(bytes))) {
        Ok(Ok(pages)) => pages,
        Ok(Err(error)) => return Err(failed(format!("cannot read the PDF: {error}"))),
        Err(_) => return Err(failed("the PDF extractor stopped on a malformed file")),
    };
    let mut page_starts = Vec::with_capacity(pages.len());
    let mut text = String::new();
    for (index, page) in pages.iter().enumerate() {
        if index > 0 {
            text.push_str(PAGE_SEPARATOR);
        }
        page_starts.push(text.len());
        text.push_str(page);
    }
    Ok(PdfText {
        text,
        extractor_version: NATIVE_EXTRACTOR_VERSION.to_owned(),
        page_starts: (!page_starts.is_empty()).then_some(page_starts),
    })
}

/// Between the text of two pages.
const PAGE_SEPARATOR: &str = "\n\n";

/// The text of each page, page 1 first.
fn pages(bytes: &[u8]) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let unpacked = pdf_limits::check_file(bytes)?;
    let mut doc = Document::load_mem(bytes)?;
    if doc.is_encrypted() {
        doc.decrypt("")?;
    }
    let page_ids: Vec<_> = doc.get_pages().into_values().collect();
    pdf_limits::check_streams(&mut doc, &page_ids, unpacked)?;
    spell_out_pages(&mut doc, &page_ids)?;
    pdf_forms::check(&doc, &page_ids)?;
    let mut output = PageTexts::default();
    output_doc(&doc, &mut output)?;
    Ok(output.pages.into_iter().map(|text| text.0.take()).collect())
}

/// Spells out the contents of each page that needs it, see [`spell_out`].
fn spell_out_pages(
    doc: &mut Document,
    pages: &[ObjectId],
) -> Result<(), Box<dyn std::error::Error>> {
    // Pages may share their contents, so the same streams are rewritten once: `None` where they
    // stay as they are.
    let mut rewritten: BTreeMap<Vec<ObjectId>, Option<ObjectId>> = BTreeMap::new();
    let mut total = 0;
    for page_id in pages {
        let streams = doc.get_page_contents(*page_id);
        let content = match rewritten.get(&streams) {
            Some(known) => *known,
            None => {
                let content = Content::decode(&doc.get_page_content(*page_id)?)?;
                let content = if content
                    .operations
                    .iter()
                    .any(|op| matches!(op.operator.as_str(), "'" | "\""))
                {
                    let spelled = Content {
                        operations: spell_out(content.operations),
                    }
                    .encode()?;
                    pdf_limits::count_rewritten(&mut total, spelled.len())?;
                    Some(doc.add_object(Stream::new(Dictionary::new(), spelled)))
                } else {
                    None
                };
                rewritten.insert(streams, content);
                content
            }
        };
        if let Some(content) = content {
            // A stream of its own: lopdf's `change_page_content` writes into the old one, which
            // other pages may name among others, and skips `Contents` that refer to an array.
            let page = doc.get_object_mut(*page_id)?.as_dict_mut()?;
            page.set("Contents", content);
        }
    }
    Ok(())
}

/// Text a [`PlainTextOutput`] writes while [`PageTexts`] keeps hold of it.
#[derive(Clone, Default)]
struct SharedText(Rc<RefCell<String>>);

impl std::fmt::Write for SharedText {
    fn write_str(&mut self, part: &str) -> std::fmt::Result {
        self.0.borrow_mut().push_str(part);
        Ok(())
    }
}

impl ConvertToFmt for SharedText {
    type Writer = Self;
    fn convert(self) -> Self {
        self
    }
}

/// The text of each page, every page written by a [`PlainTextOutput`] of its own. One pass over
/// the document: `output_doc_page` lists all pages again for each page it is asked for.
#[derive(Default)]
struct PageTexts {
    pages: Vec<SharedText>,
    current: Option<PlainTextOutput<SharedText>>,
}

impl PageTexts {
    fn page(&mut self) -> &mut PlainTextOutput<SharedText> {
        self.current.as_mut().expect("begin_page comes first")
    }
}

impl OutputDev for PageTexts {
    fn begin_page(
        &mut self,
        number: u32,
        media_box: &MediaBox,
        art_box: Option<(f64, f64, f64, f64)>,
    ) -> Result<(), OutputError> {
        let text = SharedText::default();
        self.pages.push(text.clone());
        self.current = Some(PlainTextOutput::new(text));
        self.page().begin_page(number, media_box, art_box)
    }
    fn end_page(&mut self) -> Result<(), OutputError> {
        self.page().end_page()
    }
    fn output_character(
        &mut self,
        position: &Transform,
        width: f64,
        spacing: f64,
        font_size: f64,
        text: &str,
    ) -> Result<(), OutputError> {
        self.page()
            .output_character(position, width, spacing, font_size, text)
    }
    fn begin_word(&mut self) -> Result<(), OutputError> {
        self.page().begin_word()
    }
    fn end_word(&mut self) -> Result<(), OutputError> {
        self.page().end_word()
    }
    fn end_line(&mut self) -> Result<(), OutputError> {
        self.page().end_line()
    }
}

/// pdf-extract 0.12 only knows the text operators `Tj`, `TJ` and `T*`; the "next line and
/// show" operators `'` and `"`, which Ghostscript writes for every line after the first, are
/// spelled out into those, or all such lines would be missing:
/// `(s) '` becomes `T* (s) Tj`, `aw ac (s) "` becomes `aw Tw ac Tc T* (s) Tj`.
fn spell_out(operations: Vec<Operation>) -> Vec<Operation> {
    let mut out = Vec::with_capacity(operations.len());
    for op in operations {
        // lopdf decodes inline images as a BI operation containing a Stream. Its encoder writes
        // that stream using ordinary PDF stream syntax, which is not valid inline-image syntax.
        // This rewrite only needs text operators, so omit inline images before re-encoding.
        if op.operator == "BI" {
            continue;
        }
        match (op.operator.as_str(), op.operands.as_slice()) {
            ("'", [text]) => {
                out.push(Operation::new("T*", vec![]));
                out.push(Operation::new("Tj", vec![text.clone()]));
            }
            ("\"", [word, char_spacing, text]) => {
                out.push(Operation::new("Tw", vec![word.clone()]));
                out.push(Operation::new("Tc", vec![char_spacing.clone()]));
                out.push(Operation::new("T*", vec![]));
                out.push(Operation::new("Tj", vec![text.clone()]));
            }
            _ => out.push(op),
        }
    }
    out
}
