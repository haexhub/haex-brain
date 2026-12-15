use uuid::Uuid;

use crate::actor::{AccessLevel, Actor};
use crate::claim::{ClaimClass, ClaimKind, ClaimStatus, ClaimType, FactRelease};
use crate::error::{IntakeError, QuoteError};
use crate::ids::{ModelIdentityId, QuoteId};
use crate::intake::test_helpers_tests::*;
use crate::intake::*;
use crate::ports::Timestamp;
use crate::validate::ValidationFailure;

// The way through

#[test]
fn a_structured_claim_with_a_verified_quote_passes_every_check() {
    let proposal = run(good());
    assert_eq!(proposal.stage(), Stage::Checked);
    let checks = proposal.checks();
    assert_eq!(checks.source, Check::Passed);
    assert_eq!(checks.quote, Check::Passed);
    assert_eq!(checks.validation, Check::Passed);
    assert_eq!(checks.duplicate, Check::Passed);
    assert_eq!(checks.frame, Check::Passed);
    assert!(proposal.rejection().is_none());

    let checked = proposal.checked().unwrap();
    let Disposition::NewClaim(claim) = &checked.disposition else {
        panic!("a new claim is expected");
    };
    assert_eq!(claim.id, claim_id(100));
    assert_eq!(claim.page_id, frame(200));
    assert_eq!(claim.class, ClaimClass::Structured);
    assert_eq!(claim.kind, ClaimKind::Fact);
    assert_eq!(claim.fact_release, FactRelease::None);
    assert_eq!(claim.status, ClaimStatus::Proposed);
    assert!(claim.frame_independent && !claim.derived);

    assert_eq!(checked.quotes.len(), 1);
    let accepted = &checked.quotes[0];
    assert_eq!(accepted.source_version, version(1));
    assert_eq!(accepted.verified.exact_text(), QUOTE);
    assert_eq!(accepted.verified.verified_at(), now());
    assert_eq!(accepted.verified.verified_on_device(), "device-a");
    assert_eq!(
        accepted.id,
        QuoteId::derive_in_extraction(&extraction(1), &accepted.verified.normalized_span())
    );
    assert_eq!(
        checked.flags,
        vec![crate::validate::ValidationFlag::NoUncertainty]
    );
}

#[test]
fn the_quote_is_taken_as_written_in_the_source() {
    let loose = format!("  {}  ", QUOTE.replace(' ', "  "));
    let mut d = good();
    d.quotes = vec![quote(&loose)];
    let proposal = run(d);
    assert_eq!(proposal.stage(), Stage::Checked);
    assert_eq!(
        proposal.checked().unwrap().quotes[0].verified.exact_text(),
        QUOTE
    );
}

#[test]
fn stages_have_names() {
    assert_eq!(Stage::Proposed.as_str(), "proposed");
    assert_eq!(Stage::Checked.as_str(), "checked");
    assert_eq!(Stage::Integrated.as_str(), "integrated");
    assert_eq!(Stage::Rejected.as_str(), "rejected");
}

#[test]
fn a_stage_is_parsed_back_from_its_name_only() {
    for stage in [
        Stage::Proposed,
        Stage::Checked,
        Stage::Integrated,
        Stage::Rejected,
    ] {
        assert_eq!(Stage::parse(stage.as_str()), Some(stage));
    }
    assert_eq!(Stage::parse("Checked"), None);
    assert_eq!(Stage::parse("accepted"), None);
}

// Only through the checks

#[test]
fn a_new_proposal_is_proposed_and_cannot_be_integrated() {
    let mut proposal = Proposal::new(good());
    assert_eq!(proposal.stage(), Stage::Proposed);
    assert_eq!(proposal.checks(), &Checks::default());
    let error = proposal.integrate(&Actor::User, now()).unwrap_err();
    assert_eq!(
        error,
        IntakeError::InvalidTransition {
            from: "proposed",
            to: "integrated"
        }
    );
    assert_eq!(proposal.stage(), Stage::Proposed);
}

#[test]
fn the_checks_run_once() {
    let sources = [source(1, SourceOrigin::External)];
    let mut proposal = run(good());
    let error = proposal.run_checks(&context(&sources, &[])).unwrap_err();
    assert_eq!(
        error,
        IntakeError::InvalidTransition {
            from: "checked",
            to: "checked"
        }
    );
}

#[test]
fn a_claim_without_a_quote_cannot_leave_proposed() {
    let mut d = good();
    d.quotes.clear();
    let proposal = run(d);
    assert_eq!(intake_reason(&proposal), &IntakeError::MissingQuote);
    assert_eq!(proposal.checks().source, Check::Failed);
    assert_eq!(proposal.checks().quote, Check::NotRun);
    assert!(proposal.checked().is_none());
}

#[test]
fn a_quote_from_an_unknown_source_version_is_rejected() {
    let mut d = good();
    d.quotes[0].source_version = version(99);
    let proposal = run(d);
    assert_eq!(intake_reason(&proposal), &IntakeError::UnknownSourceVersion);
}

