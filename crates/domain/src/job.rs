//! Analysis jobs: what was asked, where it stands and how far it got.

use std::{fmt, str::FromStr};

use indexmap::IndexMap;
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
    /// The digits of a date (`20261010`) and of a time (`91503` is 09:15:03), and something to
    /// tell apart the jobs of one second.
    pub fn new(date: u32, time: u32, suffix: u16) -> Self {
        let (date, time) = (date % 100_000_000, time % 1_000_000);
        Self(format!("{date:08}-{time:06}-{suffix:04x}"))
    }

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

impl Progress {
    /// How far the whole job is, 0 to 100, from what each stage usually takes. It never goes back
    /// while the stages follow their order: a stage that is skipped is a jump forward.
    pub fn percent(self) -> u8 {
        let (from, to) = match self.stage {
            Stage::Download => (0, 15),
            Stage::ExtractAudio => (15, 18),
            Stage::SeparateDialogue => (18, 45),
            Stage::Transcribe => (45, 65),
            Stage::RecognizePhones => (65, 92),
            Stage::MeasureProsody => (92, 95),
            Stage::LabelPhenomena => (95, 97),
            Stage::Save => (97, 99),
        };
        let within = f32::from(to - from) * self.fraction.unwrap_or(0.0).clamp(0.0, 1.0);
        from + within as u8
    }
}

/// What a list shows of an analysis without opening it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct JobSummary {
    pub segments: u32,
    pub words: u32,
    pub duration: Option<f64>,
    /// By the key of the phenomenon, which may be one that only earlier versions had.
    #[cfg_attr(feature = "typescript", ts(type = "Record<string, number>"))]
    pub phenomena_counts: IndexMap<String, u32>,
}

/// Something that happened to a job of the library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobEvent {
    /// Created, or anything in it is different.
    Changed(JobId),
    Deleted(JobId),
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
    fn a_new_job_id_is_a_valid_one() {
        let id = JobId::new(20_261_010, 91_503, 0x4b);
        assert_eq!(id.as_str(), "20261010-091503-004b");
        assert_eq!(id.as_str().parse(), Ok(id));
        assert!(JobId::is_valid(
            JobId::new(u32::MAX, u32::MAX, u16::MAX).as_str()
        ));
    }

    #[test]
    fn the_percentage_never_goes_back() {
        let stages = [
            Stage::Download,
            Stage::ExtractAudio,
            Stage::SeparateDialogue,
            Stage::Transcribe,
            Stage::RecognizePhones,
            Stage::MeasureProsody,
            Stage::LabelPhenomena,
            Stage::Save,
        ];
        let steps = [None, Some(0.0), Some(0.4), Some(1.0), Some(7.0)];
        let percents: Vec<u8> = stages
            .into_iter()
            .flat_map(|stage| steps.map(|fraction| Progress { stage, fraction }.percent()))
            .collect();
        assert!(percents.is_sorted(), "{percents:?}");
        assert_eq!((percents[0], percents[percents.len() - 1]), (0, 99));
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
