//! The license rule for disclosure (FR-076, FR-077): an archived copy or a quote is withheld only
//! when the source's license is known and forbids it. An unknown license blocks nothing, is
//! stated as unknown and counted, and is never replaced by an assumed one. The same rule serves
//! packages, agent responses and training exports.

/// What a known license allows and asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownLicense {
    pub name: String,
    /// Redistribution of the archived copy.
    pub allows_redistribution: bool,
    /// Quoting an excerpt.
    pub allows_quotation: bool,
    pub requires_attribution: bool,
    pub requires_share_alike: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LicenseStatus {
    Known(KnownLicense),
    Unknown,
}

impl LicenseStatus {
    /// The license as it is stated to the reader: its name, or `unknown`.
    pub fn statement(&self) -> &str {
        match self {
            LicenseStatus::Known(license) => &license.name,
            LicenseStatus::Unknown => "unknown",
        }
    }
}

/// The archived copy may leave unless a known license forbids redistribution.
pub fn may_share_archived_copy(status: &LicenseStatus) -> bool {
    match status {
        LicenseStatus::Known(license) => license.allows_redistribution,
        LicenseStatus::Unknown => true,
    }
}

/// A quote may leave unless a known license forbids quotation.
pub fn may_share_excerpt(status: &LicenseStatus) -> bool {
    match status {
        LicenseStatus::Known(license) => license.allows_quotation,
        LicenseStatus::Unknown => true,
    }
}

/// A claim's excerpt may leave when none of the sources of its quotes forbids it.
pub fn claim_may_share_excerpt(quote_sources: &[LicenseStatus]) -> bool {
    quote_sources.iter().all(may_share_excerpt)
}

/// What a disclosure has to carry along for one source.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Obligations {
    pub license: Option<String>,
    pub attribution: bool,
    pub share_alike: bool,
}

pub fn obligations(status: &LicenseStatus) -> Obligations {
    match status {
        LicenseStatus::Known(license) => Obligations {
            license: Some(license.name.clone()),
            attribution: license.requires_attribution,
            share_alike: license.requires_share_alike,
        },
        LicenseStatus::Unknown => Obligations::default(),
    }
}

/// The figures an export summary shows before anything is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Summary {
    pub items: usize,
    pub unknown_license: usize,
    pub copies_withheld: usize,
    pub excerpts_withheld: usize,
    pub attribution_required: usize,
    pub share_alike: usize,
}

impl Summary {
    /// One license status per item that would be included.
    pub fn of(items: &[LicenseStatus]) -> Self {
        let mut summary = Summary {
            items: items.len(),
            ..Summary::default()
        };
        for status in items {
            let duty = obligations(status);
            summary.unknown_license += usize::from(*status == LicenseStatus::Unknown);
            summary.copies_withheld += usize::from(!may_share_archived_copy(status));
            summary.excerpts_withheld += usize::from(!may_share_excerpt(status));
            summary.attribution_required += usize::from(duty.attribution);
            summary.share_alike += usize::from(duty.share_alike);
        }
        summary
    }
}

#[cfg(test)]
#[path = "license_tests.rs"]
mod license_tests;