#[test]
fn a_rejection_always_carries_a_reason_to_show() {
    let mut cases = Vec::new();
    let mut no_quote = good();
    no_quote.quotes.clear();
    cases.push(no_quote);
    let mut altered = good();
    altered.quotes = vec![quote("Ein physikalisches Pendel")];
    cases.push(altered);
    cases.push(draft(Content::Structured(pendulum(0.6))));
    let mut no_frame = good();
    no_frame.frame_independent = false;
    cases.push(no_frame);
    for case in cases {
        let proposal = run(case);
        let rejection = rejected_with(&proposal);
        assert!(!rejection.describe().is_empty());
    }
}

// Source

#[test]
fn the_assistants_own_output_is_not_a_source() {
    let sources = [source(1, SourceOrigin::AssistantOutput)];
    let proposal = intake(&context(&sources, &[]), good());
    assert_eq!(
        intake_reason(&proposal),
        &IntakeError::AssistantOutputAsSource
    );
    assert_eq!(proposal.checks().source, Check::Failed);
}

#[test]
fn a_derived_claim_must_name_what_it_was_derived_from() {
    let mut d = good();
    d.derived = true;
    assert_eq!(intake_reason(&run(d)), &IntakeError::DerivationMissing);

    let mut d = good();
    d.derived_from = vec![claim_id(1)];
    assert_eq!(intake_reason(&run(d)), &IntakeError::DerivationNotMarked);

    let mut d = good();
    d.derived = true;
    d.derived_from = vec![claim_id(1), claim_id(2)];
    let proposal = run(d);
    assert_eq!(proposal.stage(), Stage::Checked);
    let Disposition::NewClaim(claim) = &proposal.checked().unwrap().disposition else {
        panic!("a new claim is expected");
    };
    assert!(claim.derived);
}

// Quote

#[test]
fn a_quote_altered_by_one_word_is_not_found() {
    let mut d = good();
    d.quotes = vec![quote(&QUOTE.replace("mathematisches", "physikalisches"))];
    let proposal = run(d);
    let rejection = rejected_with(&proposal);
    assert_eq!(rejection.check, CheckName::Quote);
    assert_eq!(
        rejection.reason,
        Reason::Quote {
            index: 0,
            error: QuoteError::NotFound
        }
    );
    assert_eq!(proposal.checks().source, Check::Passed);
    assert_eq!(proposal.checks().quote, Check::Failed);
    assert_eq!(proposal.checks().validation, Check::NotRun);
    assert!(rejection.describe().contains("quote not found"));
}

#[test]
fn a_quote_in_the_wrong_language_and_an_empty_quote_are_rejected() {
    let mut d = good();
    d.quotes[0].language = "en".into();
    assert!(matches!(
        rejected_with(&run(d)).reason,
        Reason::Quote {
            index: 0,
            error: QuoteError::WrongLanguage { .. }
        }
    ));
    let mut d = good();
    d.quotes = vec![quote("   ")];
    assert!(matches!(
        rejected_with(&run(d)).reason,
        Reason::Quote {
            error: QuoteError::Empty,
            ..
        }
    ));
}

#[test]
fn every_quote_of_a_claim_must_be_found() {
    let mut d = good();
    d.quotes = vec![quote(QUOTE), quote("Nicht im Text")];
    let proposal = run(d);
    assert!(matches!(
        rejected_with(&proposal).reason,
        Reason::Quote { index: 1, .. }
    ));
}

// Type validation

#[test]
fn a_value_the_quote_does_not_support_is_rejected_with_the_failed_checks() {
    let proposal = run(draft(Content::Structured(pendulum(0.6))));
    let rejection = rejected_with(&proposal);
    assert_eq!(rejection.check, CheckName::TypeValidation);
    let Reason::Validation { failures } = &rejection.reason else {
        panic!("validation failures are expected");
    };
    assert_eq!(failures.len(), 1);
    assert!(matches!(
        failures[0][..],
        [ValidationFailure::ValueMismatch { .. }]
    ));
    assert_eq!(proposal.checks().validation, Check::Failed);
    assert_eq!(proposal.checks().duplicate, Check::NotRun);
}

#[test]
fn one_quote_that_supports_the_claim_is_enough_and_only_it_is_attached() {
    let mut d = good();
    d.quotes = vec![quote(SECOND_QUOTE), quote(QUOTE)];
    let proposal = run(d);
    assert_eq!(proposal.stage(), Stage::Checked);
    let quotes = &proposal.checked().unwrap().quotes;
    assert_eq!(quotes.len(), 1);
    assert_eq!(quotes[0].verified.exact_text(), QUOTE);
}

