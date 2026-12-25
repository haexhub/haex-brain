use std::io::Write;

use flate2::write::ZlibEncoder;
use flate2::Compression;

use super::*;

fn deflated(data: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

fn stream(filters: &[&str], params: Option<Dictionary>, content: Vec<u8>) -> Stream {
    let names: Vec<Object> = filters.iter().map(|name| (*name).into()).collect();
    let mut stream = Stream::new(Dictionary::new(), content);
    stream.dict.set("Filter", names);
    if let Some(params) = params {
        stream.dict.set("DecodeParms", params);
    }
    stream
}

/// Encodes with the LZW of PDF; `early` widens the codes one entry early.
fn lzw(data: &[u8], early: usize) -> Vec<u8> {
    let mut codes = std::collections::HashMap::new();
    let (mut bits, mut held, mut out) = (0_usize, 0, Vec::new());
    let (mut next, mut width) = (END + 1, 9);
    let mut put = |code: usize, width: usize| {
        bits = bits << width | code;
        held += width;
        while held >= 8 {
            held -= 8;
            out.push(u8::try_from(bits >> held & 0xff).unwrap());
        }
        bits &= (1 << held) - 1;
    };
    put(CLEAR, width);
    let mut current: Vec<u8> = Vec::new();
    let code_of = |codes: &std::collections::HashMap<Vec<u8>, usize>, word: &[u8]| match word {
        [byte] => usize::from(*byte),
        word => codes[word],
    };
    for byte in data {
        let mut longer = current.clone();
        longer.push(*byte);
        if longer.len() == 1 || codes.contains_key(&longer) {
            current = longer;
            continue;
        }
        put(code_of(&codes, &current), width);
        // The decoder is one entry behind the encoder.
        if next + early >= (1 << width) && width < 12 {
            width += 1;
        }
        codes.insert(longer, next);
        next += 1;
        if next == TABLE - 1 {
            put(CLEAR, width);
            codes.clear();
            (next, width) = (END + 1, 9);
            // The byte that did not fit starts anew.
        }
        current = vec![*byte];
    }
    put(code_of(&codes, &current), width);
    if next + early >= (1 << width) && width < 12 {
        width += 1;
    }
    put(END, width);
    put(0, 8);
    out
}

/// Text with repetitions and enough variety to fill the table several times.
fn varied() -> Vec<u8> {
    let mut seed = 7_u32;
    (0..60_000)
        .map(|_| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            b"abcdefgh"[(seed >> 16) as usize % 8]
        })
        .collect()
}

#[test]
fn inflating_stops_at_the_limit() {
    let bomb = stream(&["FlateDecode"], None, deflated(&vec![0; 3_000_000]));
    assert!(bomb.content.len() < 10_000);
    assert_eq!(unpacked_size(&bomb, 3_000_000), Ok(3_000_000));
    assert_eq!(unpacked_size(&bomb, 2_999_999), Err(TooLarge));
}

#[test]
fn raw_deflate_is_measured_as_lopdf_reads_it() {
    let mut data = deflated(&vec![0; 100_000]);
    data[0] = 0;
    let stream = stream(&["FlateDecode"], None, data);
    let read = stream.decompressed_content().unwrap().len() as u64;
    assert_eq!(read, 100_000);
    assert_eq!(unpacked_size(&stream, u64::MAX), Ok(read));
    assert_eq!(unpacked_size(&stream, read - 1), Err(TooLarge));
}

#[test]
fn a_filter_behind_another_is_measured_too() {
    let twice = deflated(&deflated(&vec![0; 3_000_000]));
    let bomb = stream(&["FlateDecode", "FlateDecode"], None, twice);
    assert_eq!(unpacked_size(&bomb, 2_000_000), Err(TooLarge));
    // An unknown filter ends the reading; what came before it was unpacked.
    let photo = stream(
        &["FlateDecode", "DCTDecode"],
        None,
        deflated(&vec![0; 3_000_000]),
    );
    assert_eq!(unpacked_size(&photo, 2_000_000), Err(TooLarge));
}

#[test]
fn ascii85_is_measured_by_what_it_gives() {
    let zeros = stream(&["ASCII85Decode"], None, b"zzzz~>".to_vec());
    assert_eq!(unpacked_size(&zeros, 16), Ok(16));
    assert_eq!(unpacked_size(&zeros, 15), Err(TooLarge));
    // The size is known before anything is unpacked, and it is never too small.
    for data in [&b"zz~>zz"[..], b"87cUR D]i,\"z", b"87cURD]", b"87", b""] {
        let stream = stream(&["ASCII85Decode"], None, data.to_vec());
        let read = stream.decompressed_content().map_or(0, |read| read.len());
        assert!(ascii85_size(data) >= read as u64, "{data:?}: {read}");
    }
    assert_eq!(ascii85_size(b"zz~>zz"), 8);
    assert_eq!(ascii85_size(b"87cUR D]i,\"z"), 12);
}

#[test]
fn lzw_gives_the_size_lopdf_unpacks_to() {
    for (early, change) in [(1, None), (0, Some(0))] {
        for data in [varied(), vec![b'a'; 300_000]] {
            let params = change.map(|n: i64| lopdf::dictionary! { "EarlyChange" => n });
            let stream = stream(&["LZWDecode"], params, lzw(&data, early));
            assert_eq!(stream.decompressed_content().unwrap(), data, "the encoder");
            let size = data.len() as u64;
            assert_eq!(unpacked_size(&stream, size), Ok(size));
            assert_eq!(unpacked_size(&stream, size - 1), Err(TooLarge));
        }
    }
}

#[test]
fn a_predictor_row_beyond_the_limit_is_refused() {
    let params = |columns: i64| lopdf::dictionary! { "Predictor" => 12, "Columns" => columns };
    let with = |columns| stream(&["FlateDecode"], Some(params(columns)), deflated(b"\0abcd"));
    assert!(unpacked_size(&with(4), 1000).is_ok());
    assert_eq!(unpacked_size(&with(i64::MAX), 1000), Err(TooLarge));
}
