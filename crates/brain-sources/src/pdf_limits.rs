//! Limits on what the streams of a PDF unpack to. `lopdf` 0.42 and `pdf-extract` 0.12 unpack into
//! memory without one, so a file of a few megabytes could take all memory of the host.
//!
//! `lopdf` unpacks cross-reference streams and object streams while it opens a file, so
//! [`check_file`] measures those in the bytes first. [`check_streams`] measures the rest, page
//! contents, forms, fonts and character maps, in the opened document.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::Range;

use lopdf::encryption::{decrypt_object, EncryptionState};
use lopdf::xref::XrefEntry;
use lopdf::{Document, LoadOptions, Object, ObjectId, Reader, Stream};

use crate::pdf_unpack::unpacked_size;

#[cfg(test)]
#[path = "pdf_limits_tests.rs"]
mod pdf_limits_tests;

const MIB: u64 = 1024 * 1024;
/// A cross-reference stream takes some six bytes for an object: over two million objects.
const MAX_CROSS_REFERENCES: u64 = 16 * MIB;
/// One stream, and the contents of one page together. Parsed contents take many times as much.
const MAX_STREAM: u64 = 64 * MIB;
/// All streams of a file together.
const MAX_TOTAL: u64 = 512 * MIB;

const TOO_LARGE: &str = "its compressed data unpacks to more than the limit";

/// Refuses a file whose cross-reference or object streams are too large to open. Returns what its
/// object streams unpack to, for [`check_streams`].
pub fn check_file(bytes: &[u8]) -> Result<u64, Box<dyn std::error::Error>> {
    check_file_within(bytes, MAX_TOTAL)
}

fn check_file_within(bytes: &[u8], limit: u64) -> Result<u64, Box<dyn std::error::Error>> {
    // Offsets count from the header, as lopdf counts them.
    let start = bytes.windows(5).position(|part| part == b"%PDF-");
    let bytes = &bytes[start.unwrap_or(0)..];
    check_cross_references(bytes, limit)?;
    let mut probe = probe(bytes)?;
    let containers: HashSet<u32> = entries(&probe)
        .filter_map(|entry| match entry {
            XrefEntry::Compressed { container, .. } => Some(*container),
            _ => None,
        })
        .collect();
    let offsets: BTreeSet<u32> = entries(&probe)
        .filter_map(|entry| match entry {
            XrefEntry::Normal { offset, .. } => Some(*offset),
            _ => None,
        })
        .collect();
    let state = encryption(&mut probe);
    let mut reader = reader(bytes, probe);
    let mut total = 0;
    for offset in offsets {
        let Some((id, mut object)) = object_at(&mut reader, offset) else {
            continue;
        };
        let measure = |object: &Object| match object_stream(object, id, &containers) {
            Some(stream) => {
                unpacked_size(stream, MAX_STREAM.min(limit - total)).map_err(|_| TOO_LARGE)
            }
            None => Ok(0),
        };
        // As stored and decrypted, since only lopdf decides which of the two it unpacks.
        let mut size = measure(&object)?;
        if let Some(state) = &state {
            if decrypt_object(state, id, &mut object).is_ok() {
                size = size.max(measure(&object)?);
            }
        }
        total += size;
    }
    Ok(total)
}

/// Refuses a document with streams too large to extract text from. Images and attached files hold
/// no text and may be larger, so they are emptied and not measured: whoever reads one after all,
/// as the extractor does with every image a page draws, reads nothing. `unpacked` is what the
/// object streams of the file took.
pub fn check_streams(
    doc: &mut Document,
    pages: &[ObjectId],
    unpacked: u64,
) -> Result<(), &'static str> {
    let mut sizes: BTreeMap<ObjectId, u64> = BTreeMap::new();
    let mut total = unpacked;
    for (id, object) in &mut doc.objects {
        let Ok(stream) = object.as_stream_mut() else {
            continue;
        };
        let subtype = stream.dict.get(b"Subtype").and_then(Object::as_name);
        if matches!(subtype, Ok(b"Image")) || stream.dict.has_type(b"EmbeddedFile") {
            stream.set_plain_content(Vec::new());
            continue;
        }
        // An object stream was measured before it was opened and is not read again.
        if stream.dict.has_type(b"ObjStm") {
            stream.set_plain_content(Vec::new());
            continue;
        }
        let limit = MAX_STREAM.min(MAX_TOTAL.saturating_sub(total));
        let size = unpacked_size(stream, limit).map_err(|_| TOO_LARGE)?;
        total += size;
        sizes.insert(*id, size);
    }
    for page in pages {
        // A page can name one stream many times.
        let size: u64 = doc
            .get_page_contents(*page)
            .iter()
            .filter_map(|id| sizes.get(id))
            .sum();
        if size > MAX_STREAM {
            return Err(TOO_LARGE);
        }
    }
    Ok(())
}

