use super::*;

fn base() -> ModelIdentity {
    ModelIdentity::new("qwen", "3-8b-q4", "sha256:aaaa", "sha256:bbbb").unwrap()
}

#[test]
fn adapter_fields_are_empty_until_an_adapter_is_set() {
    let identity = base();
    assert_eq!(identity.adapter_name, "");
    assert_eq!(identity.adapter_version, "");
    assert!(!identity.has_adapter());
}

#[test]
fn name_and_version_are_required() {
    assert!(ModelIdentity::new("", "1", "f", "s").is_err());
    assert!(ModelIdentity::new("m", "", "f", "s").is_err());
}

#[test]
fn adapter_needs_both_name_and_version() {
    assert!(base().with_adapter("physics", "").is_err());
    assert!(base().with_adapter("", "2").is_err());
    let tuned = base().with_adapter("physics", "2").unwrap();
    assert!(tuned.has_adapter());
}

#[test]
fn id_is_stable_for_equal_identities() {
    assert_eq!(base().id(), base().id());
}

#[test]
fn id_differs_when_any_field_differs() {
    let id = base().id();
    let tuned = base().with_adapter("physics", "2").unwrap();
    assert_ne!(tuned.id(), id);
    assert_ne!(
        tuned.id(),
        base().with_adapter("physics", "3").unwrap().id()
    );
    assert_ne!(
        ModelIdentity::new("qwen", "3-8b-q4", "sha256:aaaa", "sha256:cccc")
            .unwrap()
            .id(),
        id
    );
    assert_ne!(
        ModelIdentity::new("qwen", "3-8b-q4", "sha256:dddd", "sha256:bbbb")
            .unwrap()
            .id(),
        id
    );
    assert_ne!(
        ModelIdentity::new("qwen", "3-8b-q5", "sha256:aaaa", "sha256:bbbb")
            .unwrap()
            .id(),
        id
    );
    assert_ne!(
        ModelIdentity::new("llama", "3-8b-q4", "sha256:aaaa", "sha256:bbbb")
            .unwrap()
            .id(),
        id
    );
}

#[test]
fn id_does_not_confuse_field_boundaries() {
    let a = ModelIdentity::new("ab", "c", "f", "s").unwrap();
    let b = ModelIdentity::new("a", "bc", "f", "s").unwrap();
    assert_ne!(a.id(), b.id());
}

#[test]
fn identity_round_trips_through_json() {
    let identity = base().with_adapter("physics", "2").unwrap();
    let json = serde_json::to_string(&identity).unwrap();
    assert_eq!(
        serde_json::from_str::<ModelIdentity>(&json).unwrap(),
        identity
    );
}
