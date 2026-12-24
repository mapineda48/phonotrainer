//! The `media` protocol: the sound and picture of a job, for `<audio>`, `<video>` and `fetch`.
//!
//! `media://localhost/<job id>/<track>`, which WebView2 spells `http://media.localhost/…`. It is
//! not a server: the web view hands each request to this process and no port is open. The URL
//! names a job and a track, never a path, and a [`MediaLibrary`] says which file that is.

mod protocol;
mod range;

use std::path::PathBuf;

use pt_domain::job::JobId;
use serde::{Deserialize, Serialize};

pub(crate) use protocol::{MediaProtocol, SCHEME};

/// What can be played of a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub(crate) enum Track {
    /// The audio the job was given, as the analysis decoded it.
    Mix,
    /// The separated speech the analysis read.
    Dialogue,
    /// The file the job was made from, with its picture if it has one.
    Original,
}

impl Track {
    fn from_key(key: &str) -> Option<Self> {
        Some(match key {
            "mix" => Self::Mix,
            "dialogue" => Self::Dialogue,
            "original" => Self::Original,
            _ => return None,
        })
    }
}

/// Knows where the files of a job are.
pub(crate) trait MediaLibrary: Send + Sync + 'static {
    /// `None` when there is no such job or it has no such track.
    fn locate(&self, job: &JobId, track: Track) -> Option<PathBuf>;
}

/// The library until `pt-app` stores jobs: there are none.
#[cfg(not(feature = "probe"))]
#[derive(Clone, Copy, Debug)]
pub(crate) struct NoJobs;

#[cfg(not(feature = "probe"))]
impl MediaLibrary for NoJobs {
    fn locate(&self, _job: &JobId, _track: Track) -> Option<PathBuf> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_is_read_from_the_name_the_interface_writes() {
        for track in [Track::Mix, Track::Dialogue, Track::Original] {
            let json = serde_json::to_string(&track).unwrap();
            assert_eq!(Track::from_key(json.trim_matches('"')), Some(track));
        }
        assert_eq!(Track::from_key("../job.json"), None);
    }
}
