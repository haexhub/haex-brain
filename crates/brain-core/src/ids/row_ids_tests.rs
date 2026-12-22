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

fn version(n: u128) -> PageVersionId {
    PageVersionId::from_uuid(Uuid::from_u128(n))
}

#[test]
fn a_page_version_row_derives_from_its_stored_key_columns() {
    let (v, p) = (version(1), version(2));
    assert_eq!(
        derive_page_version_parent_id(v, p),
        derive_id(
            "page_version_parent",
            &[v.to_string().as_bytes(), p.to_string().as_bytes()]
        )
    );
    let (page, claim) = (page(3), ClaimId::from_uuid(Uuid::from_u128(4)));
    assert_eq!(
        derive_page_version_link_id(v, page, "Section", "", true),
        derive_id(
            "page_version_link",
            &[
                v.to_string().as_bytes(),
                page.to_string().as_bytes(),
                b"Section",
                b"",
                b"1"
            ]
        )
    );
    assert_eq!(
        derive_page_version_claim_ref_id(v, claim, false),
        derive_id(
            "page_version_claim_ref",
            &[v.to_string().as_bytes(), claim.to_string().as_bytes(), b"0"]
        )
    );
    assert_eq!(
        derive_page_version_tag_id(v, "physik"),
        derive_id("page_version_tag", &[v.to_string().as_bytes(), b"physik"])
    );
    assert_eq!(
        derive_page_version_property_id(v, "status", 2),
        derive_id(
            "page_version_property",
            &[v.to_string().as_bytes(), b"status", b"2"]
        )
    );
}

#[test]
fn a_page_version_row_id_is_the_same_on_every_device() {
    // Golden vectors: stored rows keep their ids, so the derivation never changes.
    assert_eq!(
        derive_page_version_tag_id(version(1), "physik").to_string(),
        "7de40a51-554f-59f8-b815-7f458e9bbc1a"
    );
    assert_eq!(
        derive_page_version_link_id(version(1), page(2), "", "", false).to_string(),
        "773dba23-d3df-5a26-8fcb-d7a91ef11ee8"
    );
}

#[test]
fn every_column_of_a_page_version_row_changes_its_id() {
    let (v, w, target) = (version(1), version(2), page(3));
    let base = derive_page_version_link_id(v, target, "H", "A", false);
    for other in [
        derive_page_version_link_id(w, target, "H", "A", false),
        derive_page_version_link_id(v, page(4), "H", "A", false),
        derive_page_version_link_id(v, target, "h", "A", false),
        derive_page_version_link_id(v, target, "H", "a", false),
        derive_page_version_link_id(v, target, "H", "A", true),
    ] {
        assert_ne!(base, other);
    }
    assert_ne!(
        derive_page_version_property_id(v, "k", 0),
        derive_page_version_property_id(v, "k", 1)
    );
    assert_ne!(
        derive_page_version_tag_id(v, "a"),
        derive_page_version_tag_id(w, "a")
    );
    assert_ne!(
        derive_page_version_parent_id(v, w),
        derive_page_version_parent_id(w, v)
    );
}

#[test]
fn a_heading_and_an_alias_are_not_exchangeable_in_a_link_id() {
    let (v, target) = (version(1), page(2));
    assert_ne!(
        derive_page_version_link_id(v, target, "x", "", false),
        derive_page_version_link_id(v, target, "", "x", false)
    );
}
