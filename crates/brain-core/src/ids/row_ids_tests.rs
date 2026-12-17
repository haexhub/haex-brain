use super::*;

fn page(n: u128) -> PageId {
    PageId::from_uuid(Uuid::from_u128(n))
}

#[test]
fn a_row_id_is_the_table_kind_over_the_stored_key_columns() {
    let (from, to) = (page(1), page(2));
    let stored = [from.to_string(), to.to_string()];
    let expected = derive_id("page_link", &[stored[0].as_bytes(), stored[1].as_bytes()]);
    assert_eq!(derive_page_link_id(from, to), expected);
    // Golden vector: stored rows keep their ids, so the derivation never changes.
    assert_eq!(expected.to_string(), "2462c74c-d397-56a9-8c02-bb4e54538185");
}

#[test]
fn the_order_of_the_key_and_the_table_both_matter() {
    let (a, b) = (page(1), page(2));
    assert_ne!(derive_page_link_id(a, b), derive_page_link_id(b, a));
    let (claim, frame) = (ClaimId::from_uuid(Uuid::from_u128(1)), page(2));
    let other = ClaimId::from_uuid(Uuid::from_u128(2));
    assert_ne!(
        derive_claim_frame_id(claim, frame),
        derive_claim_derivation_id(claim, other)
    );
}

#[test]
fn text_keys_derive_from_the_text_as_stored() {
    let hash = BlobId::of(b"abc");
    assert_eq!(
        derive_archive_location_report_id(&hash, "device"),
        derive_id(
            "archive_location_report",
            &[hash.as_str().as_bytes(), b"device"]
        )
    );
    assert_ne!(
        derive_removed_content_blob_id("r1", &hash),
        derive_removed_content_blob_id("r2", &hash)
    );
}
