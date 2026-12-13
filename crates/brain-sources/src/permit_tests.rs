use brain_core::ports_fakes::FakePermit;

use super::*;

fn settings(permitted: &[&str]) -> Settings {
    Settings {
        permitted_sources: permitted.iter().map(|s| (*s).to_owned()).collect(),
        ..Settings::default()
    }
}

#[test]
fn default_settings_permit_nothing() {
    let permit = SettingsPermit::new(&Settings::default());
    assert!(!permit.is_permitted("https://example.org/page").unwrap());
    assert!(!permit.is_permitted("").unwrap());
}

#[test]
fn a_listed_source_is_permitted_in_any_spelling() {
    let permit = SettingsPermit::new(&settings(&["https://Example.org:443/page/"]));
    assert!(permit.is_permitted("https://example.org/page").unwrap());
    assert!(permit
        .is_permitted("  HTTPS://EXAMPLE.ORG/page#section ")
        .unwrap());
}

#[test]
fn only_the_listed_source_is_permitted_not_its_neighbours() {
    let permit = SettingsPermit::new(&settings(&["https://example.org/docs"]));
    assert!(!permit
        .is_permitted("https://example.org/docs/page")
        .unwrap());
    assert!(!permit.is_permitted("https://example.org/doc").unwrap());
    assert!(!permit.is_permitted("https://example.org").unwrap());
    assert!(!permit.is_permitted("http://example.org/docs").unwrap());
}

#[test]
fn ensure_permitted_names_the_refused_locator() {
    let permit = SettingsPermit::new(&Settings::default());
    let error = ensure_permitted(&permit, "https://example.org/page").unwrap_err();
    assert_eq!(
        error,
        PortError::NotPermitted {
            locator: "https://example.org/page".into()
        }
    );
}

#[test]
fn ensure_permitted_accepts_a_permitted_source() {
    let permit = FakePermit::new();
    permit.allow("notes/a.txt");
    ensure_permitted(&permit, "notes/a.txt").unwrap();
}

struct BrokenPermit;

impl PermitPort for BrokenPermit {
    fn is_permitted(&self, _locator: &str) -> PortResult<bool> {
        Err(PortError::Failed {
            port: "PermitPort",
            detail: "settings unreadable".into(),
        })
    }
}

#[test]
fn a_failing_permit_port_is_a_refusal_not_a_permission() {
    let error = ensure_permitted(&BrokenPermit, "https://example.org/page").unwrap_err();
    assert!(matches!(
        error,
        PortError::Failed {
            port: "PermitPort",
            ..
        }
    ));
}

#[test]
fn a_blank_entry_in_unvalidated_settings_permits_nothing() {
    let permit = SettingsPermit::new(&settings(&["  ", "/"]));
    assert!(!permit.is_permitted("").unwrap());
    assert!(!permit.is_permitted("   ").unwrap());
}
