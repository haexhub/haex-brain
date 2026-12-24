use std::io::Write;

use flate2::write::ZlibEncoder;
use flate2::Compression;
use lopdf::encryption::{EncryptionVersion, Permissions};
use lopdf::{dictionary, SaveOptions};

use super::*;

fn zeros(mebibytes: usize) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    for _ in 0..mebibytes {
        encoder.write_all(&[0; 1024 * 1024]).unwrap();
    }
    encoder.finish().unwrap()
}

/// A document with one page; `contents` are the indexes of `streams` it names.
fn document(streams: Vec<Stream>, contents: &[usize]) -> (Document, ObjectId) {
    let mut doc = Document::with_version("1.5");
    let ids: Vec<ObjectId> = streams.into_iter().map(|s| doc.add_object(s)).collect();
    let contents: Vec<Object> = contents.iter().map(|index| ids[*index].into()).collect();
    let pages = doc.new_object_id();
    let page = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "Contents" => contents,
    });
    let tree = dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![page.into()] };
    doc.objects.insert(pages, tree.into());
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    (doc, page)
}

fn packed(mebibytes: usize) -> Stream {
    let dict = dictionary! { "Filter" => "FlateDecode" };
    Stream::new(dict, zeros(mebibytes))
}

fn saved(mut doc: Document) -> Vec<u8> {
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    // lopdf writes no object stream it finds in a document, so they are saved under another type.
    for (start, end) in names(&bytes.clone(), b"ObjStX") {
        bytes[start..end].copy_from_slice(b"ObjStm");
    }
    bytes
}

fn encrypted(mut doc: Document, user_password: &str) -> Vec<u8> {
    let id = Object::string_literal(b"0123456789abcdef".to_vec());
    doc.trailer.set("ID", vec![id.clone(), id]);
    let state = EncryptionState::try_from(EncryptionVersion::V2 {
        document: &doc,
        owner_password: "owner",
        user_password,
        key_length: 128,
        permissions: Permissions::default(),
    })
    .unwrap();
    doc.encrypt(&state).unwrap();
    saved(doc)
}

fn object_stream_of(mebibytes: usize) -> Document {
    let mut stream = packed(mebibytes);
    stream.dict.set("Type", "ObjStX");
    stream.dict.set("N", 0);
    stream.dict.set("First", 0);
    document(vec![stream], &[]).0
}

fn refused(bytes: &[u8], limit: u64) -> bool {
    match check_file_within(bytes, limit) {
        Ok(()) => false,
        Err(error) if error.to_string() == TOO_LARGE => true,
        Err(error) => panic!("{error}"),
    }
}

#[test]
fn object_streams_are_measured_before_the_file_is_opened() {
    let bytes = saved(object_stream_of(2));
    assert!(refused(&bytes, 2 * MIB - 1));
    assert!(!refused(&bytes, 2 * MIB));
}

#[test]
fn object_streams_count_together() {
    let mut doc = object_stream_of(2);
    let first = doc.objects.values().next().unwrap().clone();
    doc.add_object(first);
    assert!(refused(&saved(doc), 3 * MIB));
}

#[test]
fn object_streams_of_an_encrypted_file_are_measured_decrypted() {
    let bytes = encrypted(object_stream_of(2), "");
    assert!(refused(&bytes, MIB));
    assert!(!refused(&bytes, 2 * MIB));
    // The name may be written with escapes.
    let place = names(&bytes, b"Encrypt").last().unwrap().0;
    let mut escaped = bytes[..place].to_vec();
    escaped.extend(b"#45#6Ecrypt");
    escaped.extend(&bytes[place + 7..]);
    assert!(refused(&escaped, MIB));
}

