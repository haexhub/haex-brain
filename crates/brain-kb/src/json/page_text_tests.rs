use brain_core::actor::Actor;
use brain_core::ids::{ClaimId, PageId, PageVersionId};
use brain_store::db::Transactions;
use brain_store::wiki_repo::{PageKind, Recorded};

use super::*;
use crate::json::fixture::*;
use crate::page_search::ONLY_PROSE_GAP;
use crate::page_text::{open_page, page_history, save_page_text};
use crate::pages::add_page;
use brain_store::wiki_repo::StoredPage;

/// A page "Pendel" holding the pendulum claim, and the page "Schwingung" to link to.
struct Fixture {
    test: TestDb,
    world: World,
    page: PageId,
    claim: crate::view::ClaimView,
}

fn fixture() -> Fixture {
    let (test, world) = (test_db(), World::new());
    let claim = world.claim(&test);
    test.write(|tx| add_page(tx, &Actor::User, "Physik", "Schwingung", PageKind::Concept))
        .unwrap();
    Fixture {
        page: claim.page.id,
        test,
        world,
        claim,
    }
}

impl Fixture {
    fn save(&self, text: &str, parent: Option<PageVersionId>) -> PageVersionId {
        self.save_on(self.page, text, parent)
    }

    fn save_on(&self, page: PageId, text: &str, parent: Option<PageVersionId>) -> PageVersionId {
        save_page_text(
            &self.test,
            &self.world.env(),
            &Actor::User,
            page,
            text,
            "edit",
            parent,
        )
        .unwrap()
        .id
    }

    fn add(&self, title: &str) -> StoredPage {
        self.test
            .write(|tx| add_page(tx, &Actor::User, "Physik", title, PageKind::Concept))
            .unwrap()
    }

    fn open(&self) -> Value {
        let opened = self
            .test
            .read(|db| open_page(db, &self.world.env(), &Actor::User, self.page))
            .unwrap();
        page_text_json(&opened)
    }
}

#[test]
fn prose_is_returned_in_a_field_marked_own_text_apart_from_the_claims() {
    let fixture = fixture();
    let text = format!(
        "Das Pendel hat die Masse 0,50 kg {{{{claim:{}}}}}. Das ist meine Vermutung.",
        fixture.claim.claim.id
    );
    fixture.save(&text, None);
    let opened = fixture.open();
    assert_eq!(
        keys(&opened),
        set(&[
            "page",
            "conflict",
            "heads",
            "backlinks",
            "unlinked_mentions"
        ])
    );
    let head = &opened["heads"][0];
    assert_eq!(head["own_text"], text);
    assert_eq!(
        keys(head),
        set(&[
            "id",
            "page_id",
            "parents",
            "author",
            "reason",
            "at",
            "size",
            "own_text",
            "statements",
            "references",
            "links",
            "tags",
            "properties"
        ])
    );
    // The claim is a card in the references; the prose fields hold text only.
    assert!(head["references"][0]["claim"]["credibility"].is_object());
    assert!(head["own_text"].is_string());
    for statement in head["statements"].as_array().unwrap() {
        assert!(statement["own_text"].is_string());
        assert!(statement.get("claim").is_none());
    }
    assert_eq!(head["author"], json!({ "kind": "user" }));
    assert_eq!(head["size"], text.len());
}

#[test]
fn a_statement_carries_its_mark_its_text_and_its_claim_ids() {
    let fixture = fixture();
    let id = fixture.claim.claim.id;
    fixture.save(
        &format!("Das Pendel hat die Masse 0,50 kg {{{{claim:{id}}}}}. Das ist meine Vermutung."),
        None,
    );
    let statements = &fixture.open()["heads"][0]["statements"];
    assert_eq!(statements[0]["mark"], "verified");
    assert_eq!(statements[0]["claim_ids"], json!([id.to_string()]));
    assert!(statements[0]["own_text"]
        .as_str()
        .unwrap()
        .starts_with("Das Pendel"));
    assert_eq!(statements[1]["mark"], "own_note");
    assert_eq!(statements[1]["claim_ids"], json!([]));
    assert_eq!(statements[1]["own_text"], "Das ist meine Vermutung.");
    let range = statements[1]["range"].as_array().unwrap();
    assert!(range[0].as_u64() < range[1].as_u64());
}

