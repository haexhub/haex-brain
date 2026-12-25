//! How large a PDF stream gets when `lopdf` 0.42 unpacks it, measured without keeping the result.
//! `lopdf` unpacks into memory without a limit, and a small stream can grow a thousandfold.

use std::borrow::Cow;
use std::io::Read;

use flate2::read::{DeflateDecoder, ZlibDecoder};
use lopdf::{Dictionary, Object, Stream};

#[cfg(test)]
#[path = "pdf_unpack_tests.rs"]
mod pdf_unpack_tests;

/// The stream unpacks to more than the limit it was measured against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooLarge;

/// The size of the largest stage of unpacking `stream`, the filters taken as
/// `Stream::decompressed_content` takes them.
pub fn unpacked_size(stream: &Stream, limit: u64) -> Result<u64, TooLarge> {
    let within = |size: u64| {
        if size > limit {
            Err(TooLarge)
        } else {
            Ok(size)
        }
    };
    let mut data = Cow::Borrowed(stream.content.as_slice());
    let mut largest = within(data.len() as u64)?;
    let Ok(filters) = stream.filters() else {
        return Ok(largest);
    };
    let params = stream.dict.get(b"DecodeParms").and_then(Object::as_dict);
    let params = params.ok();
    if params.is_some_and(|params| row_size(params) > limit) {
        return Err(TooLarge);
    }
    for (index, filter) in filters.iter().enumerate() {
        let last = index + 1 == filters.len();
        let size = match *filter {
            b"FlateDecode" => inflated_size(&data, limit)?,
            b"LZWDecode" => lzw_size(&data, early_change(params), limit)?,
            b"ASCII85Decode" => within(ascii85_size(&data))?,
            // lopdf gives up here.
            _ => break,
        };
        largest = largest.max(size);
        if !last || *filter == b"ASCII85Decode" {
            let mut stage = Stream::new(Dictionary::new(), data.into_owned());
            stage.dict.set("Filter", Object::Name(filter.to_vec()));
            if let Some(params) = params {
                stage.dict.set("DecodeParms", params.clone());
            }
            let Ok(unpacked) = stage.decompressed_content() else {
                break;
            };
            largest = largest.max(within(unpacked.len() as u64)?);
            data = Cow::Owned(unpacked);
        }
    }
    Ok(largest)
}

/// The bytes lopdf reserves for one row when a PNG predictor is undone.
fn row_size(params: &Dictionary) -> u64 {
    let number = |key: &[u8]| params.get(key).and_then(Object::as_i64);
    let at_least = |key: &[u8], least: u64| {
        number(key).map_or(least, |n| u64::try_from(n).unwrap_or(0).max(least))
    };
    if !matches!(number(b"Predictor"), Ok(10..=15)) {
        return 0;
    }
    at_least(b"Columns", 1)
        .saturating_mul(at_least(b"Colors", 1))
        .saturating_mul(at_least(b"BitsPerComponent", 8))
        / 8
}

fn early_change(params: Option<&Dictionary>) -> bool {
    params
        .and_then(|params| params.get(b"EarlyChange").and_then(Object::as_i64).ok())
        .is_none_or(|value| value != 0)
}

/// The most ASCII85 data can give: four bytes for a `z` and for every five other digits.
fn ascii85_size(data: &[u8]) -> u64 {
    let (mut zeros, mut digits) = (0, 0_u64);
    for byte in data.iter().take_while(|byte| **byte != b'~') {
        match byte {
            b'z' => zeros += 1,
            byte if byte.is_ascii_whitespace() => {}
            _ => digits += 1,
        }
    }
    (zeros + digits / 5) * 4 + (digits % 5).saturating_sub(1)
}

/// The size of `data` after inflating, and as raw deflate when the zlib reading gives nothing.
fn inflated_size(data: &[u8], limit: u64) -> Result<u64, TooLarge> {
    let (size, failed) = read_size(ZlibDecoder::new(data), limit)?;
    if failed && size == 0 && data.len() > 2 {
        return Ok(read_size(DeflateDecoder::new(&data[2..]), limit)?.0);
    }
    Ok(size)
}

/// The bytes `source` gives before its end or its first error, and whether it was an error.
fn read_size(mut source: impl Read, limit: u64) -> Result<(u64, bool), TooLarge> {
    let mut buffer = vec![0; 64 * 1024];
    let mut size = 0;
    loop {
        match source.read(&mut buffer) {
            Ok(0) => return Ok((size, false)),
            Ok(read) => size += read as u64,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return Ok((size, true)),
        }
        if size > limit {
            return Err(TooLarge);
        }
    }
}

const CLEAR: usize = 256;
const END: usize = 257;
const TABLE: usize = 4096;

/// The size of LZW data after unpacking. Only the lengths of the table entries are needed.
fn lzw_size(data: &[u8], early_change: bool, limit: u64) -> Result<u64, TooLarge> {
    let early = usize::from(early_change);
    let mut lengths = vec![1_u64; TABLE];
    let (mut next, mut width) = (END + 1, 9);
    let mut previous: Option<usize> = None;
    let (mut bits, mut held) = (0_usize, 0);
    let mut size = 0;
    for byte in data {
        bits = (bits << 8 | usize::from(*byte)) & 0xff_ffff;
        held += 8;
        if held < width {
            continue;
        }
        held -= width;
        let code = bits >> held & ((1 << width) - 1);
        match code {
            CLEAR => {
                (next, width) = (END + 1, 9);
                previous = None;
                continue;
            }
            END => break,
            _ => {}
        }
        if let Some(previous) = previous {
            if next < TABLE {
                lengths[next] = lengths[previous] + 1;
                next += 1;
            }
        }
        if code >= next {
            break;
        }
        size += lengths[code];
        if size > limit {
            return Err(TooLarge);
        }
        previous = Some(code);
        if next + early >= 1 << width && width < 12 {
            width += 1;
        }
    }
    Ok(size)
}
