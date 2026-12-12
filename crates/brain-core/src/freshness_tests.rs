use super::*;
use crate::claim::ClaimType;
use crate::ports::Timestamp;

const DAY: i64 = 86_400;

fn at(days: i64) -> Timestamp {
    Timestamp::from_unix_seconds(days * DAY)
}

fn policy() -> FreshnessPolicy {
    FreshnessPolicy::builtin().expect("builtin policy loads")
}

fn basis(ty: ClaimType, confirmed_days: i64) -> Basis {
    Basis {
        ty,
        valid_to: None,
        confirmed_at: at(confirmed_days),
    }
}

#[test]
fn definitions_and_formulas_do_not_expire_by_age() {
    let policy = policy();
    let settings = Settings::default();
    for ty in [ClaimType::Definition, ClaimType::Formula] {
        assert_eq!(policy.validity_days(ty, &settings), None, "{ty:?}");
        assert_eq!(
            policy.assess(&settings, &basis(ty, 0), at(100_000)),
            Freshness::Fresh { until: None }
        );
    }
}

#[test]
fn every_other_type_has_a_recorded_default() {
    let policy = policy();
    let settings = Settings::default();
    for ty in ClaimType::ALL {
        if matches!(ty, ClaimType::Definition | ClaimType::Formula) {
            continue;
        }
        let days = policy.validity_days(ty, &settings);
        assert!(days.is_some_and(|d| d > 0), "{ty:?} has a default");
    }
}

#[test]
fn a_claim_is_fresh_until_its_validity_has_passed() {
    let policy = policy();
    let settings = Settings::default();
    let days = i64::from(
        policy
            .validity_days(ClaimType::SoftwareBehaviour, &settings)
            .unwrap(),
    );
    let claim = basis(ClaimType::SoftwareBehaviour, 10);
    assert_eq!(
        policy.assess(&settings, &claim, at(10 + days)),
        Freshness::Fresh {
            until: Some(at(10 + days))
        },
        "on the last day it is still fresh"
    );
    let expired = policy.assess(&settings, &claim, at(10 + days + 1));
    assert_eq!(
        expired,
        Freshness::Expired {
            since: at(10 + days)
        }
    );
    assert!(expired.is_expired());
    assert!(!Freshness::Fresh { until: None }.is_expired());
}

#[test]
fn a_revalidation_restarts_the_clock() {
    let policy = policy();
    let settings = Settings::default();
    let old = basis(ClaimType::Procedure, 0);
    let now = at(10_000);
    assert!(policy.assess(&settings, &old, now).is_expired());
    let revalidated = Basis {
        confirmed_at: at(9_990),
        ..old
    };
    assert!(!policy.assess(&settings, &revalidated, now).is_expired());
}

#[test]
fn the_settings_replace_the_default_for_one_type_only() {
    let policy = policy();
    let mut settings = Settings::default();
    settings.freshness.insert(ClaimType::MeasuredValue, 10);
    assert_eq!(
        policy.validity_days(ClaimType::MeasuredValue, &settings),
        Some(10)
    );
    assert_eq!(
        policy.validity_days(ClaimType::Event, &settings),
        policy.validity_days(ClaimType::Event, &Settings::default())
    );
    let claim = basis(ClaimType::MeasuredValue, 0);
    assert!(!policy.assess(&settings, &claim, at(10)).is_expired());
    assert!(policy.assess(&settings, &claim, at(11)).is_expired());
}

#[test]
fn the_user_can_give_a_definition_a_validity() {
    let mut settings = Settings::default();
    settings.freshness.insert(ClaimType::Definition, 30);
    assert!(policy()
        .assess(&settings, &basis(ClaimType::Definition, 0), at(31))
        .is_expired());
}

#[test]
fn an_explicit_end_of_validity_decides_over_the_age() {
    let policy = policy();
    let settings = Settings::default();
    let ended = Basis {
        valid_to: Some(at(50)),
        ..basis(ClaimType::Definition, 0)
    };
    assert_eq!(
        policy.assess(&settings, &ended, at(51)),
        Freshness::Expired { since: at(50) }
    );
    assert_eq!(
        policy.assess(&settings, &ended, at(50)),
        Freshness::Fresh {
            until: Some(at(50))
        }
    );

    // Recorded long ago, but valid to a date in the future: not expired by age.
    let long = Basis {
        valid_to: Some(at(100_000)),
        ..basis(ClaimType::MeasuredValue, 0)
    };
    assert!(!policy.assess(&settings, &long, at(5_000)).is_expired());
}

#[test]
fn the_policy_file_is_validated() {
    FreshnessPolicy::from_toml("[validity_days]\nmeasured_value = 1\nevent = 1\nsoftware_behaviour = 1\nprocedure = 1\nassessment = 1\nopinion = 1\n").unwrap();
    for bad in [
        "[validity_days]\nmeasured_value = 0\nevent = 1\nsoftware_behaviour = 1\nprocedure = 1\nassessment = 1\nopinion = 1\n",
        "[validity_days]\nmeasured_value = 1\n",
        "[validity_days]\ndefinition = 5\nmeasured_value = 1\nevent = 1\nsoftware_behaviour = 1\nprocedure = 1\nassessment = 1\nopinion = 1\n",
        "[validity_days]\nrumour = 5\n",
        "nonsense",
    ] {
        assert!(FreshnessPolicy::from_toml(bad).is_err(), "{bad}");
    }
}

#[test]
fn an_expiry_beyond_the_timestamp_range_saturates_instead_of_overflowing() {
    let policy = policy();
    let mut settings = Settings::default();
    settings.freshness.insert(ClaimType::Event, 1);
    let basis = Basis {
        ty: ClaimType::Event,
        valid_to: None,
        confirmed_at: Timestamp::from_unix_seconds(i64::MAX),
    };
    let max = Timestamp::from_unix_seconds(i64::MAX);
    assert_eq!(
        policy.assess(&settings, &basis, max),
        Freshness::Fresh { until: Some(max) }
    );
    let earlier = Timestamp::from_unix_seconds(i64::MAX - DAY);
    assert_eq!(
        policy.assess(&settings, &basis, earlier),
        Freshness::Fresh { until: Some(max) }
    );
}
