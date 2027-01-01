use brain_core::actor::Actor;
use brain_core::ids::PageId;
use brain_store::db::Transactions;
use brain_store::wiki_repo::PageKind;
use uuid::Uuid;

use super::*;
use crate::json::fixture::*;
use crate::pages::page_view;

#[test]
fn a_page_names_its_id_title_and_kind() {
    let page = StoredPage {
        id: PageId::from_uuid(Uuid::nil()),
        wiki_id: Uuid::max(),
        title: "Pendel".into(),
        kind: PageKind::Concept,
        trashed: false,
    };
    assert_eq!(
        page_json(&page),
        json!({ "id": Uuid::nil().to_string(), "title": "Pendel", "kind": "concept", "trashed": false })
    );
}

#[test]
fn a_page_view_lists_each_claim_with_its_status_and_type() {
    let (test, world) = (test_db(), World::new());
    let claim = world.claim(&test);
    let view = test
        .read(|db| page_view(db, &Actor::User, claim.page.id))
        .unwrap();
    assert_eq!(
        page_view_json(&view),
        json!({
            "page": page_json(&claim.page),
            "claims": [{
                "id": claim.claim.id.to_string(),
                "status": name(&claim.claim.status),
                "type": "measured_value",
            }],
        })
    );
}

#[test]
fn an_answer_or_search_lists_its_claims_and_gaps() {
    assert_eq!(claims_json(&[], &[]), json!({ "claims": [], "gaps": [] }));
    let (test, world) = (test_db(), World::new());
    let claim = world.claim(&test);
    let gaps = vec!["Schwingungsdauer".to_owned()];
    assert_eq!(
        claims_json(std::slice::from_ref(&claim), &gaps),
        json!({ "claims": [claim_json(&claim)], "gaps": ["Schwingungsdauer"] })
    );
}
