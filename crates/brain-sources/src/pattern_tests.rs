use super::*;

fn permits(entry: &str, locator: &str) -> bool {
    AddressPattern::parse(entry).unwrap().matches(locator)
}

#[test]
fn without_a_wildcard_only_the_address_itself_matches() {
    assert!(permits("https://Example.org/a/", "https://example.org/a"));
    assert!(!permits("https://example.org/a", "https://example.org/a/b"));
    assert!(permits("notes/a.txt", "notes/a.txt"));
}

#[test]
fn a_star_inside_a_path_is_an_ordinary_character() {
    let entry = "https://en.wikipedia.org/wiki/A*_search_algorithm";
    assert!(permits(entry, entry));
    assert!(!permits(
        entry,
        "https://en.wikipedia.org/wiki/Ab_search_algorithm"
    ));
}

#[test]
fn a_path_wildcard_matches_whole_segments() {
    let entry = "https://example.org/docs/*";
    for inside in ["docs", "docs/", "docs/a/b", "docs/a?page=2"] {
        assert!(
            permits(entry, &format!("https://example.org/{inside}")),
            "{inside}"
        );
    }
    for outside in [
        "https://example.org/docs-old",
        "https://example.org/",
        "http://example.org/docs/a",
        "https://example.org:8443/docs/a",
        "https://sub.example.org/docs/a",
        "https://user@example.org/docs/a",
        "https://example.org.evil.test/docs/a",
    ] {
        assert!(!permits(entry, outside), "{outside}");
    }
}

#[test]
fn a_path_that_could_leave_the_permitted_one_is_refused() {
    for path in [
        "docs/../secret",
        "docs/%2e%2e/secret",
        "docs/.%2E/secret",
        "docs/..%2fsecret",
        "docs/..%5Csecret",
        "docs\\..\\secret",
        "docs/.\t./secret",
    ] {
        assert!(
            !permits(
                "https://example.org/docs/*",
                &format!("https://example.org/{path}")
            ),
            "{path}"
        );
    }
}

#[test]
fn a_host_wildcard_covers_subdomains_and_not_the_domain_itself() {
    let entry = "https://*.wikipedia.org/*";
    assert!(permits(entry, "https://de.wikipedia.org/wiki/Rost"));
    assert!(permits(entry, "https://de.m.wikipedia.org/wiki/Rost"));
    assert!(!permits(entry, "https://wikipedia.org/wiki/Rost"));
    assert!(!permits(entry, "https://evilwikipedia.org/wiki/Rost"));
    let one_page = "https://*.example.org/a";
    assert!(permits(one_page, "https://x.example.org/a"));
    assert!(!permits(one_page, "https://x.example.org/a/b"));
}

#[test]
fn a_wildcard_on_a_public_suffix_or_in_the_wrong_place_is_refused() {
    for entry in [
        "https://*.com/*",
        "https://*.co.uk/*",
        "https://*.github.io/*",
        "https://*.localhost/*",
        "https://*.127.0.0.1/*",
        "https://wiki*.org/*",
        "https://*/*",
        "https://a.*.org/",
        "https://user@example.org/*",
        "https://example.org/a/../*",
        "   ",
    ] {
        assert!(AddressPattern::parse(entry).is_err(), "{entry}");
    }
    assert!(AddressPattern::parse("https://*.someone.github.io/*").is_ok());
}

#[test]
fn a_doubled_slash_in_a_path_wildcard_is_a_segment_of_its_own() {
    let entry = "https://example.org/docs//*";
    assert!(permits(entry, "https://example.org/docs//a"));
    assert!(!permits(entry, "https://example.org/docs/a"));
}

#[test]
fn a_star_in_the_user_information_of_an_exact_address_is_an_ordinary_character() {
    let entry = "https://user:pa*ss@example.org/report";
    assert!(permits(entry, entry));
    assert!(AddressPattern::parse("https://user:pa*ss@example.org/*").is_err());
    assert!(AddressPattern::parse("https://user@*.example.org/a").is_err());
}
