//! What a phone tells the computer to do with a job (`android/docs/server-contract.md`, 6.5, 6.7
//! and 6.11).

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use hyper::{StatusCode, body::Incoming};
use pt_domain::{
    job::JobId,
    ports::phone_library::{
        Deletion, DeviceId, InvalidRequestId, Made, NewLink, PhoneError, RequestId, RequestKey,
    },
};
use serde::Deserialize;
use serde_json::json;
use tokio::{task::spawn_blocking, time::Instant};

use super::{Library, Visit, read_order, refused::Refused};
use crate::answer::{Answer, Refusal, empty, json};

/// Deleting cannot be undone: a phone that was lost, or that is wrong, does not empty a library in
/// a moment (4.7).
const DELETIONS: usize = 20;
const DELETIONS_WINDOW: Duration = Duration::from_secs(10 * 60);

#[derive(Deserialize)]
struct LinkOrder {
    client_request_id: String,
    url: String,
    #[serde(default)]
    audio_only: Option<bool>,
    #[serde(default)]
    separate_dialogue: Option<bool>,
}

#[derive(Deserialize)]
struct RerunOrder {
    client_request_id: String,
    #[serde(default)]
    audio_only: Option<bool>,
}

#[derive(Deserialize)]
struct DeleteOrder {
    client_request_id: String,
}

pub(super) fn request_id(id: &str) -> Result<RequestId, Refused> {
    id.parse()
        .map_err(|InvalidRequestId| PhoneError::InvalidRequest.into())
}

fn job_id(id: &str) -> Result<JobId, Refused> {
    id.parse().map_err(|_| PhoneError::UnknownJob.into())
}

pub(super) const fn status_of(is_new: bool) -> StatusCode {
    if is_new {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    }
}

pub(super) async fn add_link(
    library: &Arc<Library>,
    visit: &Arc<Visit>,
    body: &mut Incoming,
) -> Result<Answer, Refused> {
    let order: LinkOrder = read_order(body).await?;
    let request = visit.request(request_id(&order.client_request_id)?);
    // A key is of one thing, and there it is of a file that has not arrived yet.
    if library.uploads.is_open(&request.id) {
        return Err(PhoneError::KeyConflict.into());
    }
    let link = NewLink {
        url: order.url,
        audio_only: order.audio_only.unwrap_or(false),
        separate_dialogue: order.separate_dialogue,
    };
    let (library, visit) = (Arc::clone(library), Arc::clone(visit));
    spawn_blocking(move || {
        let Made { job, is_new } = library.port.add_link(&request, &link)?;
        let content = json!({"job": library.shown(&visit, job), "created": is_new});
        Ok(json(status_of(is_new), &content))
    })
    .await?
}

pub(super) async fn rerun(
    library: &Arc<Library>,
    visit: &Arc<Visit>,
    id: &str,
    body: &mut Incoming,
) -> Result<Answer, Refused> {
    let id = job_id(id)?;
    let order: RerunOrder = read_order(body).await?;
    let request = visit.request(request_id(&order.client_request_id)?);
    if library.uploads.is_open(&request.id) {
        return Err(PhoneError::KeyConflict.into());
    }
    let (library, visit) = (Arc::clone(library), Arc::clone(visit));
    spawn_blocking(move || {
        let Made { job, is_new } = library.port.rerun(&request, &id, order.audio_only)?;
        let content = json!({"job": library.shown(&visit, job), "replaced": id});
        Ok(json(status_of(is_new), &content))
    })
    .await?
}

pub(super) async fn cancel(
    library: &Arc<Library>,
    visit: &Arc<Visit>,
    id: &str,
) -> Result<Answer, Refused> {
    let id = job_id(id)?;
    let (library, visit) = (Arc::clone(library), Arc::clone(visit));
    spawn_blocking(move || match library.port.cancel(&visit.device, &id) {
        Ok(job) => {
            let content = json!({"job": library.shown(&visit, job)});
            Ok(json(StatusCode::OK, &content))
        }
        // The phone keeps the analysis instead of the order.
        Err(PhoneError::AlreadyFinished) => {
            let job = library.port.job(&visit.device, &id)?;
            Err(Refused::from(PhoneError::AlreadyFinished).with("job", library.shown(&visit, job)))
        }
        Err(error) => Err(error.into()),
    })
    .await?
}

