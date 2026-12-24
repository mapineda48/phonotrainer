//! Which bytes of a file a request gets (RFC 9110, section 14).

/// A run of bytes inside a file. Never empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    pub(crate) start: u64,
    pub(crate) len: u64,
}

impl Span {
    /// The `Content-Range` of this span in a file of `size` bytes.
    pub(crate) fn content_range(self, size: u64) -> String {
        format!("bytes {}-{}/{size}", self.start, self.start + self.len - 1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Selection {
    /// No range was asked for, or none this server understands: the whole file.
    Whole,
    Part(Span),
    /// The range starts past the end of the file.
    Unsatisfiable,
}

/// Read a `Range` header against a file of `size` bytes, giving at most `cap` of them.
///
/// Sending less than was asked for is allowed: the client reads `Content-Range` and asks for the
/// rest. As the RFC requires, a header that is malformed or in another unit counts as absent. So
/// does a list of ranges, which no media player sends.
pub(crate) fn select(header: Option<&str>, size: u64, cap: u64) -> Selection {
    let Some((first, last)) = header.and_then(parse) else {
        return Selection::Whole;
    };
    let (start, end) = match (first, last) {
        (Some(first), Some(last)) if last < first => return Selection::Whole,
        (Some(first), last) => (
            first,
            last.map_or(size, |last| last.saturating_add(1)).min(size),
        ),
        (None, Some(suffix)) => (size.saturating_sub(suffix), size),
        (None, None) => return Selection::Whole,
    };
    match end.saturating_sub(start).min(cap) {
        0 => Selection::Unsatisfiable,
        len => Selection::Part(Span { start, len }),
    }
}

/// `bytes=first-last`, either side optional. `None` when it is anything else.
fn parse(header: &str) -> Option<(Option<u64>, Option<u64>)> {
    let (unit, range) = header.split_once('=')?;
    if !unit.trim().eq_ignore_ascii_case("bytes") {
        return None;
    }
    let (first, last) = range.trim().split_once('-')?;
    Some((position(first)?, position(last)?))
}

/// `Some(None)` for an absent number, `None` for something that is not a number.
fn position(text: &str) -> Option<Option<u64>> {
    if text.is_empty() {
        return Some(None);
    }
    if !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Digits only, so the one way to fail is a number past any file size.
    Some(Some(text.parse().unwrap_or(u64::MAX)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAP: u64 = 100;

    fn part(start: u64, len: u64) -> Selection {
        Selection::Part(Span { start, len })
    }

    #[test]
    fn a_closed_range_is_inclusive() {
        assert_eq!(select(Some("bytes=0-0"), 1000, CAP), part(0, 1));
        assert_eq!(select(Some("bytes=10-19"), 1000, CAP), part(10, 10));
        assert_eq!(select(Some("bytes=999-999"), 1000, CAP), part(999, 1));
    }

    #[test]
    fn an_end_past_the_file_stops_at_its_last_byte() {
        assert_eq!(select(Some("bytes=990-5000"), 1000, CAP), part(990, 10));
        let huge = "bytes=990-99999999999999999999999999";
        assert_eq!(select(Some(huge), 1000, CAP), part(990, 10));
    }

    #[test]
    fn an_open_range_runs_to_the_end_or_the_cap() {
        assert_eq!(select(Some("bytes=950-"), 1000, CAP), part(950, 50));
        assert_eq!(select(Some("bytes=0-"), 1000, CAP), part(0, 100));
        assert_eq!(select(Some("bytes=0-"), 1000, u64::MAX), part(0, 1000));
    }

    #[test]
    fn a_suffix_counts_from_the_end() {
        assert_eq!(select(Some("bytes=-10"), 1000, CAP), part(990, 10));
        assert_eq!(select(Some("bytes=-5000"), 50, CAP), part(0, 50));
        // Capped, it still starts where the client asked.
        assert_eq!(select(Some("bytes=-300"), 1000, CAP), part(700, 100));
    }

    #[test]
    fn the_cap_never_moves_the_start() {
        assert_eq!(select(Some("bytes=200-899"), 1000, CAP), part(200, 100));
        assert_eq!(select(Some("bytes=200-299"), 1000, CAP), part(200, 100));
    }

    #[test]
    fn a_start_past_the_end_cannot_be_satisfied() {
        for header in [
            "bytes=1000-",
            "bytes=1000-1001",
            "bytes=5000-6000",
            "bytes=-0",
            "bytes=99999999999999999999999999-",
        ] {
            assert_eq!(
                select(Some(header), 1000, CAP),
                Selection::Unsatisfiable,
                "{header}"
            );
        }
        assert_eq!(select(Some("bytes=0-"), 0, CAP), Selection::Unsatisfiable);
        assert_eq!(select(Some("bytes=-5"), 0, CAP), Selection::Unsatisfiable);
    }

    #[test]
    fn a_header_it_cannot_read_counts_as_absent() {
        for header in [
            "",
            "bytes",
            "bytes=",
            "bytes=-",
            "bytes=20-10",
            "bytes=a-b",
            "bytes=+1-5",
            "bytes=1 - 5",
            "bytes=0-1,5-6",
            "seconds=0-1",
        ] {
            assert_eq!(
                select(Some(header), 1000, CAP),
                Selection::Whole,
                "{header}"
            );
        }
        assert_eq!(select(None, 1000, CAP), Selection::Whole);
    }

    #[test]
    fn the_unit_is_case_insensitive() {
        assert_eq!(select(Some("Bytes=0-9"), 1000, CAP), part(0, 10));
    }

    #[test]
    fn content_range_names_the_last_byte_and_the_size() {
        let span = Span { start: 10, len: 10 };
        assert_eq!(span.content_range(1000), "bytes 10-19/1000");
    }

    /// Follow a file the way a player does: ask for the rest, read `Content-Range`, ask again.
    #[test]
    fn capped_answers_cover_the_file_without_gaps_or_overlaps() {
        let size = 1234;
        let mut next = 0;
        while next < size {
            let Selection::Part(span) = select(Some(&format!("bytes={next}-")), size, CAP) else {
                panic!("nothing at {next}");
            };
            assert_eq!(span.start, next);
            next += span.len;
        }
        assert_eq!(next, size);
    }
}
