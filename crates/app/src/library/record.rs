//! The record of a job on disk, `job.json`.
//!
//! It is the one the Python application wrote, with `error_code` and `stage` added. It is kept as
//! it was read, so that whatever another version left there is still there after a change.

use std::path::{Path, PathBuf};

use pt_domain::{
    Analysis,
    job::{AnalysisOptions, JobId, JobStatus, JobSummary, Stage},
};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::{
    Request,
    job::{FailureCode, KnownMedia, Source},
};

/// The folder, inside that of a job, of what it downloaded.
pub(super) const MEDIA: &str = "media";

/// `origin` of what a phone asked for. The Python application wrote it too.
const PHONE: &str = "phone";

/// The engine of the documents that do not name theirs.
const FIRST_PHONE_ENGINE: &str = "espeak";

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Record(Map<String, Value>);

impl Record {
    pub(super) fn new(name: &str, source: &Source, options: Value, created: &str) -> Self {
        let mut record = Self(Map::new());
        record.set("source", name);
        record.set("status", json!(JobStatus::Queued));
        record.set("options", options);
        record.set("created", created);
        match source {
            Source::File(path) => record.set("media_path", path.to_string_lossy()),
            Source::Link { url, audio_only } => {
                record.set("source_url", url.as_str());
                record.set("audio_only", *audio_only);
            }
            Source::Upload { bytes, sha256 } => {
                record.set("upload_bytes", *bytes);
                record.set("upload_sha256", sha256.as_deref());
                record.set_from_phone();
            }
            Source::Folder(path) => record.set("result_dir_override", path.to_string_lossy()),
        }
        record
    }

    pub(super) fn from_json(json: &[u8]) -> serde_json::Result<Self> {
        serde_json::from_slice(json).map(Self)
    }

    pub(super) fn to_json(&self) -> serde_json::Result<Vec<u8>> {
        serde_json::to_vec_pretty(&self.0)
    }

