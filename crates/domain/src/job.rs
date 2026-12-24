//! Analysis jobs: what was asked, where it stands and how far it got.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

/// `YYYYMMDD-HHMMSS-xxxx`. It names a directory, so nothing else is accepted.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(try_from = "String", into = "String")]
#[cfg_attr(feature = "typescript", ts(type = "string"))]
pub struct JobId(String);

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0:?} is not a job id")]
pub struct InvalidJobId(pub String);

impl JobId {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn is_valid(id: &str) -> bool {
        let bytes = id.as_bytes();
        bytes.len() == 20
            && bytes.iter().enumerate().all(|(i, b)| match i {
                8 | 15 => *b == b'-',
                16.. => matches!(b, b'0'..=b'9' | b'a'..=b'f'),
                _ => b.is_ascii_digit(),
            })
    }
}

impl FromStr for JobId {
    type Err = InvalidJobId;

    fn from_str(id: &str) -> Result<Self, InvalidJobId> {
        id.to_owned().try_into()
    }
}

impl TryFrom<String> for JobId {
    type Error = InvalidJobId;

    fn try_from(id: String) -> Result<Self, InvalidJobId> {
        if Self::is_valid(&id) {
            Ok(Self(id))
        } else {
            Err(InvalidJobId(id))
        }
    }
}

impl From<JobId> for String {
    fn from(id: JobId) -> String {
        id.0
    }
}

impl fmt::Display for JobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    Running,
    Done,
    Error,
    Cancelled,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum WhisperModel {
    Tiny,
    Base,
    #[default]
    Small,
    Medium,
}

impl WhisperModel {
    /// From the smallest to the largest.
    pub const ALL: [Self; 4] = [Self::Tiny, Self::Base, Self::Small, Self::Medium];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Tiny => "tiny",
            Self::Base => "base",
            Self::Small => "small",
            Self::Medium => "medium",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(default)]
pub struct AnalysisOptions {
    pub whisper_model: WhisperModel,
    pub language: String,
    /// Isolate the dialogue from music and effects before analyzing.
    pub separate_dialogue: bool,
}

impl Default for AnalysisOptions {
    fn default() -> Self {
        Self {
            whisper_model: WhisperModel::default(),
            language: "en".into(),
            separate_dialogue: true,
        }
    }
}

/// The steps of a job, in the order they run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Download,
    ExtractAudio,
    SeparateDialogue,
    Transcribe,
    RecognizePhones,
    MeasureProsody,
    LabelPhenomena,
    Save,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Progress {
    pub stage: Stage,
    /// 0 to 1 within the stage; `None` when the stage cannot tell.
    pub fraction: Option<f32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_id_can_only_name_its_own_directory() {
        assert!("20261010-091503-4be1".parse::<JobId>().is_ok());
        for id in [
            "",
            "..",
            "20261010-091503-4BE1",
            "20261010-091503-4be1/",
            "20261010_091503-4be1",
        ] {
            assert_eq!(id.parse::<JobId>(), Err(InvalidJobId(id.into())));
        }
        assert!(serde_json::from_str::<JobId>("\"../../etc\"").is_err());
    }

    #[test]
    fn missing_options_take_their_default() {
        let options: AnalysisOptions =
            serde_json::from_str("{\"whisper_model\":\"tiny\"}").unwrap();
        assert_eq!(options.whisper_model, WhisperModel::Tiny);
        assert!(options.separate_dialogue);
        assert_eq!(options.language, "en");
    }
}
