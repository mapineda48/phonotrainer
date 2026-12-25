//! The job channel: `GET /api/phone/events`, one line of JSON per message
//! (`android/docs/server-contract.md`, 7).
//!
//! For each stream only the ids of the jobs with news are kept, and each job is read when its
//! line is written. So what waits for a slow phone is small, a line is never older than the one
//! before, and a phone that falls far behind gets everything again instead of what it missed.

use std::{
    collections::{BTreeSet, HashMap},
    mem,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::{Context, Poll, ready},
    time::Duration,
};

use http_body_util::BodyExt as _;
use hyper::{
    Response,
    body::{Body as HttpBody, Bytes, Frame},
    header::{CACHE_CONTROL, CONTENT_TYPE, HeaderValue},
};
use pt_domain::{
    job::JobId,
    ports::phone_library::{DeviceId, PhoneError},
};
use serde::Serialize;
use serde_json::json;
use tokio::{
    sync::{Notify, mpsc},
    task::spawn_blocking,
    time::{Instant, MissedTickBehavior, interval_at, sleep_until},
};

use super::{Library, Visit, refused::Refused};
use crate::{
    answer::{Answer, Refusal},
    link::API_VERSION,
};

const ALIVE: Duration = Duration::from_secs(15);
/// Between two rounds of news. A job that is running changes more often than anybody can look.
const TOGETHER: Duration = Duration::from_millis(500);
/// Jobs with news. With more, the phone is behind and starts again.
const MOST_NEWS: usize = 256;
const STREAMS: usize = 8;
const STREAMS_OF_A_PHONE: usize = 2;
/// Long enough for the computer to notice that an earlier session of the phone is dead.
const TRY_AGAIN: Duration = Duration::from_secs(10);

/// Those who listen to the library.
#[derive(Default)]
pub(super) struct Hub(Mutex<Streams>);

#[derive(Default)]
struct Streams {
    is_closed: bool,
    next: u64,
    open: HashMap<u64, Pending>,
}

struct Pending {
    device: DeviceId,
    news: News,
    wake: Arc<Notify>,
}

/// What a phone has not been told.
#[derive(Debug, PartialEq, Eq)]
enum News {
    Of(BTreeSet<JobId>),
    /// Everything, for all that matters.
    TooMany,
}

impl Default for News {
    fn default() -> Self {
        Self::Of(BTreeSet::new())
    }
}

impl News {
    fn is_empty(&self) -> bool {
        matches!(self, Self::Of(jobs) if jobs.is_empty())
    }
}

impl Hub {
    fn streams(&self) -> MutexGuard<'_, Streams> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A job is new, different or gone.
    pub(super) fn changed(&self, id: &JobId) {
        for stream in self.streams().open.values_mut() {
            if let News::Of(jobs) = &mut stream.news {
                jobs.insert(id.clone());
                if jobs.len() > MOST_NEWS {
                    stream.news = News::TooMany;
                }
                stream.wake.notify_one();
            }
        }
    }

    /// There is no library any more.
    pub(super) fn close(&self) {
        let mut streams = self.streams();
        streams.is_closed = true;
        for stream in streams.open.values() {
            stream.wake.notify_one();
        }
    }

    fn listen(self: &Arc<Self>, device: &DeviceId) -> Result<Listener, Refused> {
        let mut streams = self.streams();
        let of_the_phone = streams.open.values().filter(|open| open.device == *device);
        if streams.open.len() >= STREAMS || of_the_phone.count() >= STREAMS_OF_A_PHONE {
            return Err(Refused::from(Refusal::RateLimited)
                .saying("There are too many event streams open.")
                .retry_after(TRY_AGAIN));
        }
        let wake = Arc::new(Notify::new());
        let number = streams.next;
        streams.next += 1;
        let pending = Pending {
            device: device.clone(),
            news: News::default(),
            wake: Arc::clone(&wake),
        };
        streams.open.insert(number, pending);
        Ok(Listener {
            hub: Arc::clone(self),
            number,
            wake,
        })
    }
}

/// The place of one stream, until it is dropped.
struct Listener {
    hub: Arc<Hub>,
    number: u64,
    wake: Arc<Notify>,
}

