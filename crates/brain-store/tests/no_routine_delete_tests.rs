//! No routine deletion exists (T031, FR-061): the public API of the store offers no function that
//! deletes, and the only code that issues a DELETE is the permanent-removal path and the
//! rebuildable device-local index.

use std::fs;
use std::path::PathBuf;

fn source_files() -> Vec<(String, String)> {
    fn walk(dir: &PathBuf, out: &mut Vec<(String, String)>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let name = path.to_string_lossy().into_owned();
                if !name.ends_with("_tests.rs") {
                    out.push((name, fs::read_to_string(&path).unwrap()));
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut out,
    );
    out
}

#[test]
fn the_public_api_offers_no_routine_deletion() {
    let destructive = [
        "delete", "remove", "purge", "erase", "drop", "forget", "clear", "wipe",
    ];
    let mut found = Vec::new();
    for (file, text) in source_files() {
        let in_removal_module = file.contains("history_removal");
        for line in text.lines() {
            let Some(name) = line.trim_start().strip_prefix("pub fn ") else {
                continue;
            };
            let name = name.split(['(', '<']).next().unwrap();
            if destructive.iter().any(|word| name.contains(word)) && !in_removal_module {
                found.push(format!("{file}: {name}"));
            }
        }
    }
    assert!(found.is_empty(), "routine deletion API: {found:?}");
}

#[test]
fn only_the_removal_path_and_the_rebuildable_index_delete_rows() {
    for (file, text) in source_files() {
        let allowed = file.contains("history_removal") || file.ends_with("fts.rs");
        for (number, line) in text.lines().enumerate() {
            if !allowed && line.to_uppercase().contains("DELETE FROM") {
                panic!("{file}:{}: {line}", number + 1);
            }
        }
    }
}

#[test]
fn the_removal_module_exposes_exactly_the_owner_actions() {
    let text = source_files()
        .into_iter()
        .filter(|(file, _)| file.contains("history_removal"))
        .map(|(_, text)| text)
        .collect::<String>();
    let mut deleting: Vec<&str> = text
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix("pub fn "))
        .map(|rest| rest.split(['(', '<']).next().unwrap())
        .filter(|name| name.starts_with("remove") || name.starts_with("apply"))
        .collect();
    deleting.sort_unstable();
    assert_eq!(
        deleting,
        vec![
            "apply_pending_removals",
            "remove_permanently",
            "remove_version_as_named",
        ]
    );
}