#[test]
fn objects_of_one_id_at_two_places_are_both_measured() {
    // The entry of the catalog is led to a second object that calls itself number 1.
    let mut bytes = saved(object_stream_of(2));
    let mut doc = Document::load_mem(&bytes).unwrap();
    let small = b"1 0 obj <</Type/ObjStm/N 0/First 0/Length 0>> stream\n\nendstream endobj\n";
    let offset = u32::try_from(bytes.len()).unwrap();
    bytes.extend(small);
    let entry = XrefEntry::Normal {
        offset,
        generation: 0,
    };
    doc.reference_table.entries.insert(90, entry);
    let offsets: Vec<u32> = entries(&doc)
        .filter_map(|entry| match entry {
            XrefEntry::Normal { offset, .. } => Some(*offset),
            _ => None,
        })
        .collect();
    let mut reader = reader(&bytes, doc);
    let sizes: Vec<usize> = offsets
        .into_iter()
        .filter_map(|offset| object_at(&mut reader, offset))
        .filter(|(id, _)| id.0 == 1)
        .map(|(_, object)| object.as_stream().unwrap().content.len())
        .collect();
    assert_eq!(sizes.len(), 2);
    assert_eq!(sizes[1], 0);
    assert!(sizes[0] > 0);
}

/// A file that starts at a cross-reference stream.
fn cross_references(dict: &str, content: &[u8]) -> Vec<u8> {
    let mut bytes = b"junk%PDF-1.5\n".to_vec();
    let length = content.len();
    bytes.extend(format!("% x\n7 0 obj <<{dict}/Length {length}>> stream\n").bytes());
    bytes.extend(content);
    bytes.extend(b"\nendstream endobj\nstartxref\n9\n%%EOF\n");
    bytes
}

#[test]
fn a_cross_reference_stream_is_measured() {
    let dict = "/Type/XRef/Size 1/W[1 2 1]/Filter/FlateDecode";
    assert!(refused(&cross_references(dict, &zeros(17)), MAX_TOTAL));
    let earlier = "/Type/XRef/Size 1/W[1 2 1]/P#72ev +9";
    let bytes = cross_references(earlier, &[0; 4]);
    assert_eq!(names(&bytes, b"Prev").count(), 1);
    assert_eq!(number(b" % 5\n +9 "), Some(9));
}

#[test]
fn field_widths_that_reserve_everything_or_read_nothing_are_refused() {
    for widths in ["1 9999999999999 1", "0 0 0"] {
        let dict = format!("/Type/XRef/Size 1/W[{widths}]/Index[0 999999999999]");
        let error = check_file(&cross_references(&dict, &[0; 4])).unwrap_err();
        assert!(error.to_string().contains("field widths"), "{error}");
    }
}

#[test]
fn a_page_may_not_unpack_to_more_than_one_stream_may() {
    let (mut doc, page) = document(vec![packed(65)], &[0]);
    assert_eq!(check_streams(&mut doc, &[page]), Err(TOO_LARGE));
    let (mut doc, page) = document(vec![packed(8)], &[0; 9]);
    assert_eq!(check_streams(&mut doc, &[page]), Err(TOO_LARGE));
    let (mut doc, page) = document(vec![packed(8)], &[0; 8]);
    assert_eq!(check_streams(&mut doc, &[page]), Ok(()));
}

#[test]
fn large_images_and_attachments_are_emptied_and_not_refused() {
    let mut image = packed(65);
    image.dict.set("Subtype", "Image");
    let mut attached = image.clone();
    attached.dict.remove(b"Subtype");
    attached.dict.set("Type", "EmbeddedFile");
    let (mut doc, page) = document(vec![image, attached], &[]);
    assert_eq!(check_streams(&mut doc, &[page]), Ok(()));
    for object in doc.objects.values() {
        if let Ok(stream) = object.as_stream() {
            assert_eq!(stream.decompressed_content().unwrap(), b"");
        }
    }
}

#[test]
fn modern_and_encrypted_files_pass() {
    let (mut doc, _) = document(vec![packed(1)], &[0]);
    let mut modern = Vec::new();
    let options = SaveOptions::builder()
        .use_object_streams(true)
        .use_xref_streams(true)
        .build();
    doc.save_with_options(&mut modern, options).unwrap();
    assert!(names(&modern, b"ObjStm").count() > 0);
    check_file(&modern).unwrap();
    let (doc, _) = document(vec![packed(1)], &[0]);
    // One that needs a password is not opened, so nothing in it is unpacked.
    check_file(&encrypted(doc, "letmein")).unwrap();
}