    /// `None` as well when it holds something else than expected: one strange field must not hide
    /// a whole analysis.
    fn get<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        read(self.0.get(key)?)
    }

    fn get_within<T: DeserializeOwned>(&self, object: &str, key: &str) -> Option<T> {
        read(self.0.get(object)?.get(key)?)
    }

    fn set(&mut self, key: &str, value: impl Into<Value>) {
        self.0.insert(key.to_owned(), value.into());
    }

    pub(super) fn name(&self) -> String {
        self.get("source").unwrap_or_default()
    }

    pub(super) fn status(&self) -> JobStatus {
        match self.0.get("status") {
            None => JobStatus::Done,
            Some(status) => read(status).unwrap_or(JobStatus::Error),
        }
    }

    pub(super) fn source(&self) -> Source {
        if let Some(folder) = self.imported_from() {
            return Source::Folder(folder);
        }
        match self.get("source_url") {
            Some(url) => Source::Link {
                url,
                audio_only: self.get("audio_only").unwrap_or_default(),
            },
            // A phone sends files and links, and cannot name a file of this computer.
            None if self.says_phone() => Source::Upload {
                bytes: self.get("upload_bytes"),
                sha256: self.get("upload_sha256"),
            },
            None => Source::File(self.get("media_path").unwrap_or_default()),
        }
    }

    fn says_phone(&self) -> bool {
        self.get::<String>("origin").as_deref() == Some(PHONE)
    }

    pub(super) fn is_from_phone(&self) -> bool {
        self.says_phone() || self.device_id().is_some()
    }

    /// The folder of an analysis that is not in the library's.
    pub(super) fn imported_from(&self) -> Option<PathBuf> {
        self.get("result_dir_override")
    }

    pub(super) fn options(&self) -> AnalysisOptions {
        let defaults = AnalysisOptions::default();
        let option = "options";
        AnalysisOptions {
            whisper_model: self
                .get_within(option, "whisper_model")
                .unwrap_or(defaults.whisper_model),
            language: self
                .get_within(option, "language")
                .unwrap_or(defaults.language),
            separate_dialogue: self
                .get_within(option, "separate_dialogue")
                .unwrap_or(defaults.separate_dialogue),
        }
    }

    pub(super) fn created(&self) -> String {
        self.get("created").unwrap_or_default()
    }

    pub(super) fn started(&self) -> Option<String> {
        self.get("started")
    }

    pub(super) fn finished(&self) -> Option<String> {
        self.get("finished")
    }

    pub(super) fn stage(&self) -> Option<Stage> {
        self.get("stage")
    }

    /// Only meaningful in a job that failed. Python kept a text and no code.
    pub(super) fn failure(&self) -> FailureCode {
        self.get("error_code").unwrap_or(FailureCode::Unknown)
    }

    pub(super) fn summary(&self) -> Option<JobSummary> {
        self.get("summary")
    }

    pub(super) fn phone_engine(&self) -> Option<String> {
        self.0.get("meta")?.as_object()?;
        let engine = self.get_within("meta", "phone_engine");
        Some(engine.unwrap_or_else(|| FIRST_PHONE_ENGINE.to_owned()))
    }

    pub(super) fn rules_version(&self) -> Option<u32> {
        self.get_within("meta", "rules_version")
    }

    pub(super) fn phonotrainer_version(&self) -> Option<String> {
        self.get_within("meta", "phonotrainer_version")
    }

    pub(super) fn has_dialogue(&self) -> bool {
        let separation: Option<Value> = self.get_within("meta", "dialogue_separation");
        separation.is_some_and(|separation| separation["applied"] == true)
    }

    pub(super) fn rerun_of(&self) -> Option<JobId> {
        self.get("rerun_of")
    }

    pub(super) fn device_id(&self) -> Option<String> {
        self.get("device_id")
    }

    pub(super) fn client_request_id(&self) -> Option<String> {
        self.get("client_request_id")
    }

    /// The media, if it is still there. What was downloaded is looked for in the folder of the
    /// job, `folder`, even if the record says another place: the library may have been moved.
    pub(super) fn media(&self, folder: &Path) -> Option<PathBuf> {
        let recorded: String = self.get("media_path")?;
        let own = folder.join(MEDIA).join(self.media_name()?);
        [folder.join(recorded), own]
            .into_iter()
            .find(|path| path.is_file())
    }

    pub(super) fn media_name(&self) -> Option<String> {
        let recorded: String = self.get("media_path")?;
        let name = recorded.rsplit(['/', '\\']).next().unwrap_or_default();
        (!name.is_empty()).then(|| name.to_owned())
    }

    pub(super) fn media_facts(&self) -> Option<KnownMedia> {
        self.get("media_facts")
    }

    pub(super) fn set_media_facts(&mut self, known: &KnownMedia) {
        self.set("media_facts", json!(known));
    }

    pub(super) fn set_id(&mut self, id: &JobId) {
        // The first field, for whoever opens the file.
        self.0.shift_insert(0, "id".to_owned(), json!(id));
    }

    pub(super) fn set_name(&mut self, name: &str) {
        self.set("source", name);
    }

    /// A file inside the folder of the job.
    pub(super) fn set_own_media(&mut self, file_name: &str) {
        self.set("media_path", format!("{MEDIA}/{file_name}"));
    }

    pub(super) fn set_from_phone(&mut self) {
        self.set("origin", PHONE);
    }

    pub(super) fn set_request(&mut self, request: &Request) {
        if let Some(id) = &request.device_id {
            self.set("device_id", id.as_str());
        }
        if let Some(id) = &request.client_request_id {
            self.set("client_request_id", id.to_ascii_lowercase());
        }
    }

    pub(super) fn set_rerun_of(&mut self, id: &JobId) {
        self.set("rerun_of", json!(id));
    }

    pub(super) fn set_stage(&mut self, stage: Stage) {
        self.set("stage", json!(stage));
    }

    pub(super) fn start(&mut self, now: &str) {
        self.set("status", json!(JobStatus::Running));
        self.set("started", now);
    }

    /// Everything a list says of an analysis comes from here, so that it need not be opened.
    pub(super) fn finish(&mut self, analysis: &Analysis, now: &str) {
        self.end(JobStatus::Done, now);
        self.set("meta", json!(analysis.meta));
        let words = analysis
            .segments
            .iter()
            .map(|s| s.words.len())
            .sum::<usize>();
        self.set(
            "summary",
            json!({
                "segments": analysis.segments.len(),
                "words": words,
                "duration": analysis.meta.duration,
                "phenomena_counts": analysis.summary.phenomena_counts,
            }),
        );
    }

    pub(super) fn fail(&mut self, code: FailureCode, now: &str) {
        self.end(JobStatus::Error, now);
        self.set("error", code.message());
        self.set("error_code", json!(code));
    }

    pub(super) fn cancel(&mut self, now: &str) {
        self.end(JobStatus::Cancelled, now);
    }

    fn end(&mut self, status: JobStatus, now: &str) {
        self.set("status", json!(status));
        self.set("finished", now);
    }
}