#[test]
fn an_embedded_claim_is_the_claim_card_never_bare_text() {
    let fixture = fixture();
    let id = fixture.claim.claim.id;
    fixture.save(&format!("Siehe ![[claim:{id}]]\n"), None);
    let reference = &fixture.open()["heads"][0]["references"][0];
    assert_eq!(reference["embed"], true);
    assert_eq!(reference["state"], "present");
    assert_eq!(reference["claim_id"], id.to_string());
    let card = &reference["claim"];
    let expected = claim_json(
        &fixture
            .test
            .read(|db| crate::view::claim_view(db, &fixture.world.env(), id))
            .unwrap(),
    );
    assert_eq!(card, &expected);
    // The card carries the source, the quote, the credibility and the freshness.
    assert_eq!(card["quotes"][0]["text"], QUOTE);
    assert!(card["quotes"][0]["excerpt"]["text"].is_string());
    assert!(card["quotes"][0]["source"].is_object());
    assert!(card["credibility"]["level"].is_string());
    assert!(card["freshness"].is_object());
}

#[test]
fn the_card_of_a_disputed_claim_names_the_other_side() {
    let fixture = fixture();
    let id = fixture.claim.claim.id;
    let quote = "Das Pendel hat die Masse m = 0,70 kg.";
    fixture.world.serve(&format!("{SOURCE}\n\n{quote}"));
    let outcome = fixture
        .world
        .propose_mass(&fixture.test, fixture.page, 0.7, quote);
    let Recorded::NewClaim(other) = outcome.recorded else {
        panic!("no new claim: {:?}", outcome.rejection);
    };
    fixture.save(
        &format!("Siehe ![[claim:{id}]] und {{{{claim:{other}}}}}\n"),
        None,
    );
    let head = &fixture.open()["heads"][0];
    let named = |n: usize| &head["references"][n]["claim"]["disagreements"];
    assert_eq!(
        keys(&named(0)[0]),
        set(&["id", "other_claim", "reason", "certainty", "detected_at"])
    );
    assert_eq!(named(0)[0]["other_claim"], other.to_string());
    assert_eq!(named(1)[0]["other_claim"], id.to_string());
    assert_eq!(named(0)[0]["id"], named(1)[0]["id"]);
    assert_eq!(named(0)[0]["certainty"], "confirmed");
    assert_eq!(named(0).as_array().unwrap().len(), 1);
}

#[test]
fn a_reference_to_a_missing_claim_says_so_and_has_no_card() {
    let fixture = fixture();
    let nowhere = ClaimId::new_random();
    fixture.save(&format!("Das stimmt {{{{claim:{nowhere}}}}}."), None);
    let reference = &fixture.open()["heads"][0]["references"][0];
    assert_eq!(reference["state"], "missing");
    assert_eq!(reference["claim"], Value::Null);
}

#[test]
fn links_tags_and_properties_are_listed_with_the_page_they_resolve_to() {
    let fixture = fixture();
    fixture.save(
        "---\nfach: Physik\nthemen: [Mechanik, Wellen]\n---\nSiehe [[Schwingung#Dauer|die Dauer]] und [[Nirgends]]. #mechanik\n",
        None,
    );
    let head = &fixture.open()["heads"][0];
    assert_eq!(head["tags"], json!(["mechanik"]));
    assert_eq!(
        head["properties"],
        json!([
            { "key": "fach", "value": "Physik", "position": 0 },
            { "key": "themen", "value": "Mechanik", "position": 0 },
            { "key": "themen", "value": "Wellen", "position": 1 },
        ])
    );
    let links = head["links"].as_array().unwrap();
    assert_eq!(links[0]["target"], "Schwingung");
    assert_eq!(links[0]["heading"], "Dauer");
    assert_eq!(links[0]["alias"], "die Dauer");
    assert_eq!(links[0]["page"]["title"], "Schwingung");
    assert_eq!(links[1]["target"], "Nirgends");
    assert_eq!(links[1]["page"], Value::Null);
}

#[test]
fn backlinks_and_unlinked_mentions_name_their_pages() {
    let fixture = fixture();
    let clock = fixture.add("Uhr");
    let note = fixture.add("Notiz");
    fixture.save_on(clock.id, "Die Uhr hat ein [[Pendel]].", None);
    fixture.save_on(note.id, "Ein Pendel schwingt.", None);
    let opened = fixture.open();
    assert_eq!(
        opened["backlinks"],
        json!([{ "page": page_json(&clock), "structural": false, "prose": true }])
    );
    assert_eq!(opened["unlinked_mentions"], json!([page_json(&note)]));
}