/// Counts a rewritten page of `size` bytes, which stays in memory beside the original.
pub fn count_rewritten(total: &mut u64, size: usize) -> Result<(), &'static str> {
    *total += size as u64;
    if *total > MAX_TOTAL {
        return Err(TOO_LARGE);
    }
    Ok(())
}

fn entries(doc: &Document) -> impl Iterator<Item = &XrefEntry> {
    doc.reference_table.entries.values()
}

/// `object` when lopdf reads it as an object stream: by its type, and in an encrypted file by the
/// objects said to be in it.
fn object_stream<'a>(
    object: &'a Object,
    id: ObjectId,
    containers: &HashSet<u32>,
) -> Option<&'a Stream> {
    let stream = object.as_stream().ok()?;
    (stream.dict.has_type(b"ObjStm") || containers.contains(&id.0)).then_some(stream)
}

/// Measures every stream a cross-reference section can start at: any number after `startxref`,
/// `Prev` or `XRefStm`, wherever it stands. More places than lopdf follows do no harm, as long as
/// reading them all together keeps within `limit`: a thousand places can lead to one stream.
fn check_cross_references(bytes: &[u8], limit: u64) -> Result<(), &'static str> {
    let marks = bytes.windows(9).enumerate();
    let marks = marks.filter(|(_, part)| *part == b"startxref");
    let mut offsets = numbers(bytes, marks.map(|(at, _)| at + 9));
    for name in [&b"Prev"[..], b"XRefStm"] {
        offsets.extend(numbers(bytes, names(bytes, name).map(|(_, end)| end)));
    }
    // lopdf knows no other object yet when it reads these.
    let mut reader = reader(bytes, Document::new());
    let mut work = 0;
    for offset in offsets {
        work += number_length(bytes, offset);
        if work > limit {
            return Err(TOO_LARGE);
        }
        let Some((_, Object::Stream(stream))) = object_at(&mut reader, offset) else {
            continue;
        };
        work += stream.content.len() as u64;
        let left = limit.saturating_sub(work);
        work += unpacked_size(&stream, MAX_CROSS_REFERENCES.min(left)).map_err(|_| TOO_LARGE)?;
        check_widths(&stream)?;
    }
    Ok(())
}

/// The field widths of a cross-reference stream: lopdf reserves a buffer of each width, and with
/// widths of nothing it adds as many entries as the file asks for.
fn check_widths(stream: &Stream) -> Result<(), &'static str> {
    let Ok(widths) = stream.dict.get(b"W").and_then(Object::as_array) else {
        return Ok(());
    };
    let widths: Vec<i64> = widths.iter().filter_map(|w| w.as_i64().ok()).collect();
    if widths.iter().any(|width| *width > 8) || widths.iter().take(3).all(|width| *width == 0) {
        return Err("its cross-reference table has unusable field widths");
    }
    Ok(())
}

/// The document opened without unpacking an object stream, for its cross-reference table. lopdf
/// opens an encrypted file in another way that always unpacks them, so `Encrypt` is renamed.
fn probe(bytes: &[u8]) -> lopdf::Result<Document> {
    let mut renamed = bytes.to_vec();
    for (start, _) in names(bytes, b"Encrypt") {
        let first: &[u8] = if bytes[start] == b'#' { b"#58" } else { b"X" };
        renamed[start..start + first.len()].copy_from_slice(first);
    }
    fn hold(id: ObjectId, object: &mut Object) -> Option<(ObjectId, Object)> {
        if let Ok(stream) = object.as_stream_mut() {
            if stream.dict.has_type(b"ObjStm") {
                stream.dict.set("Type", "Held");
            }
        }
        // lopdf keeps the object it passed and reads only whether there is an answer.
        Some((id, Object::Null))
    }
    Document::load_mem_with_options(&renamed, LoadOptions::with_filter(hold))
}

/// The key of an encrypted file that opens with the empty password, the only one tried.
fn encryption(probe: &mut Document) -> Option<EncryptionState> {
    let encrypt = probe.trailer.remove(b"Xncrypt")?;
    probe.trailer.set("Encrypt", encrypt);
    probe.authenticate_password("").ok()?;
    EncryptionState::decode(probe, "").ok()
}

fn reader(bytes: &[u8], document: Document) -> Reader<'_> {
    Reader {
        buffer: bytes,
        document,
        encryption_state: None,
        raw_objects: BTreeMap::new(),
        password: None,
        strict: false,
    }
}

