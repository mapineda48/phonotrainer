//! The files of a job, whole or from where a phone left them:
//! `GET /api/phone/jobs/{id}/artifacts/{name}` (`android/docs/server-contract.md`, 6.4.4).

use std::{
    io::{self, SeekFrom},
    ops::Range,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, ready},
};

use data_encoding::HEXLOWER;
use http_body_util::BodyExt as _;
use hyper::{
    HeaderMap, Response, StatusCode,
    body::{Body as HttpBody, Bytes, Frame, SizeHint},
    header::{
        ACCEPT_RANGES, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, ETAG,
        HeaderValue, IF_RANGE, RANGE,
    },
};
use pt_domain::{
    job::JobId,
    ports::phone_library::{ArtifactName, Content, PhoneError},
};
use tokio::task::{JoinHandle, spawn_blocking};

use super::{Library, Visit, checksums::Checksum, refused::Refused};
use crate::answer::{Answer, Refusal};

/// What is read ahead of the phone: with what HTTP/2 holds, less than a megabyte.
const PIECE: usize = 256 * 1024;

pub(super) async fn artifact(
    library: &Arc<Library>,
    visit: &Visit,
    id: &str,
    name: &str,
) -> Result<Answer, Refused> {
    let id: JobId = id.parse().map_err(|_| PhoneError::UnknownJob)?;
    let name: ArtifactName = name.parse()?;
    let library = Arc::clone(library);
    let (file, checksum) = spawn_blocking(move || {
        let file = library.port.open(&id, name)?;
        let checksum = library.checksums.of(&id, name, &file);
        Ok::<_, PhoneError>((file, checksum))
    })
    .await??;
    // Without it a phone could not go on with a file that was cut, nor know that it is whole.
    let Checksum::Known(hash) = checksum else {
        return Err(PhoneError::ArtifactNotReady.into());
    };
    let size = file.stamp.bytes;
    let tag = format!("\"{}\"", HEXLOWER.encode(&hash));
    let (status, part) = match wanted(&visit.head.headers, &tag, size) {
        Wanted::Whole => (StatusCode::OK, 0..size),
        Wanted::Part(part) => (StatusCode::PARTIAL_CONTENT, part),
        Wanted::Nothing => {
            let mut answer: Answer = Refusal::RangeNotSatisfiable.into();
            insert(&mut answer, CONTENT_RANGE, &format!("bytes */{size}"));
            return Ok(answer);
        }
    };
    let range = format!("bytes {}-{}/{size}", part.start, part.end.saturating_sub(1));
    let length = part.end - part.start;
    let mut answer = Response::new(FileBody::new(file.content, part).boxed_unsync());
    *answer.status_mut() = status;
    if status == StatusCode::PARTIAL_CONTENT {
        insert(&mut answer, CONTENT_RANGE, &range);
    }
    insert(&mut answer, CONTENT_TYPE, file.media_type);
    insert(&mut answer, CONTENT_LENGTH, &length.to_string());
    insert(&mut answer, ACCEPT_RANGES, "bytes");
    insert(&mut answer, ETAG, &tag);
    insert(&mut answer, CACHE_CONTROL, "no-store");
    Ok(answer)
}

