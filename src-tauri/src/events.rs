//! What the application tells the interface without being asked.

use pt_domain::job::JobId;
use serde::Serialize;

use crate::{components::ComponentView, jobs::JobView, library_info::LibraryInfo, picked::Picked};

/// The event that carries [`JobsMessage`].
pub(crate) const JOBS: &str = "jobs";
/// The event that carries the whole list of components.
pub(crate) const COMPONENTS: &str = "components";
/// The event that carries [`LibraryInfo`], when another library is opened.
pub(crate) const LIBRARY: &str = "library";
/// The event that carries [`DropMessage`].
pub(crate) const DROP: &str = "drop";

/// The job list, kept up to date. A job is always sent complete, so applying a message twice
/// changes nothing and a lost one is made good by the next.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum JobsMessage {
    /// Every job there is.
    Snapshot {
        jobs: Vec<JobView>,
    },
    /// One job is new or changed.
    Job {
        job: Box<JobView>,
    },
    Deleted {
        id: JobId,
    },
}

/// Files over the window. The page hears where they are dropped from here and not from the
/// browser, which would give it their content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum DropMessage {
    Over,
    Left,
    Dropped { items: Vec<Picked> },
}

/// Everything that is sent, each with its event.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub(crate) enum Announcement {
    Jobs(JobsMessage),
    Components(Vec<ComponentView>),
    Library(LibraryInfo),
    Drop(DropMessage),
}

impl Announcement {
    pub(crate) const fn event(&self) -> &'static str {
        match self {
            Self::Jobs(_) => JOBS,
            Self::Components(_) => COMPONENTS,
            Self::Library(_) => LIBRARY,
            Self::Drop(_) => DROP,
        }
    }
}
