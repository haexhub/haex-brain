use brain_core::package::license::{obligations, LicenseStatus};

use super::*;

fn known(statement: &str) -> KnownLicense {
    match license_from_statement(statement) {
        LicenseStatus::Known(license) => license,
        LicenseStatus::Unknown => panic!("expected a known license in {statement:?}"),
    }
}

fn is_unknown(statement: &str) -> bool {
    license_from_statement(statement) == LicenseStatus::Unknown
}

#[test]
fn nothing_stated_is_unknown() {
    assert!(is_unknown(""));
    assert!(is_unknown("   "));
    assert!(is_unknown("Welcome to our page about black holes."));
}

#[test]
fn an_english_creative_commons_statement_is_read_with_its_obligations() {
    let license = known(
        "Text is available under the Creative Commons Attribution-ShareAlike 4.0 License; \
         additional terms may apply.",
    );
    assert_eq!(license.name, "CC BY-SA 4.0");
    assert!(license.allows_redistribution);
    assert!(license.allows_quotation);
    assert!(license.requires_attribution);
    assert!(license.requires_share_alike);
}

#[test]
fn a_german_creative_commons_statement_is_read_with_its_obligations() {
    let license = known(
        "Der Text ist unter der Lizenz „Creative-Commons Namensnennung – Weitergabe unter \
         gleichen Bedingungen 4.0 International“ verfügbar.",
    );
    assert_eq!(license.name, "CC BY-SA 4.0");
    assert!(license.requires_attribution);
    assert!(license.requires_share_alike);
}

#[test]
fn german_non_commercial_and_no_derivatives_terms_are_read() {
    let license = known("Lizenz: Creative Commons Namensnennung - Nicht kommerziell - Keine Bearbeitungen 3.0 Deutschland");
    assert_eq!(license.name, "CC BY-NC-ND 3.0");
    assert!(license.requires_attribution);
    assert!(!license.requires_share_alike);
}

#[test]
fn short_forms_and_spdx_identifiers_of_creative_commons_agree() {
    assert_eq!(known("Licensed CC BY 4.0").name, "CC BY 4.0");
    assert_eq!(known("CC-BY-SA-2.5").name, "CC BY-SA 2.5");
    assert_eq!(known("cc by-nc-sa 4.0").name, "CC BY-NC-SA 4.0");
    let without_version =
        known("This work is licensed under a Creative Commons Attribution license.");
    assert_eq!(without_version.name, "CC BY");
    assert!(!without_version.requires_share_alike);
}

#[test]
fn cc0_and_public_domain_dedications_need_no_attribution() {
    for statement in [
        "All structured data is available under CC0.",
        "Creative Commons Zero 1.0",
        "CC0-1.0",
    ] {
        let license = known(statement);
        assert_eq!(license.name, "CC0 1.0", "{statement}");
        assert!(license.allows_redistribution);
        assert!(!license.requires_attribution);
        assert!(!license.requires_share_alike);
    }
}

#[test]
fn spdx_identifiers_of_software_licenses_are_read() {
    let mit = known("// SPDX-License-Identifier: MIT\nfn main() {}");
    assert_eq!(mit.name, "MIT");
    assert!(mit.requires_attribution);
    assert!(!mit.requires_share_alike);
    let gpl = known("SPDX-License-Identifier: GPL-3.0-or-later");
    assert_eq!(gpl.name, "GPL-3.0-or-later");
    assert!(gpl.requires_share_alike);
    assert_eq!(known("Apache-2.0").name, "Apache-2.0");
    assert_eq!(known("SPDX-License-Identifier: mpl-2.0").name, "MPL-2.0");
}

#[test]
fn license_names_in_english_and_german_are_read() {
    assert_eq!(
        known("The MIT License (MIT)\n\nCopyright (c) 2024").name,
        "MIT"
    );
    assert_eq!(known("Veröffentlicht unter der MIT-Lizenz.").name, "MIT");
    assert_eq!(
        known("Licensed under the Apache License, Version 2.0").name,
        "Apache-2.0"
    );
    assert_eq!(
        known("Lizenziert unter der Apache-Lizenz, Version 2.0").name,
        "Apache-2.0"
    );
}

#[test]
fn the_german_word_mit_is_not_a_license() {
    assert!(is_unknown(
        "Ein Artikel mit vielen Bildern, mit Liebe geschrieben."
    ));
    assert!(is_unknown("mit"));
}

#[test]
fn all_rights_reserved_forbids_redistribution_but_not_quotation() {
    for statement in [
        "© 2024 Example Ltd. All rights reserved.",
        "© 2024 Beispiel GmbH. Alle Rechte vorbehalten.",
    ] {
        let license = known(statement);
        assert_eq!(license.name, "all rights reserved", "{statement}");
        assert!(!license.allows_redistribution);
        assert!(license.allows_quotation);
        assert!(!license.requires_share_alike);
    }
}

#[test]
fn conflicting_statements_are_unknown_rather_than_guessed() {
    assert!(is_unknown(
        "Content under CC BY-SA 4.0. © 2024 Example. All rights reserved."
    ));
    assert!(is_unknown("SPDX-License-Identifier: MIT OR Apache-2.0"));
    assert!(is_unknown("Licensed under CC BY 4.0 and CC BY-SA 4.0"));
}

#[test]
fn the_same_license_stated_twice_is_still_known() {
    let license = known(
        "CC BY-SA 4.0 — Creative Commons Attribution-ShareAlike 4.0 International (CC BY-SA 4.0)",
    );
    assert_eq!(license.name, "CC BY-SA 4.0");
}

#[test]
fn unlisted_or_malformed_identifiers_are_unknown() {
    assert!(is_unknown(
        "SPDX-License-Identifier: LicenseRef-Proprietary"
    ));
    assert!(is_unknown(
        "Creative Commons Attribution-ShareAlike-NoDerivatives 4.0"
    ));
    assert!(is_unknown("Creative Commons"));
}

#[test]
fn obligations_of_a_read_license_reach_the_shared_rule() {
    let status = license_from_statement("CC BY-SA 4.0");
    let duty = obligations(&status);
    assert_eq!(duty.license.as_deref(), Some("CC BY-SA 4.0"));
    assert!(duty.attribution);
    assert!(duty.share_alike);
}