fn read<T: DeserializeOwned>(value: &Value) -> Option<T> {
    T::deserialize(value).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the Python application wrote it, with a field it never had.
    const PYTHON: &str = r#"{
  "id": "20260726-120000-ab12",
  "source": "clip.mp4",
  "status": "done",
  "options": {
    "whisper_model": "base",
    "phone_engine": "wav2vec2",
    "language": "en",
    "attraction": null
  },
  "media_path": "/home/someone/old/20260726-120000-ab12/media/clip.mp4",
  "source_url": null,
  "audio_only": false,
  "result_dir_override": null,
  "created": "2026-07-26T12:00:00+00:00",
  "started": "2026-07-26T12:00:01+00:00",
  "finished": "2026-07-26T12:05:00+00:00",
  "progress": [
    {
      "at": "2026-07-26T12:00:01+00:00",
      "message": "Extracting audio…"
    }
  ],
  "error": null,
  "meta": {
    "source": "clip.mp4",
    "attraction": true
  },
  "summary": {
    "segments": 2,
    "words": 5,
    "duration": 3.0,
    "phenomena_counts": {
      "flapping": 1,
      "a_phenomenon_of_another_version": 2
    }
  },
  "origin": "phone",
  "invented": {
    "by": "another version"
  }
}"#;

    #[test]
    fn a_record_of_the_python_application_is_understood_and_kept_whole() {
        let record = Record::from_json(PYTHON.as_bytes()).unwrap();
        assert_eq!(record.status(), JobStatus::Done);
        assert_eq!(record.options().whisper_model.key(), "base");
        assert!(record.options().separate_dialogue);
        assert_eq!(record.phone_engine().as_deref(), Some("espeak"));
        assert_eq!(record.rules_version(), None);
        assert!(!record.has_dialogue());
        assert!(record.is_from_phone());
        let sent = Source::Upload {
            bytes: None,
            sha256: None,
        };
        assert_eq!(record.source(), sent);
        assert_eq!(record.media_name().as_deref(), Some("clip.mp4"));
        let summary = record.summary().unwrap();
        assert_eq!((summary.segments, summary.words), (2, 5));
        assert_eq!(summary.phenomena_counts.len(), 2);
        assert_eq!(
            String::from_utf8(record.to_json().unwrap()).unwrap(),
            PYTHON
        );
    }

    #[test]
    fn a_strange_field_does_not_hide_the_rest() {
        let json = r#"{"status": "paused", "summary": 7, "options": [], "source": null,
                       "error": "RuntimeError: /home/someone", "stage": "dancing"}"#;
        let record = Record::from_json(json.as_bytes()).unwrap();
        assert_eq!(record.status(), JobStatus::Error);
        assert_eq!(record.failure(), FailureCode::Unknown);
        assert_eq!(record.options(), AnalysisOptions::default());
        assert_eq!((record.stage(), record.summary()), (None, None));
        assert_eq!(record.source(), Source::File(PathBuf::new()));
        assert!(Record::from_json(b"[]").is_err());
    }

    #[test]
    fn media_the_job_owns_is_found_after_moving_the_library() {
        let folder = tempfile::tempdir().unwrap();
        let record = Record::from_json(PYTHON.as_bytes()).unwrap();
        assert_eq!(record.media(folder.path()), None);
        let media = folder.path().join(MEDIA).join("clip.mp4");
        std::fs::create_dir(media.parent().unwrap()).unwrap();
        std::fs::write(&media, "").unwrap();
        assert_eq!(record.media(folder.path()), Some(media.clone()));

        let mut record = record;
        record.set_own_media("clip.mp4");
        assert_eq!(record.media(folder.path()).unwrap(), media);
    }
}