impl Listener {
    /// Waits for news, but does not take them: more may come until they can be told. False once
    /// the library is closed.
    async fn wait(&self) -> bool {
        loop {
            {
                let streams = self.hub.streams();
                if streams.is_closed {
                    return false;
                }
                let pending = streams.open.get(&self.number);
                if pending.is_none_or(|pending| !pending.news.is_empty()) {
                    return true;
                }
            }
            self.wake.notified().await;
        }
    }

    fn take(&self) -> News {
        let mut streams = self.hub.streams();
        let pending = streams.open.get_mut(&self.number);
        pending.map_or_else(News::default, |pending| mem::take(&mut pending.news))
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.hub.streams().open.remove(&self.number);
    }
}

pub(super) fn events(library: &Arc<Library>, visit: Visit) -> Result<Answer, Refused> {
    // Before the snapshot is read, so that nothing falls between the two.
    let listener = library.hub.listen(&visit.device)?;
    // One round at a time: the next one is not even read until the phone takes this one.
    let (lines, body) = mpsc::channel(1);
    tokio::spawn(tell(Arc::clone(library), visit, listener, lines));
    let mut answer = Response::new(Lines(body).boxed_unsync());
    let headers = answer.headers_mut();
    let kind = HeaderValue::from_static("application/x-ndjson");
    headers.insert(CONTENT_TYPE, kind);
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(answer)
}

/// Until the phone or the library goes.
async fn tell(library: Arc<Library>, visit: Visit, listener: Listener, lines: mpsc::Sender<Bytes>) {
    let visit = Arc::new(visit);
    let hello = json!({
        "type": "hello",
        "server_id": visit.host.computer_id,
        "library_id": library.port.library_id(),
        "api_version": API_VERSION,
    });
    if lines.send(line(&hello)).await.is_err() {
        return;
    }
    let mut alive = interval_at(Instant::now() + ALIVE, ALIVE);
    alive.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut news = News::TooMany;
    loop {
        let round = {
            let (library, visit) = (Arc::clone(&library), Arc::clone(&visit));
            spawn_blocking(move || library.tell(&visit, news)).await
        };
        let told = Instant::now();
        let Ok(round) = round else {
            return;
        };
        if !round.is_empty() && lines.send(round.into()).await.is_err() {
            return;
        }
        news = loop {
            tokio::select! {
                biased;
                () = lines.closed() => return,
                _ = alive.tick() => {
                    if lines.send(line(&json!({"type": "alive"}))).await.is_err() {
                        return;
                    }
                }
                is_open = async {
                    sleep_until(told + TOGETHER).await;
                    listener.wait().await
                } => match is_open {
                    true => break listener.take(),
                    false => return,
                },
            }
        };
    }
}

impl Library {
    fn tell(self: &Arc<Self>, visit: &Visit, news: News) -> Vec<u8> {
        let jobs = match news {
            News::TooMany => {
                let jobs = self.port.jobs(&visit.device).into_iter();
                let jobs: Vec<_> = jobs.map(|job| self.lean(visit, job)).collect();
                return line(&json!({"type": "snapshot", "jobs": jobs})).into();
            }
            News::Of(jobs) => jobs,
        };
        let mut lines = Vec::new();
        for id in jobs {
            let message = match self.port.job(&visit.device, &id) {
                Ok(job) => json!({"type": "job", "job": self.lean(visit, job)}),
                Err(PhoneError::UnknownJob) => json!({"type": "deleted", "id": id}),
                // Nothing is known of it now, and there is more to tell.
                Err(_) => continue,
            };
            lines.extend_from_slice(&line(&message));
        }
        lines
    }
}

fn line(message: &impl Serialize) -> Bytes {
    // No text in JSON has a line end in it.
    let mut text = serde_json::to_vec(message).unwrap_or_default();
    text.push(b'\n');
    text.into()
}

/// Ends when nobody writes any more.
struct Lines(mpsc::Receiver<Bytes>);

impl HttpBody for Lines {
    type Data = Bytes;
    type Error = Box<dyn std::error::Error + Send + Sync>;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        let lines = ready!(self.0.poll_recv(cx));
        Poll::Ready(lines.map(|lines| Ok(Frame::data(lines))))
    }
}