pub(super) async fn delete(
    library: &Arc<Library>,
    visit: &Visit,
    id: &str,
) -> Result<Answer, Refused> {
    let id = job_id(id)?;
    let (library, device) = (Arc::clone(library), visit.device.clone());
    spawn_blocking(move || library.port.delete(&device, &id)).await??;
    Ok(empty(StatusCode::NO_CONTENT))
}

pub(super) async fn delete_finished(
    library: &Arc<Library>,
    visit: &Visit,
    id: &str,
    body: &mut Incoming,
) -> Result<Answer, Refused> {
    library.deletions.count(&visit.device)?;
    let id: JobId = id.parse().map_err(|_| PhoneError::InvalidRequest)?;
    let computer = visit.query("server_id")?;
    let of_library = visit.query("library_id")?.to_owned();
    let order: DeleteOrder = read_order(body).await?;
    let request = request_id(&order.client_request_id)?;
    if computer != visit.host.computer_id {
        return Err(Refusal::DifferentComputer.into());
    }
    let deletion = {
        let (library, id) = (Arc::clone(library), id.clone());
        spawn_blocking(move || library.port.delete_finished(&of_library, &id)).await?
    };
    let deletion = deletion.map_err(|error| match error {
        PhoneError::LibraryChanged => {
            Refused::from(error).with("library_id", library.port.library_id())
        }
        error => error.into(),
    })?;
    // Any phone can delete what any other made. Whoever misses something finds here which one did.
    tracing::info!(
        job = id.as_str(),
        ?deletion,
        device = visit.caller.device_id.short(),
        request = &request.as_str()[..8],
        "a phone deleted a finished analysis"
    );
    let imported = match deletion {
        Deletion::Deleted => Some(false),
        Deletion::LeftTheList => Some(true),
        Deletion::AlreadyGone => None,
    };
    let content = json!({
        "job_id": id,
        "already_gone": deletion == Deletion::AlreadyGone,
        "imported": imported,
    });
    Ok(json(StatusCode::OK, &content))
}

/// When each phone asked to delete something, lately.
#[derive(Default)]
pub(super) struct Deletions(Mutex<HashMap<DeviceId, VecDeque<Instant>>>);

impl Deletions {
    fn count(&self, device: &DeviceId) -> Result<(), Refused> {
        let mut asked = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let times = asked.entry(device.clone()).or_default();
        while times
            .front()
            .is_some_and(|time| time.elapsed() >= DELETIONS_WINDOW)
        {
            times.pop_front();
        }
        match times.front() {
            Some(first) if times.len() >= DELETIONS => {
                let wait = DELETIONS_WINDOW.saturating_sub(first.elapsed());
                Err(Refused::from(Refusal::RateLimited).retry_after(wait))
            }
            _ => {
                times.push_back(Instant::now());
                Ok(())
            }
        }
    }
}

impl Visit {
    pub(super) fn request(&self, id: RequestId) -> RequestKey {
        RequestKey {
            device: self.device.clone(),
            id,
        }
    }

    /// One of the ids that go in an address. They have nothing that has to be written otherwise
    /// there.
    fn query(&self, name: &str) -> Result<&str, Refused> {
        let query = self.head.uri.query().unwrap_or_default();
        query
            .split('&')
            .filter_map(|part| part.split_once('='))
            .find(|(its, _)| *its == name)
            .map(|(_, value)| value)
            .filter(|value| {
                let is_of_an_id = |byte: u8| byte.is_ascii_alphanumeric() || b"_-".contains(&byte);
                (1..=64).contains(&value.len()) && value.bytes().all(is_of_an_id)
            })
            .ok_or_else(|| PhoneError::InvalidRequest.into())
    }
}
