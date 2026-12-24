use super::{check, MAX_DEPTH};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};

/// A document whose page draws form 0; `forms` gives the content and the forms each one names
/// `X`, by index. `with_resources` leaves the names to the page when false.
fn document(forms: &[(&str, usize)], with_resources: bool) -> (Document, ObjectId) {
    let mut doc = Document::with_version("1.5");
    let ids: Vec<ObjectId> = forms.iter().map(|_| doc.new_object_id()).collect();
    let naming = |index: usize| -> Dictionary {
        dictionary! { "XObject" => dictionary! { "X" => ids[index] } }
    };
    for (index, (content, next)) in forms.iter().enumerate() {
        let mut dict = dictionary! { "Type" => "XObject", "Subtype" => "Form" };
        if with_resources {
            dict.set("Resources", naming(*next));
        }
        let form = Stream::new(dict, content.as_bytes().to_vec());
        doc.objects.insert(ids[index], Object::Stream(form));
    }
    let content = doc.add_object(Stream::new(dictionary! {}, b"/X Do".to_vec()));
    let page = doc.add_object(dictionary! {
        "Type" => "Page",
        "Contents" => content,
        "Resources" => naming(0),
    });
    (doc, page)
}

fn chain(length: usize, content: &'static str) -> Vec<(&'static str, usize)> {
    let mut forms: Vec<_> = (0..length - 1).map(|index| (content, index + 1)).collect();
    forms.push(("q Q", 0));
    forms
}

#[test]
fn a_form_that_draws_itself_is_refused() {
    for with_resources in [true, false] {
        let (doc, page) = document(&[("/X Do", 0)], with_resources);
        assert!(check(&doc, &[page]).unwrap_err().contains("nested"));
    }
    let (doc, page) = document(&[("/X Do", 1), ("/X Do", 0)], true);
    assert!(check(&doc, &[page]).is_err(), "a circle of two");
}

#[test]
fn a_form_whose_resources_name_it_without_drawing_it_is_no_circle() {
    let (doc, page) = document(&[("q Q", 0)], true);
    assert_eq!(check(&doc, &[page]), Ok(()));
}

#[test]
fn nesting_is_allowed_up_to_the_limit() {
    let (doc, page) = document(&chain(MAX_DEPTH, "/X Do"), true);
    assert_eq!(check(&doc, &[page]), Ok(()));
    let (doc, page) = document(&chain(MAX_DEPTH + 1, "/X Do"), true);
    assert!(check(&doc, &[page]).is_err());
}

#[test]
fn a_known_form_counts_with_its_depth_when_it_is_met_deeper() {
    // Page 1 draws the lower half of the chain first, so page 2 finds it already measured.
    let (mut doc, page) = document(&chain(MAX_DEPTH + 1, "/X Do"), true);
    let names = doc.get_dictionary(page).unwrap().get(b"Resources").unwrap();
    let first = names.as_dict().unwrap().get(b"XObject").unwrap();
    let first = first.as_dict().unwrap().get(b"X").unwrap();
    let middle: ObjectId = (first.as_reference().unwrap().0 + 16, 0);
    let content = doc.add_object(Stream::new(dictionary! {}, b"/X Do".to_vec()));
    let lower = doc.add_object(dictionary! {
        "Type" => "Page",
        "Contents" => content,
        "Resources" => dictionary! { "XObject" => dictionary! { "X" => middle } },
    });
    assert_eq!(check(&doc, &[lower]), Ok(()));
    assert!(check(&doc, &[lower, page]).is_err());
}

#[test]
fn forms_that_double_at_every_level_are_refused_at_once() {
    let (doc, page) = document(&chain(30, "/X Do /X Do"), true);
    assert!(check(&doc, &[page]).unwrap_err().contains("too many times"));
}

#[test]
fn a_page_tree_that_runs_in_a_circle_is_refused() {
    let (mut doc, page) = document(&[("q Q", 0)], true);
    let dict = doc.get_object_mut(page).unwrap().as_dict_mut().unwrap();
    dict.set("Parent", page);
    assert!(check(&doc, &[page]).unwrap_err().contains("circle"));
}