#[test]
fn a_conflict_returns_every_head() {
    let fixture = fixture();
    let first = fixture.save("Ausgang.", None);
    let left = fixture.save("Links.", Some(first));
    let right = fixture.save("Rechts.", Some(first));
    let opened = fixture.open();
    assert_eq!(opened["conflict"], true);
    let mut ids: Vec<&str> = opened["heads"]
        .as_array()
        .unwrap()
        .iter()
        .map(|head| head["id"].as_str().unwrap())
        .collect();
    ids.sort_unstable();
    let mut expected = [left.to_string(), right.to_string()];
    expected.sort();
    assert_eq!(ids, expected);
    let texts: Vec<&str> = opened["heads"]
        .as_array()
        .unwrap()
        .iter()
        .map(|head| head["own_text"].as_str().unwrap())
        .collect();
    assert!(texts.contains(&"Links.") && texts.contains(&"Rechts."));
}

#[test]
fn the_history_lists_versions_with_text_author_reason_and_parents() {
    let fixture = fixture();
    let first = fixture.save("Erst.", None);
    let second = fixture.save("Dann.", Some(first));
    let versions = fixture
        .test
        .read(|db| page_history(db, &Actor::User, fixture.page))
        .unwrap();
    let history = page_history_json(&versions);
    let listed = history["versions"].as_array().unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0]["id"], first.to_string());
    assert_eq!(listed[0]["own_text"], "Erst.");
    assert_eq!(listed[0]["parents"], json!([]));
    assert_eq!(listed[1]["id"], second.to_string());
    assert_eq!(listed[1]["parents"], json!([first.to_string()]));
    assert_eq!(listed[1]["reason"], "edit");
    assert_eq!(listed[1]["page_id"], fixture.page.to_string());
    assert!(listed[1]["at"].as_str().unwrap().ends_with('Z'));
}

#[test]
fn authors_of_other_kinds_name_their_kind_and_reference() {
    let mut version = page_version_fixture();
    version.author = Author::Code {
        rule: "merge".into(),
    };
    assert_eq!(
        page_version_json(&version)["author"],
        json!({ "kind": "code", "ref": "merge" })
    );
    version.author = Author::Model {
        reference: "m-1".into(),
    };
    assert_eq!(
        page_version_json(&version)["author"],
        json!({ "kind": "model", "ref": "m-1" })
    );
    version.text = None;
    assert_eq!(page_version_json(&version)["own_text"], Value::Null);
}

fn page_version_fixture() -> StoredPageVersion {
    StoredPageVersion {
        id: PageVersionId::new_random(),
        page_id: PageId::from_uuid(uuid::Uuid::nil()),
        parents: Vec::new(),
        text: Some("Text.".into()),
        size: 5,
        author: Author::User,
        reason: "edit".into(),
        at: at(START),
    }
}

#[test]
fn pages_and_prose_hits_are_listed_apart_from_the_claims() {
    let fixture = fixture();
    assert_eq!(pages_json(&[]), json!({ "pages": [] }));
    let page = &fixture.claim.page;
    let found = |matched| FoundPage {
        page: page.clone(),
        matched,
    };
    assert_eq!(
        pages_json(&[
            found(PageMatch::Filter),
            found(PageMatch::Title),
            found(PageMatch::OwnText)
        ]),
        json!({ "pages": [
            { "page": page_json(page), "kind": "filter" },
            { "page": page_json(page), "kind": "title" },
            { "page": page_json(page), "kind": "own_text" },
        ] })
    );
    let answer = ProseAnswer {
        claims: Vec::new(),
        prose: vec![fixture.claim.page.clone()],
        gaps: vec![ONLY_PROSE_GAP.to_owned()],
    };
    assert_eq!(
        prose_answer_json(&answer),
        json!({
            "claims": [],
            "prose": [{ "page": page_json(&fixture.claim.page), "kind": "own_text" }],
            "gaps": [ONLY_PROSE_GAP],
        })
    );
    let with_claim = ProseAnswer {
        claims: vec![fixture.claim.clone()],
        prose: Vec::new(),
        gaps: Vec::new(),
    };
    assert_eq!(
        prose_answer_json(&with_claim)["claims"][0],
        claim_json(&fixture.claim)
    );
}
