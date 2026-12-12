use super::*;

fn known(
    name: &str,
    copy: bool,
    quote: bool,
    attribution: bool,
    share_alike: bool,
) -> LicenseStatus {
    LicenseStatus::Known(KnownLicense {
        name: name.to_owned(),
        allows_redistribution: copy,
        allows_quotation: quote,
        requires_attribution: attribution,
        requires_share_alike: share_alike,
    })
}

fn permissive() -> LicenseStatus {
    known("CC-BY-4.0", true, true, true, false)
}

fn share_alike() -> LicenseStatus {
    known("CC-BY-SA-4.0", true, true, true, true)
}

fn no_copy() -> LicenseStatus {
    known("no-redistribution", false, true, false, false)
}

fn no_copy_no_quote() -> LicenseStatus {
    known("all-rights-reserved", false, false, false, false)
}

#[test]
fn an_unknown_license_blocks_nothing() {
    assert!(may_share_archived_copy(&LicenseStatus::Unknown));
    assert!(may_share_excerpt(&LicenseStatus::Unknown));
}

#[test]
fn a_permissive_license_blocks_nothing() {
    assert!(may_share_archived_copy(&permissive()));
    assert!(may_share_excerpt(&permissive()));
}

#[test]
fn a_known_license_that_forbids_redistribution_blocks_the_copy_but_not_the_quote() {
    assert!(!may_share_archived_copy(&no_copy()));
    assert!(may_share_excerpt(&no_copy()));
}

#[test]
fn a_known_license_that_forbids_quotation_blocks_the_quote_too() {
    assert!(!may_share_archived_copy(&no_copy_no_quote()));
    assert!(!may_share_excerpt(&no_copy_no_quote()));
}

#[test]
fn a_claim_may_share_its_excerpt_unless_a_known_license_of_its_quotes_forbids_it() {
    assert!(claim_may_share_excerpt(&[]));
    assert!(claim_may_share_excerpt(&[
        LicenseStatus::Unknown,
        permissive()
    ]));
    assert!(!claim_may_share_excerpt(&[
        permissive(),
        no_copy_no_quote()
    ]));
    assert!(claim_may_share_excerpt(&[permissive(), no_copy()]));
}

#[test]
fn the_obligations_of_a_known_license_are_carried_and_unknown_has_none() {
    let by = obligations(&permissive());
    assert_eq!(by.license.as_deref(), Some("CC-BY-4.0"));
    assert!(by.attribution && !by.share_alike);
    let sa = obligations(&share_alike());
    assert!(sa.attribution && sa.share_alike);
    let none = obligations(&LicenseStatus::Unknown);
    assert_eq!(none, Obligations::default());
    assert_eq!(none.license, None);
}

#[test]
fn the_license_is_stated_and_never_assumed() {
    assert_eq!(permissive().statement(), "CC-BY-4.0");
    assert_eq!(LicenseStatus::Unknown.statement(), "unknown");
}

#[test]
fn the_summary_counts_unknown_licenses_and_what_is_withheld() {
    let items = [
        LicenseStatus::Unknown,
        LicenseStatus::Unknown,
        permissive(),
        share_alike(),
        no_copy(),
        no_copy_no_quote(),
    ];
    let summary = Summary::of(&items);
    assert_eq!(summary.items, 6);
    assert_eq!(summary.unknown_license, 2);
    assert_eq!(summary.copies_withheld, 2);
    assert_eq!(summary.excerpts_withheld, 1);
    assert_eq!(summary.attribution_required, 2);
    assert_eq!(summary.share_alike, 1);
}

#[test]
fn items_with_an_unknown_license_are_included_and_counted_not_dropped() {
    let summary = Summary::of(&[LicenseStatus::Unknown]);
    assert_eq!(summary.unknown_license, 1);
    assert_eq!(summary.copies_withheld, 0);
    assert_eq!(summary.excerpts_withheld, 0);
}

#[test]
fn an_empty_selection_has_an_empty_summary() {
    assert_eq!(Summary::of(&[]), Summary::default());
}
