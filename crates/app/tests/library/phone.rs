//! The library as paired phones see it, and what they may do with it.

use std::{
    collections::HashMap,
    env, fs,
    io::{self, Read, Seek, SeekFrom},
    net::IpAddr,
    ops::Deref,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use pt_app::{
    library::{Library, Request},
    phone::PhoneAccess,
};
use pt_domain::{
    job::{JobEvent, JobId, JobStatus, Stage},
    ports::{
        MediaInspector, NameResolver, PhoneLibrary, PortError,
        phone_library::{
            Allowed, ArtifactName, Deletion, DeviceId, FileOffer, Made, MediaFacts, MediaKind,
            NewLink, PhoneError, PhoneJob, PhoneSource, ProblemCode, ReceivedFile, RequestKey,
            Site,
        },
    },
};

use serde_json::Value;

use crate::fakes::{Place, a_link, at_work, finished, until};

const LINK: &str = "https://youtu.be/abc";

/// Every host is public but the ones that say otherwise. Nothing asks the network.
#[derive(Default)]
pub(crate) struct Names(Mutex<HashMap<String, &'static str>>);

impl NameResolver for Names {
    fn addresses(&self, host: &str) -> io::Result<Vec<IpAddr>> {
        let moved = self.0.lock().unwrap().get(host).copied();
        let address = match host {
            _ if moved.is_some() => moved.unwrap(),
            "router.example" => "192.168.1.1", // hygiene: test-vector
            "nobody.example" => return Err(io::ErrorKind::TimedOut.into()),
            _ => "8.8.8.8", // hygiene: test-vector
        };
        Ok(vec![address.parse().unwrap()])
    }
}

/// Finds a video in anything, unless its name has `odd`.
#[derive(Default)]
pub(crate) struct Inspector(AtomicUsize);

fn a_video() -> MediaFacts {
    MediaFacts {
        codec: Some("h264".into()),
        width: Some(1280),
        height: Some(720),
        rotation: 90,
        start_offset_ms: -20,
        duration_s: Some(3.0),
        ..MediaFacts::unknown(MediaKind::Video)
    }
}

impl MediaInspector for Inspector {
    fn inspect(&self, media: &Path) -> Result<MediaFacts, PortError> {
        self.0.fetch_add(1, Ordering::Relaxed);
        match media.to_string_lossy().contains("odd") {
            true => Err(PortError::failed("ffprobe did not finish", "exit code 1")),
            false => Ok(a_video()),
        }
    }
}

/// A library with its phones.
struct Link {
    phones: PhoneAccess,
    library: Arc<Library>,
    names: Arc<Names>,
    inspector: Arc<Inspector>,
}

impl Deref for Link {
    type Target = PhoneAccess;

    fn deref(&self) -> &PhoneAccess {
        &self.phones
    }
}

fn open(place: &Place) -> Link {
    let library = Arc::new(place.open());
    let names = Arc::<Names>::default();
    let inspector = Arc::<Inspector>::default();
    Link {
        phones: PhoneAccess::new(library.clone(), names.clone(), inspector.clone()),
        library,
        names,
        inspector,
    }
}

impl Link {
    /// Waits until a job ends, and gives it as its phone sees it.
    fn ended(&self, device: &DeviceId, id: &JobId) -> PhoneJob {
        finished(&self.library, id);
        self.job(device, id).unwrap()
    }

    fn ask(&self, request: &RequestKey, url: &str) -> Result<Made, PhoneError> {
        let link = NewLink {
            url: url.into(),
            audio_only: false,
            separate_dialogue: None,
        };
        self.add_link(request, &link)
    }
}

fn phone(number: u8) -> DeviceId {
    DeviceId::new(format!("dev_{number}"))
}

/// The request `number` of a phone.
fn key(device: &DeviceId, number: u8) -> RequestKey {
    RequestKey {
        device: device.clone(),
        id: format!("00000000-0000-4000-8000-0000000000{number:02X}")
            .parse()
            .unwrap(),
    }
}

/// A file that arrived whole, in a folder of the link.
fn received(place: &Place, name: &str) -> ReceivedFile {
    let path = place.path("arrived.part");
    fs::write(&path, "a video").unwrap();
    ReceivedFile {
        offer: FileOffer {
            name: name.into(),
            bytes: 7,
            sha256: [0xab; 32],
        },
        path,
        separate_dialogue: Some(false),
    }
}

fn problem(job: &PhoneJob) -> ProblemCode {
    job.problem.unwrap().code
}

#[test]
fn a_link_becomes_an_analysis_with_its_files() {
    let place = Place::new();
    let link = open(&place);
    let me = phone(1);
    let request = key(&me, 1);
    let made = link.ask(&request, &format!("  {LINK}\n")).unwrap();
    assert!(made.is_new && made.job.own);
    let id = made.job.id;

    let job = link.ended(&me, &id);
    assert_eq!((job.status, job.percent), (JobStatus::Done, 100));
    assert_eq!((job.progress, job.queue_position), (None, None));
    assert_eq!(job.title.as_deref(), Some("A title abc"));
    let source = PhoneSource::Link {
        url: LINK.into(),
        site: Site::Youtube,
        audio_only: false,
    };
    assert_eq!(job.source, source);
    assert_eq!(job.client_request_id.as_ref(), Some(&request.id));
    assert_eq!(job.problem, None);
    // Whole seconds: 2026-10-10T09:15:03+00:00.
    assert!(
        [&job.created, &job.started.unwrap(), &job.finished.unwrap()]
            .iter()
            .all(|date| date.len() == 25 && date.ends_with("+00:00"))
    );
    let facts = job.analysis.unwrap();
    assert_eq!(facts.rules_version, Some(7));
    assert_eq!(facts.phonotrainer_version.as_deref(), Some("0.2.0"));
    assert!(facts.dialogue_separation && job.separate_dialogue);
    assert_eq!(job.summary.unwrap().phenomena_counts["flapping"], 2);
    let names: Vec<_> = job.artifacts.iter().map(|a| a.name).collect();
    assert_eq!(names, ArtifactName::ALL);

    for artifact in job.artifacts {
        let mut file = link.open(&id, artifact.name).unwrap();
        assert_eq!(Some(file.stamp), artifact.file);
        assert_eq!(file.media_type, artifact.media_type);
        let mut content = String::new();
        file.content.read_to_string(&mut content).unwrap();
        assert_eq!(content.len() as u64, file.stamp.bytes);
        file.content.seek(SeekFrom::Start(2)).unwrap();
        let mut rest = String::new();
        file.content.read_to_string(&mut rest).unwrap();
        assert_eq!(rest, content[2..]);
    }
}

#[test]
fn a_phone_is_told_only_what_is_its_own() {
    let place = Place::new();
    let link = open(&place);
    let (mine, other) = (phone(1), phone(2));
    let id = link.ask(&key(&mine, 1), LINK).unwrap().job.id;
    finished(&link.library, &id);
    let here = link.library.create(place.file("broken.mp4")).unwrap().id;
    finished(&link.library, &here);

    let seen = link.job(&other, &id).unwrap();
    assert!(!seen.own && seen.client_request_id.is_none());
    assert_eq!(seen.artifacts.len(), 4);
    // The one thing that any phone may do with any job.
    let only_delete_finished = Allowed {
        delete_finished: true,
        ..Allowed::default()
    };
    assert_eq!(seen.allowed, only_delete_finished);
    // Another phone may use the same id for something else.
    assert_eq!(
        link.requested(&key(&other, 1)),
        Err(PhoneError::UnknownRequest)
    );
    assert_eq!(link.requested(&key(&mine, 1)).unwrap().id, id);

    let failed = link.job(&mine, &here).unwrap();
    assert_eq!(failed.allowed, Allowed::default());
    for refused in [
        link.delete(&mine, &here),
        link.cancel(&mine, &here).map(drop),
        link.rerun(&key(&mine, 2), &here, None).map(drop),
    ] {
        assert_eq!(refused, Err(PhoneError::NotOwnJob));
    }
    let ids: Vec<_> = link.jobs(&mine).into_iter().map(|job| job.id).collect();
    let mut in_order = vec![id, here];
    in_order.sort();
    assert_eq!(ids, in_order);
}

#[test]
fn a_repeated_request_gives_its_job_and_another_one_does_not() {
    let place = Place::new();
    let link = open(&place);
    let me = phone(1);
    let id = link.ask(&key(&me, 1), LINK).unwrap().job.id;
    let again = link.ask(&key(&me, 1), LINK).unwrap();
    assert!(!again.is_new);
    assert_eq!(again.job.id, id);
    let conflict = Err(PhoneError::KeyConflict);
    assert_eq!(link.ask(&key(&me, 1), "https://youtu.be/def"), conflict);
    let file = received(&place, "clip.mp4");
    assert_eq!(
        link.offer(&key(&me, 1), &file.offer, 0),
        Err(PhoneError::KeyConflict)
    );
    assert_eq!(link.add_file(&key(&me, 1), file.clone()), conflict);
    assert!(file.path.is_file());

    let sent = link.add_file(&key(&me, 2), file.clone()).unwrap();
    assert!(sent.is_new && !file.path.exists());
    let known = link.offer(&key(&me, 2), &file.offer, 0).unwrap();
    assert_eq!(known.unwrap().id, sent.job.id);
    // It arrived twice.
    let twice = received(&place, "clip.mp4");
    let again = link.add_file(&key(&me, 2), twice.clone()).unwrap();
    assert_eq!((again.is_new, &again.job.id), (false, &sent.job.id));
    assert!(twice.path.is_file());
    for (name, bytes, sha256) in [
        ("other.mp4", 7, [0xab; 32]),
        ("clip.mp4", 8, [0xab; 32]),
        ("clip.mp4", 7, [0xcd; 32]),
    ] {
        let offer = FileOffer {
            name: name.into(),
            bytes,
            sha256,
        };
        assert_eq!(
            link.offer(&key(&me, 2), &offer, 0),
            Err(PhoneError::KeyConflict)
        );
    }
    assert_eq!(link.ask(&key(&me, 2), LINK), conflict);
    assert_eq!(link.jobs(&me).len(), 2);
}

#[test]
fn requests_at_the_same_time_make_one_job() {
    let place = Place::new();
    let link = open(&place);
    let me = phone(1);
    let made: Vec<Made> = thread::scope(|scope| {
        let asked = [(); 8].map(|()| scope.spawn(|| link.ask(&key(&me, 1), LINK).unwrap()));
        asked.map(|asked| asked.join().unwrap()).into()
    });
    assert_eq!(made.iter().filter(|made| made.is_new).count(), 1);
    assert_eq!(link.jobs(&me).len(), 1);
}

#[test]
fn a_file_is_kept_with_its_job_and_runs_again_from_there() {
    let place = Place::new();
    let link = open(&place);
    let me = phone(1);
    let file = received(&place, "Mr. broken.mp4");
    let old = link.add_file(&key(&me, 1), file).unwrap().job;
    let failed = link.ended(&me, &old.id);
    assert_eq!(failed.title.as_deref(), Some("Mr. broken"));
    let source = PhoneSource::Upload {
        file_name: "Mr. broken.mp4".into(),
    };
    assert_eq!(failed.source, source);
    assert_eq!(problem(&failed), ProblemCode::ProcessingFailed);
    assert_eq!(failed.progress.unwrap().stage, Stage::Transcribe);
    assert!(!failed.separate_dialogue && failed.artifacts.is_empty());
    assert!(failed.allowed.rerun && failed.allowed.delete);
    assert_eq!(
        link.open(&old.id, ArtifactName::Analysis).unwrap_err(),
        PhoneError::ArtifactNotReady
    );

    let option = link.rerun(&key(&me, 2), &old.id, Some(true));
    assert_eq!(option, Err(PhoneError::InvalidOption));
    let made = link.rerun(&key(&me, 2), &old.id, None).unwrap();
    assert!(made.is_new);
    assert_eq!(made.job.rerun_of.as_ref(), Some(&old.id));
    assert_eq!(link.job(&me, &old.id), Err(PhoneError::UnknownJob));
    // The answer was lost.
    let again = link.rerun(&key(&me, 2), &old.id, None).unwrap();
    assert_eq!((again.is_new, &again.job.id), (false, &made.job.id));
    let other = "20261224-120000-0001".parse().unwrap();
    let conflict = Err(PhoneError::KeyConflict);
    assert_eq!(link.rerun(&key(&me, 2), &other, None), conflict);

    let failed = link.ended(&me, &made.job.id);
    assert_eq!(failed.source, source);
    let folder = place.root().join(failed.id.as_str());
    fs::remove_dir_all(folder.join("media")).unwrap();
    let gone = link.rerun(&key(&me, 3), &failed.id, None);
    assert_eq!(gone, Err(PhoneError::SourceGone));
    assert_eq!(link.delete(&me, &failed.id), Ok(()));
    assert_eq!(link.delete(&me, &failed.id), Err(PhoneError::UnknownJob));
}

#[test]
fn a_file_that_cannot_come_is_refused_before_it_is_sent() {
    let place = Place::new();
    let link = open(&place);
    let me = phone(1);
    let offer = |name: &str, bytes| FileOffer {
        name: name.into(),
        bytes,
        sha256: [0; 32],
    };
    let max = link.limits().max_bytes;
    for (file, reserved, error) in [
        (offer("clip.exe", 1), 0, PhoneError::UnsupportedType),
        (offer("../clip.mp4", 1), 0, PhoneError::InvalidRequest),
        (offer("clip.mp4", 0), 0, PhoneError::InvalidRequest),
        (offer("clip.mp4", max + 1), 0, PhoneError::TooLarge),
        (offer("clip.mp4", 1), u64::MAX, PhoneError::NoSpace),
    ] {
        assert_eq!(link.offer(&key(&me, 1), &file, reserved), Err(error));
    }
    assert!(link.free_bytes().is_some());

    let missing = ReceivedFile {
        path: place.path("nothing"),
        ..received(&place, "clip.mp4")
    };
    let failed = link.add_file(&key(&me, 1), missing);
    assert_eq!(failed, Err(PhoneError::ServerError));
    assert!(link.jobs(&me).is_empty());
}

#[test]
fn a_link_is_checked_when_it_comes_and_when_it_runs_again() {
    let place = Place::new();
    let link = open(&place);
    let me = phone(1);
    for (url, error) in [
        ("youtu.be/abc", PhoneError::InvalidUrl),
        ("file:///etc/passwd", PhoneError::InvalidUrl),
        ("https://me:secret@example.org/a", PhoneError::InvalidUrl),
        ("https://router.example/a", PhoneError::RefusedAddress),
        ("http://127.0.0.1:8080/a", PhoneError::RefusedAddress),
        ("https://nobody.example/a", PhoneError::CannotCheckLink),
    ] {
        assert_eq!(link.ask(&key(&me, 1), url), Err(error), "{url}");
    }
    assert!(link.jobs(&me).is_empty());

    let url = "https://moves.example/broken";
    let id = link.ask(&key(&me, 1), url).unwrap().job.id;
    let failed = link.ended(&me, &id);
    assert_eq!(problem(&failed), ProblemCode::DownloadForbidden);
    assert_eq!((failed.title, failed.artifacts.len()), (None, 0));
    let moved = [("moves.example".to_owned(), "127.0.0.1")];
    link.names.0.lock().unwrap().extend(moved);
    let refused = link.rerun(&key(&me, 2), &id, None);
    assert_eq!(refused, Err(PhoneError::RefusedAddress));
    assert!(link.job(&me, &id).is_ok());

    link.names.0.lock().unwrap().clear();
    let sound = link.rerun(&key(&me, 2), &id, Some(true)).unwrap().job;
    let audio_only = |job: &PhoneJob| match job.source {
        PhoneSource::Link { audio_only, .. } => audio_only,
        _ => panic!("{:?}", job.source),
    };
    assert!(audio_only(&sound));
    finished(&link.library, &sound.id);
    let as_before = link.rerun(&key(&me, 3), &sound.id, None).unwrap().job;
    assert!(audio_only(&as_before));
}

#[test]
fn only_the_downloads_of_phones_have_limits() {
    let place = Place::new();
    let link = open(&place);
    let me = phone(1);
    let here = link.library.create(a_link(LINK)).unwrap().id;
    finished(&link.library, &here);
    let id = link.ask(&key(&me, 1), "https://x.com/a/broken").unwrap();
    finished(&link.library, &id.job.id);
    assert_eq!(place.fake.limited(), [false, true]);
    // Whoever is at the computer runs it again: the link is still one that a phone chose.
    let again = link.library.rerun(&id.job.id, &Request::default()).unwrap();
    finished(&link.library, &again.id);
    let again = link.library.rerun(&again.id, &Request::default()).unwrap();
    finished(&link.library, &again.id);
    assert_eq!(place.fake.limited(), [false, true, true, true]);
    assert!(!link.job(&me, &again.id).unwrap().own);
}

#[test]
fn a_download_that_is_refused_says_why() {
    let place = Place::new();
    let link = open(&place);
    let me = phone(1);
    for (number, (sign, code)) in (1..).zip([
        ("refused", ProblemCode::RefusedAddress),
        ("too-long", ProblemCode::TooLong),
        ("no-space", ProblemCode::NoSpace),
        ("unsupported", ProblemCode::UnsupportedSite),
        ("private", ProblemCode::DownloadUnavailable),
        ("unreachable", ProblemCode::Network),
        ("live", ProblemCode::LiveStream),
        ("playlist", ProblemCode::Playlist),
        ("changed", ProblemCode::DownloadForbidden),
    ]) {
        let url = format!("https://example.org/{sign}");
        let id = link.ask(&key(&me, number), &url).unwrap().job.id;
        let job = link.ended(&me, &id);
        assert_eq!(problem(&job), code, "{sign}");
        assert_eq!(job.progress.unwrap().stage, Stage::Download);
    }
}

#[test]
fn a_job_waits_for_what_only_the_computer_can_install() {
    let place = Place::new();
    let link = open(&place);
    let me = phone(1);
    place.fake.lack(true);
    let id = link.ask(&key(&me, 1), LINK).unwrap().job.id;
    assert_eq!(problem(&link.ended(&me, &id)), ProblemCode::ToolMissing);
    place.fake.lack(false);
    let again = link.rerun(&key(&me, 2), &id, None).unwrap().job.id;
    assert_eq!(link.ended(&me, &again).status, JobStatus::Done);
}

#[test]
fn a_phone_cancels_what_has_not_finished() {
    let place = Place::new();
    let link = open(&place);
    let me = phone(1);
    let running = link.ask(&key(&me, 1), "https://x.com/a/slow").unwrap().job;
    until("the first job runs", || {
        link.job(&me, &running.id).unwrap().status == JobStatus::Running
    });
    let waiting = link.ask(&key(&me, 2), LINK).unwrap().job;
    assert_eq!(waiting.queue_position, Some(1));
    assert_eq!((waiting.title, waiting.progress), (None, None));
    assert_eq!(link.delete(&me, &waiting.id), Err(PhoneError::NotDeletable));
    let refused = link.rerun(&key(&me, 3), &waiting.id, None);
    assert_eq!(refused, Err(PhoneError::NotRerunnable));

    let cancelled = link.cancel(&me, &waiting.id).unwrap();
    assert_eq!(cancelled.status, JobStatus::Cancelled);
    assert_eq!(problem(&cancelled), ProblemCode::Cancelled);
    assert_eq!(link.cancel(&me, &waiting.id).unwrap(), cancelled);
    link.cancel(&me, &running.id).unwrap();
    assert_eq!(
        problem(&link.ended(&me, &running.id)),
        ProblemCode::Cancelled
    );

    let done = link.ask(&key(&me, 4), LINK).unwrap().job.id;
    finished(&link.library, &done);
    assert_eq!(link.cancel(&me, &done), Err(PhoneError::AlreadyFinished));
    assert_eq!(link.delete(&me, &done), Err(PhoneError::NotDeletable));
}

#[test]
fn any_phone_deletes_a_finished_analysis_of_this_library() {
    let place = Place::new();
    let link = open(&place);
    let me = phone(1);
    let here = link.library.library_job(&place);
    let folder = place.analysis("elsewhere");
    let imported = link.library.import(&folder).unwrap().id;
    let library = link.library_id().to_owned();
    let changed = Err(PhoneError::LibraryChanged);
    assert_eq!(link.delete_finished("lib_other", &here), changed);
    assert_eq!(link.delete_finished(&library, &here), Ok(Deletion::Deleted));
    let gone = Ok(Deletion::AlreadyGone);
    assert_eq!(link.delete_finished(&library, &here), gone);
    let seen = link.job(&me, &imported).unwrap();
    assert_eq!((seen.source.kind(), seen.allowed.rerun), ("import", false));
    assert_eq!(seen.media, Some(MediaFacts::unknown(MediaKind::None)));
    assert_eq!(
        link.delete_finished(&library, &imported),
        Ok(Deletion::LeftTheList)
    );
    assert!(folder.join("analysis.json").is_file());

    let failed = link.library.create(place.file("broken.mp4")).unwrap().id;
    finished(&link.library, &failed);
    let refused = Err(PhoneError::NotFinished);
    assert_eq!(link.delete_finished(&library, &failed), refused);
}

trait Finished {
    /// An analysis of a file of this computer.
    fn library_job(&self, place: &Place) -> JobId;
}

impl Finished for Library {
    fn library_job(&self, place: &Place) -> JobId {
        let id = self.create(place.file("clip.mp4")).unwrap().id;
        assert_eq!(finished(self, &id).status(), JobStatus::Done);
        id
    }
}

#[test]
fn an_open_file_can_be_read_to_its_end_after_its_job_is_deleted() {
    let place = Place::new();
    let link = open(&place);
    let me = phone(1);
    let id = link.ask(&key(&me, 1), LINK).unwrap().job.id;
    let job = link.ended(&me, &id);
    let mut files: Vec<_> = job
        .artifacts
        .iter()
        .map(|artifact| link.open(&id, artifact.name).unwrap())
        .collect();
    let mut start = [0; 2];
    files[0].content.read_exact(&mut start).unwrap();

    let library = link.library_id().to_owned();
    assert_eq!(link.delete_finished(&library, &id), Ok(Deletion::Deleted));
    let gone = link.open(&id, ArtifactName::Analysis).unwrap_err();
    assert_eq!(gone, PhoneError::UnknownJob);
    for (i, mut file) in files.into_iter().enumerate() {
        let mut rest = Vec::new();
        file.content.read_to_end(&mut rest).unwrap();
        let already = if i == 0 { 2 } else { 0 };
        assert_eq!(rest.len() as u64, file.stamp.bytes - already);
    }
    let folder = place.root().join(id.as_str());
    until("its folder goes", || !folder.exists());
}

/// Until version 0.2.0 a document said why the dialogue was not separated with the words of
/// whatever had failed.
#[test]
fn an_old_document_does_not_say_where_things_are() {
    let place = Place::new();
    let link = open(&place);
    let id = link.library.library_job(&place);
    let path = place.root().join(id.as_str()).join("analysis.json");
    let mut document: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let model = place.path("model.onnx");
    let error = format!("RuntimeError: {} is not there", model.display());
    document["meta"]["dialogue_separation"]["error"] = error.into();
    let old = document.to_string();
    fs::write(&path, &old).unwrap();

    let mut file = link.open(&id, ArtifactName::Analysis).unwrap();
    file.content.seek(SeekFrom::Start(1)).unwrap();
    let mut sent = "{".to_owned();
    file.content.read_to_string(&mut sent).unwrap();
    assert_eq!(sent.len() as u64, file.stamp.bytes);
    assert_eq!(sent.len(), old.len());
    let sent: Value = serde_json::from_str(&sent).unwrap();
    let error = &mut document["meta"]["dialogue_separation"]["error"];
    let instead = sent["meta"]["dialogue_separation"]["error"].as_str();
    assert_eq!(instead.unwrap().trim_end(), "the separator failed");
    *error = instead.into();
    assert_eq!(sent, document);
    assert_eq!(fs::read_to_string(&path).unwrap(), old);

    fs::write(&path, "nothing that is known").unwrap();
    let refused = link.open(&id, ArtifactName::Analysis).unwrap_err();
    assert_eq!(refused, PhoneError::ArtifactNotReady);
}

#[test]
fn the_original_is_examined_once() {
    let place = Place::new();
    let link = open(&place);
    let me = phone(1);
    let id = link.library.library_job(&place);
    assert_eq!(link.job(&me, &id).unwrap().media, None);
    assert_eq!(link.examine(&id), Ok(a_video()));
    assert_eq!(link.job(&me, &id).unwrap().media, Some(a_video()));
    drop(link);
    let link = open(&place);
    assert_eq!(link.examine(&id), Ok(a_video()));
    assert_eq!(link.inspector.0.load(Ordering::Relaxed), 0);

    // The file is of whoever is at the computer, who may do anything with it.
    fs::write(place.path("clip.mp4"), "another video").unwrap();
    assert_eq!(link.job(&me, &id).unwrap().media, None);
    assert_eq!(link.examine(&id), Ok(a_video()));
    assert_eq!(link.inspector.0.load(Ordering::Relaxed), 1);
    fs::remove_file(place.path("clip.mp4")).unwrap();
    let job = link.job(&me, &id).unwrap();
    assert_eq!(job.media, Some(a_video()));
    let original = job.artifacts.last().unwrap();
    assert_eq!(
        (original.name, original.file),
        (ArtifactName::Original, None)
    );
    let refused = link.open(&id, ArtifactName::Original).unwrap_err();
    assert_eq!(refused, PhoneError::ArtifactNotReady);

    let odd = link.library.create(place.file("odd.mp3")).unwrap().id;
    finished(&link.library, &odd);
    let unknown = MediaFacts::unknown(MediaKind::Audio);
    assert_eq!(link.examine(&odd), Ok(unknown));
    assert_eq!(link.job(&me, &odd).unwrap().media, None);
    let refused = link.open(&odd, ArtifactName::Original).unwrap_err();
    assert_eq!(refused, PhoneError::UnknownArtifact);
}

#[test]
fn a_phone_hears_about_every_job_until_the_library_closes() {
    let place = Place::new();
    let link = open(&place);
    let news = link.subscribe();
    assert_eq!(news.wait(Duration::ZERO), Some(Vec::new()));
    let id = link.ask(&key(&phone(1), 1), LINK).unwrap().job.id;
    let patience = Duration::from_secs(20);
    let heard = news.wait(patience).unwrap();
    assert_eq!(heard, [JobEvent::Changed(id.clone())]);
    finished(&link.library, &id);
    link.library.delete(&id).unwrap();
    let started = Instant::now();
    while !news
        .wait(patience)
        .unwrap()
        .contains(&JobEvent::Deleted(id.clone()))
    {
        assert!(started.elapsed() < patience);
    }
    link.library.close();
    while let Some(heard) = news.wait(patience) {
        assert!(!heard.is_empty());
    }
}

/// Rule 4.6 of the contract, over everything that the port gives.
#[test]
fn nothing_that_comes_out_says_where_things_are_or_who_uses_them() {
    let place = Place::new();
    let link = open(&place);
    let (me, other) = (phone(1), phone(2));
    let mut out = Vec::new();
    let news = link.subscribe();

    link.library.library_job(&place);
    link.library.import(&place.analysis("elsewhere")).unwrap();
    for name in ["broken.mp4", "panics.mp4"] {
        let id = link.library.create(place.file(name)).unwrap().id;
        finished(&link.library, &id);
    }
    // The window accepts these.
    let with_user = a_link("https://me:secret@example.org/clip");
    let id = link.library.create(with_user).unwrap().id;
    finished(&link.library, &id);
    for (number, url) in (1..).zip([
        LINK,
        "https://x.com/a/broken",
        "https://x.com/a/private",
        "https://router.example/a",
    ]) {
        let made = link.ask(&key(&me, number), url);
        out.push(format!("{made:?}"));
        if let Ok(made) = made {
            finished(&link.library, &made.job.id);
        }
    }
    let sent = link.add_file(&key(&me, 9), received(&place, "broken.mp4"));
    let sent = sent.unwrap().job.id;
    finished(&link.library, &sent);
    out.push(format!("{:?}", link.rerun(&key(&me, 10), &sent, None)));
    let slow = link.library.create(place.file("slow.mp4")).unwrap().id;
    at_work(&link.library, &slow);

    let ids: Vec<JobId> = link.jobs(&me).into_iter().map(|job| job.id).collect();
    assert_eq!(ids.len(), 10);
    for id in &ids {
        out.push(format!("{:?}", link.examine(id)));
        for name in ArtifactName::ALL {
            let opened = link.open(id, name);
            out.push(format!("{opened:?}"));
            if let Ok(mut file) = opened {
                let mut content = String::new();
                file.content.read_to_string(&mut content).unwrap();
                out.push(content);
            }
        }
        for device in [&me, &other] {
            out.push(format!("{:?}", link.job(device, id)));
        }
        out.push(format!("{:?}", link.cancel(&other, id)));
    }
    link.library.cancel(&slow).unwrap();
    finished(&link.library, &slow);
    out.push(format!("{:?}", link.jobs(&me)));
    out.push(format!("{:?} {link:?}", link.limits(), link = link.phones));
    out.push(link.library_id().to_owned());
    out.push(link.reference().unwrap());
    out.push(format!("{:?}", news.wait(Duration::ZERO)));
    out.extend(PhoneError::ALL.map(|error| format!("{error:?} {error} {}", error.code())));

    let root = place.root();
    let folder = root.parent().and_then(Path::file_name).unwrap();
    let mut secrets = vec![
        // However a path is written, this part of it is the same.
        folder.to_str().unwrap().to_owned(),
        "somebody".to_owned(),
        "secret".to_owned(),
        "exit code".to_owned(),
        "arrived.part".to_owned(),
    ];
    if let Some(home) = env::home_dir() {
        secrets.push(home.to_string_lossy().into_owned());
        secrets.push(home.to_string_lossy().replace('\\', "\\\\"));
    }
    for variable in ["USERNAME", "USER"] {
        secrets.extend(env::var(variable).ok().filter(|name| name.len() > 3));
    }
    for text in &out {
        for secret in &secrets {
            assert!(!text.contains(secret.as_str()), "{secret} is in {text}");
        }
    }
}