#[test]
fn an_assessment_is_a_position_without_release() {
    let mut d = draft(Content::FreeText("Das Pendel ist schwer.".into()));
    d.ty = ClaimType::Assessment;
    d.quotes = vec![quote(SECOND_QUOTE)];
    let proposal = run(d);
    assert_eq!(proposal.stage(), Stage::Checked);
    let Disposition::NewClaim(claim) = &proposal.checked().unwrap().disposition else {
        panic!("a new claim is expected");
    };
    assert_eq!(claim.kind, ClaimKind::Position);
    assert_eq!(claim.class, ClaimClass::FreeText);
}

// Order of the checks

#[test]
fn the_checks_run_in_a_fixed_order_and_the_first_failure_decides() {
    let mut both = good();
    both.quotes.clear();
    both.frame_independent = false;
    assert_eq!(rejected_with(&run(both)).check, CheckName::Source);

    let mut bad_quote_and_value = draft(Content::Structured(pendulum(0.6)));
    bad_quote_and_value.quotes = vec![quote("Erfunden")];
    assert_eq!(
        rejected_with(&run(bad_quote_and_value)).check,
        CheckName::Quote
    );

    let mut bad_value_and_frame = draft(Content::Structured(pendulum(0.6)));
    bad_value_and_frame.frame_independent = false;
    assert_eq!(
        rejected_with(&run(bad_value_and_frame)).check,
        CheckName::TypeValidation
    );
}

#[test]
fn the_outcome_does_not_depend_on_who_proposes() {
    let actors = [
        Actor::User,
        Actor::Assistant {
            model_identity_id: ModelIdentityId::from_uuid(Uuid::from_u128(5)),
        },
        Actor::agent("helper", AccessLevel::ReadPropose).unwrap(),
    ];
    for make in [good as fn() -> Draft, || {
        draft(Content::Structured(pendulum(0.6)))
    }] {
        let outcomes: Vec<String> = actors
            .iter()
            .map(|actor| {
                let mut d = make();
                d.actor = actor.clone();
                let proposal = run(d);
                format!(
                    "{:?} {:?} {:?}",
                    proposal.stage(),
                    proposal.checks(),
                    proposal.rejection().map(Rejection::describe)
                )
            })
            .collect();
        assert!(
            outcomes.windows(2).all(|pair| pair[0] == pair[1]),
            "{outcomes:?}"
        );
    }
}

#[test]
fn identical_input_gives_an_identical_outcome() {
    let a = run(good());
    let b = run(good());
    assert_eq!(a.stage(), b.stage());
    assert_eq!(a.checks(), b.checks());
    assert_eq!(a.checked(), b.checked());
}

// Integration

#[test]
fn the_user_integrates_a_checked_proposal() {
    let mut proposal = run(good());
    let checked = proposal
        .integrate(&Actor::User, Timestamp::from_unix_seconds(5))
        .unwrap();
    let Disposition::NewClaim(claim) = &checked.disposition else {
        panic!("a new claim is expected");
    };
    assert_eq!(claim.status, ClaimStatus::Integrated);
    assert_eq!(claim.recorded_at, Some(Timestamp::from_unix_seconds(5)));
    assert_eq!(proposal.stage(), Stage::Integrated);
}

#[test]
fn the_assistant_may_integrate_but_another_agent_never_does() {
    let assistant = Actor::Assistant {
        model_identity_id: ModelIdentityId::from_uuid(Uuid::from_u128(5)),
    };
    let mut proposal = run(good());
    proposal.integrate(&assistant, now()).unwrap();
    assert_eq!(proposal.stage(), Stage::Integrated);

    for level in [AccessLevel::Read, AccessLevel::ReadPropose] {
        let agent = Actor::agent("helper", level).unwrap();
        let mut proposal = run(good());
        assert_eq!(
            proposal.integrate(&agent, now()).unwrap_err(),
            IntakeError::IntegrationNotPermitted
        );
        assert_eq!(proposal.stage(), Stage::Checked);
    }
}

#[test]
fn a_support_attachment_integrates_without_a_new_claim() {
    let d = good();
    let known = [existing(&d, 7, true, &[])];
    let mut proposal = run_with(d, &known);
    let checked = proposal.integrate(&Actor::User, now()).unwrap();
    assert_eq!(
        checked.disposition,
        Disposition::AttachSupport { to: claim_id(7) }
    );
    assert_eq!(proposal.stage(), Stage::Integrated);
}

#[test]
fn a_rejected_or_integrated_proposal_cannot_be_integrated() {
    let mut rejected = run(draft(Content::Structured(pendulum(0.6))));
    assert_eq!(
        rejected.integrate(&Actor::User, now()).unwrap_err(),
        IntakeError::InvalidTransition {
            from: "rejected",
            to: "integrated"
        }
    );
    let mut done = run(good());
    done.integrate(&Actor::User, now()).unwrap();
    assert_eq!(
        done.integrate(&Actor::User, now()).unwrap_err(),
        IntakeError::InvalidTransition {
            from: "integrated",
            to: "integrated"
        }
    );
}
