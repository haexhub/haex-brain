//! A guard in front of `pdf-extract` 0.12, which follows every form XObject a page draws by
//! recursion and without a limit. A form that draws itself ends the process with a stack
//! overflow, which cannot be caught, and forms that each draw the next one twice never finish.
//! [`check`] walks what the extractor would walk, reading every form once, and refuses such a
//! file before the extraction starts.

use std::collections::{HashMap, HashSet};

use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};

#[cfg(test)]
#[path = "pdf_forms_tests.rs"]
mod pdf_forms_tests;

/// How deep forms may be nested. Real documents stay below ten.
const MAX_DEPTH: usize = 32;
/// How many operations all pages may run inside forms, repetitions counted.
const MAX_OPERATIONS: u64 = 50_000_000;

/// What drawing a stream leads to.
#[derive(Debug, Clone, Copy, Default)]
struct Cost {
    /// Levels of forms, the stream itself included.
    depth: usize,
    operations: u64,
}

struct Walk<'a> {
    doc: &'a Document,
    /// The cost of each form with the resources it runs with. A form without resources of its
    /// own takes those of the stream that draws it.
    known: HashMap<(*const Stream, *const Dictionary), Cost>,
}

/// Why the forms of `pages` cannot be followed, or `Ok`.
pub fn check(doc: &Document, pages: &[ObjectId]) -> Result<(), &'static str> {
    let empty = Dictionary::new();
    let mut walk = Walk {
        doc,
        known: HashMap::new(),
    };
    let mut operations: u64 = 0;
    for page in pages {
        let resources = page_resources(doc, *page)?.unwrap_or(&empty);
        // A page the extractor cannot read fails there, with its own reason.
        let Ok(content) = doc.get_page_content(*page) else {
            continue;
        };
        operations = operations.saturating_add(walk.cost(&content, resources, 0)?.operations);
        if operations > MAX_OPERATIONS {
            return Err("its form XObjects are drawn too many times");
        }
    }
    Ok(())
}

/// The resources of the page or of the nearest node above it that has some. The extractor follows
/// `Parent` in the same way and would never return from a circle.
fn page_resources(doc: &Document, page: ObjectId) -> Result<Option<&Dictionary>, &'static str> {
    let mut seen = HashSet::new();
    let mut found = None;
    let mut next = Some(page);
    while let Some(id) = next {
        if !seen.insert(id) {
            return Err("its page tree runs in a circle");
        }
        let Ok(node) = doc.get_dictionary(id) else {
            break;
        };
        found = found.or_else(|| dictionary(doc, node, b"Resources"));
        next = node.get(b"Parent").and_then(Object::as_reference).ok();
    }
    Ok(found)
}

fn entry<'a>(doc: &'a Document, dict: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
    Some(doc.dereference(dict.get(key).ok()?).ok()?.1)
}

fn dictionary<'a>(doc: &'a Document, dict: &'a Dictionary, key: &[u8]) -> Option<&'a Dictionary> {
    entry(doc, dict, key)?.as_dict().ok()
}

impl<'a> Walk<'a> {
    /// The cost of running `content`, `depth` forms deep. Names that lead nowhere cost nothing:
    /// the extractor fails on them itself.
    fn cost(
        &mut self,
        content: &[u8],
        resources: &'a Dictionary,
        depth: usize,
    ) -> Result<Cost, &'static str> {
        let mut total = Cost::default();
        let Ok(content) = Content::decode(content) else {
            return Ok(total);
        };
        if depth > 0 {
            total.operations = content.operations.len() as u64;
        }
        let forms = dictionary(self.doc, resources, b"XObject");
        for operation in content.operations.iter().filter(|op| op.operator == "Do") {
            let name = operation.operands.first().and_then(|o| o.as_name().ok());
            let form = forms
                .zip(name)
                .and_then(|(forms, name)| entry(self.doc, forms, name)?.as_stream().ok());
            let Some(form) = form else { continue };
            let resources = dictionary(self.doc, &form.dict, b"Resources").unwrap_or(resources);
            let key = (std::ptr::from_ref(form), std::ptr::from_ref(resources));
            let cost = match self.known.get(&key) {
                Some(cost) => *cost,
                None if depth >= MAX_DEPTH => return Err("its form XObjects are nested too deep"),
                None => {
                    let content = form
                        .decompressed_content()
                        .unwrap_or_else(|_| form.content.clone());
                    let cost = self.cost(&content, resources, depth + 1)?;
                    self.known.insert(key, cost);
                    cost
                }
            };
            total.depth = total.depth.max(cost.depth + 1);
            total.operations = total.operations.saturating_add(cost.operations);
            if depth + total.depth > MAX_DEPTH {
                return Err("its form XObjects are nested too deep");
            }
        }
        Ok(total)
    }
}
