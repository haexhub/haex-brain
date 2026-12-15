use super::{FetchMetadata, FetchPort, Fetched, PdfText, PortResult, Timestamp};
use crate::error::PortError;
use crate::ids::RepositoryPath;

#[test]
fn timestamp_day_difference_handles_extreme_values_without_overflow() {
    let latest = Timestamp::from_unix_seconds(i64::MAX);
    let earliest = Timestamp::from_unix_seconds(i64::MIN);
    assert_eq!(latest.days_since(earliest), 213_503_982_334_601);
    assert_eq!(earliest.days_since(latest), -213_503_982_334_602);
}

#[test]
fn timestamp_day_difference_rounds_negative_intervals_down() {
    let earlier = Timestamp::from_unix_seconds(0);
    let later = Timestamp::from_unix_seconds(1);
    assert_eq!(earlier.days_since(later), -1);
}

fn pdf(text: &str, page_starts: Option<Vec<usize>>) -> PdfText {
    PdfText {
        text: text.into(),
        extractor_version: "pdf/1".into(),
        page_starts,
    }
}

#[test]
fn pdf_pages_are_known_only_when_the_extractor_reports_them() {
    let text = "Seite eins.Seite zwei.Seite drei.";
    let paged = pdf(text, Some(vec![0, 11, 22]));
    assert_eq!(paged.page_count(), Some(3));
    assert_eq!(paged.page_of(0), Some(1));
    assert_eq!(paged.page_of(10), Some(1));
    assert_eq!(paged.page_of(11), Some(2));
    assert_eq!(paged.page_of(text.len() - 1), Some(3));
    assert_eq!(paged.page_of(text.len()), None, "past the text");
    let unpaged = pdf(text, None);
    assert_eq!(unpaged.page_count(), None);
    assert_eq!(unpaged.page_of(0), None);
    assert!(unpaged.check_pages().is_ok());
}

#[test]
fn page_boundaries_must_start_at_zero_rise_and_lie_on_the_text() {
    let text = "Größe.Zwei.";
    assert!(pdf(text, Some(vec![0, 7])).check_pages().is_ok());
    // A page without text starts where the next one does, also at the end of the text.
    let blank_pages = pdf(text, Some(vec![0, 7, 7, text.len()]));
    assert!(blank_pages.check_pages().is_ok());
    assert_eq!(blank_pages.page_of(7), Some(3));
    assert_eq!(blank_pages.page_count(), Some(4));
    for bad in [vec![], vec![1, 7], vec![0, 7, 3], vec![0, 3], vec![0, 100]] {
        assert!(
            matches!(
                pdf(text, Some(bad.clone())).check_pages(),
                Err(PortError::Failed {
                    port: "PdfTextPort",
                    ..
                })
            ),
            "{bad:?}"
        );
    }
}

struct PlainFetch;

impl FetchPort for PlainFetch {
    fn fetch(&self, locator: &str) -> PortResult<Fetched> {
        Ok(Fetched {
            bytes: Vec::new(),
            metadata: FetchMetadata {
                retrieved_from: locator.into(),
                content_type: None,
                revision: None,
            },
        })
    }

    fn list_revisions(&self, _locator: &str) -> PortResult<Vec<String>> {
        Ok(Vec::new())
    }
}

#[test]
fn a_host_without_file_reads_refuses_them_with_a_typed_error() {
    let path = RepositoryPath::parse("README.md").unwrap();
    let result = PlainFetch.fetch_file_at_revision(
        "https://example.org/repo",
        "0123456789abcdef0123456789abcdef01234567",
        &path,
    );
    assert!(matches!(
        result,
        Err(PortError::Failed {
            port: "FetchPort",
            ..
        })
    ));
}
