//! A knowledge base with a scripted model at intake.

#![allow(dead_code)]

#[path = "../../../brain-kb/tests/common/mod.rs"]
pub mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::claim::Position;
use brain_core::ids::{ClaimId, PageId};
use brain_core::intake::Content;
use brain_core::model_identity::ModelIdentity;
use brain_kb::propose::ProposalInput;
use brain_kb::removal::remove_permanently;
use brain_run::error::RunResult;
use brain_run::intake_runner::{IntakeOutcome, IntakeRunner};
use brain_run::ports::ModelSettings;
use brain_run::ports_fakes::ScriptedModel;
use brain_run::recording::{RecordedModel, Recording};
use brain_store::db::Transactions;
use brain_store::model_repo::model_record;
use brain_store::wiki_repo::{self, Author, NewRevision};
use brain_store::StoreError;
use common::*;
use uuid::Uuid;

pub const MASS: &str = r#"{"subject":{"kind":"surface","value":"Pendel"},
    "property":{"kind":"term","value":"mass"},
    "value":{"kind":"measure","value":{"value":0.5,"unit":"kg"}}}"#;
pub const NO_CONFLICT: &str = r#"{"conflicts":[]}"#;
pub const CONFLICT: &str = r#"{"conflicts":[{"number":1,"explanation":"Zwei Massen."}]}"#;

pub fn holder(name: &str) -> Position {
    Position {
        holder: name.to_owned(),
        given_on: None,
    }
}

/// A wiki, its sources and a scripted model.
pub struct Lab {
    pub test: TestDb,
    pub world: World,
    pub page: PageId,
    pub model: ScriptedModel,
}

pub fn identity() -> ModelIdentity {
    ModelIdentity::new("qwen", "3-8b", "f", "s").unwrap()
}

impl Lab {
    pub fn new() -> Self {
        let test = test_db();
        let page = seed(&test);
        Self {
            page,
            test,
            world: World::new(),
            model: ScriptedModel::new(identity()),
        }
    }

    pub fn run<T>(&self, caller: &Actor, run: impl FnOnce(&IntakeRunner<'_, TestDb>) -> T) -> T {
        let recording = Recording {
            model: &self.model,
            db: &self.test,
            clock: &self.world.clock,
            actor: caller,
        };
        self.run_with(&recording, run)
    }

    pub fn run_with<T>(
        &self,
        model: &dyn RecordedModel,
        run: impl FnOnce(&IntakeRunner<'_, TestDb>) -> T,
    ) -> T {
        run(&IntakeRunner {
            db: &self.test,
            env: &self.world.env(),
            model,
            settings: ModelSettings {
                temperature: 0.0,
                seed: Some(1),
                max_output_tokens: 1024,
            },
        })
    }

    pub fn propose(
        &self,
        caller: &Actor,
        input: ProposalInput,
        answers: &[&str],
    ) -> RunResult<IntakeOutcome> {
        for answer in answers {
            self.model.respond(answer);
        }
        self.run(caller, |runner| runner.propose(caller, input))
    }

    /// The pendulum's mass as a sentence, with the quote that gives it.
    pub fn text(&self, text: &str) -> ProposalInput {
        ProposalInput {
            content: Content::FreeText(text.to_owned()),
            position: Some(holder("Müller")),
            ..pendulum(self.page)
        }
    }

    pub fn content(&self, claim: ClaimId) -> Content {
        let revision = self.test.read(|db| wiki_repo::current_revision(db, claim));
        revision.unwrap().unwrap().content
    }

    pub fn revision(&self, claim: ClaimId) -> Uuid {
        let revision = self.test.read(|db| wiki_repo::current_revision(db, claim));
        revision.unwrap().unwrap().id
    }

    pub fn actor_kind(&self, outcome: &IntakeOutcome) -> String {
        self.test.one(
            "SELECT actor_kind FROM proposal WHERE id = ?1",
            &[&outcome.proposal.proposal_id.to_string()],
        )
    }

    pub fn purposes(&self) -> Vec<&'static str> {
        self.model.requests().iter().map(|r| r.purpose).collect()
    }

    /// Corrects `claim`, so that its first revision can be removed, and removes that.
    pub fn correct_and_remove_first(&self, claim: ClaimId) {
        let first = self.revision(claim);
        self.correct(claim);
        self.remove(first);
    }

    pub fn correct(&self, claim: ClaimId) {
        let first = self.revision(claim);
        let content = match self.content(claim) {
            Content::Structured(_) => Content::Structured(mass(0.6)),
            Content::FreeText(_) => Content::FreeText("Berichtigt.".into()),
        };
        let position = matches!(content, Content::FreeText(_)).then(|| holder("Müller"));
        let revision = NewRevision {
            id: Uuid::new_v4(),
            claim_id: claim,
            parent: Some(first),
            content: &content,
            position: position.as_ref(),
            author: Author::User,
            reason: "corrected",
            at: self.world.clock_now(),
        };
        self.test
            .write(|tx| wiki_repo::append_revision(tx, vocabulary().units(), &revision))
            .unwrap();
    }

    pub fn remove(&self, id: Uuid) {
        remove_permanently(&self.test, &self.world.env(), &Actor::User, id, "asked").unwrap();
    }

    pub fn is_removed(&self, record: Uuid) -> bool {
        match self.test.read(|db| model_record(db, record)) {
            Ok(_) => false,
            Err(StoreError::Removed { .. }) => true,
            Err(error) => panic!("{error}"),
        }
    }
}

pub fn agent() -> Actor {
    Actor::agent("helfer", AccessLevel::ReadPropose).unwrap()
}