/// The bytes read to know the number of an object that may start at `offset`.
fn number_length(bytes: &[u8], offset: u32) -> u64 {
    let start = usize::try_from(offset).unwrap_or(usize::MAX);
    let mut at = start.min(bytes.len());
    for _ in 0..2 {
        at = space_from(bytes, at, &(0..0));
        at += bytes[at..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
    }
    at.saturating_sub(start) as u64
}

/// The object that starts at `offset`, as stored: neither decrypted nor unpacked. Several entries
/// of the table can lead to objects of one id, so it is read by its place.
fn object_at(reader: &mut Reader<'_>, offset: u32) -> Option<(ObjectId, Object)> {
    let rest = reader.buffer.get(usize::try_from(offset).ok()?..)?;
    let rest = &rest[space(rest)..];
    let digits = |part: &[u8]| part.iter().take_while(|b| b.is_ascii_digit()).count();
    let (number, rest) = rest.split_at(digits(rest));
    let rest = &rest[space(rest)..];
    let generation = &rest[..digits(rest)];
    let id = (
        std::str::from_utf8(number).ok()?.parse().ok()?,
        std::str::from_utf8(generation).ok()?.parse().ok()?,
    );
    let table = &mut reader.document.reference_table;
    let entry = XrefEntry::Normal {
        offset,
        generation: id.1,
    };
    let known = table.entries.insert(id.0, entry);
    let object = reader.get_object(id, &mut HashSet::new());
    let table = &mut reader.document.reference_table;
    match known {
        Some(known) => table.entries.insert(id.0, known),
        None => table.entries.remove(&id.0),
    };
    Some((id, object.ok()?))
}

fn is_space(byte: u8) -> bool {
    b" \t\n\r\0\x0C".contains(&byte)
}

/// The length of the white space and comments at the start of `bytes`.
fn space(bytes: &[u8]) -> usize {
    space_from(bytes, 0, &(0..0))
}

/// Where the white space and comments that start at `at` end. `skipped` is a stretch already
/// read as such: a comment that starts in it ends with it.
fn space_from(bytes: &[u8], mut at: usize, skipped: &Range<usize>) -> usize {
    loop {
        match bytes.get(at) {
            Some(byte) if is_space(*byte) => at += 1,
            Some(b'%') if skipped.contains(&at) => return skipped.end,
            Some(b'%') => {
                let line = bytes[at..].iter().position(|b| b"\r\n".contains(b));
                at = line.map_or(bytes.len(), |line| at + line);
            }
            _ => return at,
        }
    }
}

/// The number after each of `places`, which ascend, behind white space and comments. A comment
/// can name a thousand places, so what one of them skipped is not read again for the next.
fn numbers(bytes: &[u8], places: impl Iterator<Item = usize>) -> BTreeSet<u32> {
    let mut skipped = 0..0;
    let mut found = BTreeSet::new();
    for place in places {
        let end = space_from(bytes, place, &skipped);
        if end > skipped.end {
            skipped = place..end;
        }
        found.extend(number(&bytes[end..]));
    }
    found
}

/// The number at the start of `bytes`.
fn number(bytes: &[u8]) -> Option<u32> {
    let bytes = bytes.strip_prefix(b"+").unwrap_or(bytes);
    let end = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    std::str::from_utf8(&bytes[..end]).ok()?.parse().ok()
}

/// Where the PDF name `name` stands in `bytes`: its first character after the slash and its end.
/// Every character of a name may be written as `#` and two hexadecimal digits.
fn names<'a>(bytes: &'a [u8], name: &'a [u8]) -> impl Iterator<Item = (usize, usize)> + 'a {
    let slashes = bytes.iter().enumerate().filter(|(_, byte)| **byte == b'/');
    slashes.filter_map(move |(slash, _)| {
        let mut at = slash + 1;
        for expected in name {
            let (found, length) = name_character(&bytes[at..])?;
            if found != *expected {
                return None;
            }
            at += length;
        }
        name_character(&bytes[at..])
            .is_none()
            .then_some((slash + 1, at))
    })
}

fn name_character(bytes: &[u8]) -> Option<(u8, usize)> {
    let first = *bytes.first()?;
    if first == b'#' {
        let digit = |at: usize| char::from(*bytes.get(at)?).to_digit(16);
        return Some((u8::try_from(digit(1)? * 16 + digit(2)?).ok()?, 3));
    }
    (!is_space(first) && !b"()<>[]{}/%".contains(&first)).then_some((first, 1))
}
