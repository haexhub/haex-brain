//! Two devices that create the same expert or page offline create the same row, so sync meets
//! one row instead of a UNIQUE conflict (T141j, FR-001, FR-002).

mod common;

use brain_core::actor::Actor;
use brain_kb::pages::{add_page, find_page};
use brain_kb::read::ask;
use brain_store::db::Raw;
use brain_store::wiki_repo::{self, PageKind, StoredPage};
use common::{db, World};
use rusqlite::Connection;
use uuid::Uuid;

fn page(conn: &mut Connection, expert: &str, title: &str) -> StoredPage {
    add_page(conn, &Actor::User, expert, title, PageKind::Concept).unwrap()
}

fn expert_id(conn: &Connection, name: &str) -> Uuid {
    wiki_repo::find_expert(&mut Raw(conn), name)
        .unwrap()
        .unwrap()
        .id
}

#[test]
fn two_stores_that_add_the_same_expert_and_title_get_the_same_ids() {
    let (mut first, mut second) = (db(), db());
    let here = page(&mut first, "Physik", "Pendel");
    let there = page(&mut second, " Physik ", " Pendel ");
    assert_eq!(expert_id(&first, "Physik"), expert_id(&second, "Physik"));
    assert_eq!(here.wiki_id, there.wiki_id);
    assert_eq!(here.id, there.id);
    assert_eq!(there.title, "Pendel");
}

#[test]
fn a_different_title_or_expert_gives_a_different_id() {
    let mut conn = db();
    let pendulum = page(&mut conn, "Physik", "Pendel");
    let mass = page(&mut conn, "Physik", "Masse");
    let chemistry = page(&mut conn, "Chemie", "Pendel");
    assert_eq!(pendulum.wiki_id, mass.wiki_id);
    assert_ne!(pendulum.id, mass.id);
    assert_ne!(pendulum.wiki_id, chemistry.wiki_id);
    assert_ne!(pendulum.id, chemistry.id);
    assert_ne!(expert_id(&conn, "Physik"), expert_id(&conn, "Chemie"));
}

#[test]
fn the_ids_are_the_derivations_of_brain_core() {
    let mut conn = db();
    let added = page(&mut conn, "Physik", "Pendel");
    let expert = brain_core::ids::derive_expert_id("Physik");
    assert_eq!(expert_id(&conn, "Physik"), expert);
    assert_eq!(added.wiki_id, brain_core::ids::derive_wiki_id(expert));
    assert_eq!(
        added.id,
        brain_core::ids::PageId::derive(added.wiki_id, "Pendel")
    );
}

#[test]
fn a_lookup_by_name_trims_the_name_and_title_as_the_ids_do() {
    let mut conn = db();
    let added = page(&mut conn, "Physik", "Pendel");
    let found = find_page(&conn, &Actor::User, " Physik ", " Pendel ").unwrap();
    assert_eq!(found.id, added.id);
    let world = World::new();
    let answer = ask(
        &mut conn,
        &world.env(),
        &Actor::User,
        "Pendel",
        Some(" Physik "),
    )
    .unwrap();
    assert!(answer.claims.is_empty());
}