pub(super) fn insert(answer: &mut Answer, name: hyper::header::HeaderName, value: &str) {
    // All of them are made here, of digits and letters.
    if let Ok(value) = HeaderValue::from_str(value) {
        answer.headers_mut().insert(name, value);
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Wanted {
    Whole,
    Part(Range<u64>),
    /// It begins where the file has ended.
    Nothing,
}

/// RFC 9110, 13.1.5 and 14.2: what is not understood is ignored, and the file goes whole. So does
/// the rest of another file than the one that the phone has begun.
fn wanted(headers: &HeaderMap, tag: &str, size: u64) -> Wanted {
    let text = |name| headers.get(name).and_then(|value| value.to_str().ok());
    if headers.contains_key(IF_RANGE) && text(IF_RANGE) != Some(tag) {
        return Wanted::Whole;
    }
    text(RANGE)
        .and_then(|range| part(range, size))
        .unwrap_or(Wanted::Whole)
}

/// Nothing for several ranges at once, which no phone asks for, and for what is not a range.
fn part(range: &str, size: u64) -> Option<Wanted> {
    let number = |digits: &str| {
        let is_number = !digits.is_empty() && digits.bytes().all(|digit| digit.is_ascii_digit());
        // More than fits is past the end of any file.
        is_number.then(|| digits.parse().unwrap_or(u64::MAX))
    };
    let (unit, range) = range.split_once('=')?;
    if !unit.trim().eq_ignore_ascii_case("bytes") {
        return None;
    }
    let (first, last) = range.trim().split_once('-')?;
    let part = match (first, last) {
        ("", last) => size.saturating_sub(number(last)?)..size,
        (first, "") => number(first)?..size,
        (first, last) => {
            let (first, last) = (number(first)?, number(last)?);
            if last < first {
                return None;
            }
            first..last.saturating_add(1).min(size)
        }
    };
    match part.start < part.end {
        true => Some(Wanted::Part(part)),
        false => Some(Wanted::Nothing),
    }
}

/// A part of a file, read as the phone takes it. One piece is always being read ahead, and no
/// more. Dropped, what is open closes as soon as that piece is read.
struct FileBody {
    next: Option<JoinHandle<Piece>>,
    left: u64,
}

type Piece = io::Result<(Box<dyn Content>, Bytes)>;

impl FileBody {
    fn new(mut content: Box<dyn Content>, part: Range<u64>) -> Self {
        let left = part.end - part.start;
        let next = (left > 0).then(|| {
            spawn_blocking(move || {
                content.seek(SeekFrom::Start(part.start))?;
                read(content, left)
            })
        });
        Self { next, left }
    }
}

fn read(mut content: Box<dyn Content>, left: u64) -> Piece {
    let length = usize::try_from(left).unwrap_or(PIECE).min(PIECE);
    let mut piece = vec![0; length];
    // Shorter than it was when it was opened, it fails: the phone has to know that it is not whole.
    content.read_exact(&mut piece)?;
    Ok((content, piece.into()))
}

impl HttpBody for FileBody {
    type Data = Bytes;
    type Error = Box<dyn std::error::Error + Send + Sync>;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        let Some(next) = &mut self.next else {
            return Poll::Ready(None);
        };
        let piece = ready!(Pin::new(next).poll(cx));
        self.next = None;
        let (content, piece) = piece??;
        self.left -= piece.len() as u64;
        let left = self.left;
        if left > 0 {
            self.next = Some(spawn_blocking(move || read(content, left)));
        }
        Poll::Ready(Some(Ok(Frame::data(piece))))
    }

    fn is_end_stream(&self) -> bool {
        self.next.is_none()
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.left)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(range: &str) -> Wanted {
        let mut headers = HeaderMap::new();
        headers.insert(RANGE, range.parse().unwrap());
        wanted(&headers, "\"tag\"", 100)
    }

    #[test]
    fn a_range_is_a_part_of_the_file() {
        for (range, part) in [
            ("bytes=0-", 0..100),
            ("bytes=99-", 99..100),
            ("bytes=10-19", 10..20),
            ("bytes=10-10", 10..11),
            ("bytes=10-1000", 10..100),
            ("bytes=10-99999999999999999999999", 10..100),
            ("bytes=-1", 99..100),
            ("bytes=-1000", 0..100),
            ("Bytes = 5-", 5..100),
        ] {
            assert_eq!(asked(range), Wanted::Part(part), "{range}");
        }
        for range in ["bytes=100-", "bytes=100-200", "bytes=-0"] {
            assert_eq!(asked(range), Wanted::Nothing, "{range}");
        }
    }

    #[test]
    fn what_is_not_one_range_is_ignored() {
        for range in [
            "",
            "bytes",
            "bytes=",
            "bytes=-",
            "bytes=20-10",
            "bytes=0-1,5-6",
            "bytes=+1-",
            "bytes=0x1-",
            "items=0-",
            "0-",
        ] {
            assert_eq!(asked(range), Wanted::Whole, "{range}");
        }
        assert_eq!(wanted(&HeaderMap::new(), "\"tag\"", 0), Wanted::Whole);
    }

    #[test]
    fn a_part_of_another_file_is_worth_nothing() {
        let mut headers = HeaderMap::new();
        headers.insert(RANGE, "bytes=10-".parse().unwrap());
        for (tag, expected) in [
            ("\"tag\"", Wanted::Part(10..100)),
            ("\"other\"", Wanted::Whole),
            ("W/\"tag\"", Wanted::Whole),
            ("tag", Wanted::Whole),
            ("Sat, 10 Oct 2026 09:41:00 GMT", Wanted::Whole),
        ] {
            headers.insert(IF_RANGE, tag.parse().unwrap());
            assert_eq!(wanted(&headers, "\"tag\"", 100), expected, "{tag}");
        }
        // Past the end of the one that it has, which is no longer this one.
        headers.insert(RANGE, "bytes=100-".parse().unwrap());
        assert_eq!(wanted(&headers, "\"tag\"", 100), Wanted::Whole);
    }
}
