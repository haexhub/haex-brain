//! The rating history of a source and the sources it relies on (T030, T048, FR-008, FR-009).

mod common;

use brain_core::credibility::{Level, RatedBy, Rating};
use brain_store::db::Transactions;
use brain_store::source_repo;
use common::fixtures::*;
use common::{read_both, test_db};

#[test]
fn ratings_keep_their_history_in_order() {
    let test = test_db();
    let source = add_source(&test, 1, "file:a.txt");
    let rule = Rating {
        level: Level::Unrated,
        at: at(100),
        set_by: RatedBy::Rule("unrated".into()),
        reasons: vec!["no published rule applies".into()],
    };
    test.write(|tx| source_repo::add_rating(tx, uuid(1), source, &rule))
        .unwrap();
    let user = user_rating(Level::High, "checked by hand", 200);
    test.write(|tx| source_repo::add_rating(tx, uuid(2), source, &user))
        .unwrap();

    let history = read_both!(test, |db| source_repo::ratings(db, source)).unwrap();
    assert_eq!(history, vec![rule, user]);
    assert!(test
        .write(|tx| source_repo::add_rating(
            tx,
            uuid(3),
            source_id(404),
            &user_rating(Level::Low, "x", 300)
        ))
        .is_err());
}

#[test]
fn sources_that_rely_on_another_are_recorded_once() {
    let test = test_db();
    let primary = add_source(&test, 1, "file:primary.txt");
    let report = add_source(&test, 2, "file:report.txt");
    test.write(|tx| source_repo::add_relies_on(tx, report, primary))
        .unwrap();
    test.write(|tx| source_repo::add_relies_on(tx, report, primary))
        .unwrap();
    assert_eq!(
        read_both!(test, |db| source_repo::relies_on(db, report)).unwrap(),
        vec![primary]
    );
    assert!(read_both!(test, |db| source_repo::relies_on(db, primary))
        .unwrap()
        .is_empty());
    assert!(test
        .write(|tx| source_repo::add_relies_on(tx, primary, primary))
        .is_err());
}
