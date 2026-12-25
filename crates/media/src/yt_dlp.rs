//! Downloading one video with yt-dlp's standalone program.
//!
//! Only what the user explicitly asks for is downloaded, and it is processed locally.

mod confined;

use std::{
    collections::VecDeque,
    ffi::{OsStr, OsString},
    fs,
    io::{self, BufRead, BufReader, Read},
    path::{Path, PathBuf, absolute},
    process::Command,
    slice,
    sync::Arc,
};

use confined::{Confinement, Guards};
use pt_domain::ports::{
    DownloadError, DownloadRequest, MediaDownloader, Monitor, NameResolver, PortError,
};
use serde::{Deserialize, de::DeserializeOwned};
use tempfile::TempDir;

use crate::{
    Ffmpeg,
    process::{self, ToolError},
};

const YT_DLP: &str = "yt-dlp";

/// Up to 720p is more than enough to see the face, and much faster. H.264 first (every phone
/// decodes it in hardware), then VP9, then any codec, then a single file.
const VIDEO_FORMAT: &str = "bv*[height<=720][vcodec^=avc]+ba/\
                            bv*[height<=720][vcodec~='^vp0?9']+ba/\
                            bv*[height<=720]+ba/b[height<=720]/b";
const AUDIO_FORMAT: &str = "ba/b";
/// Cut in bytes: 80 CJK characters are 240 bytes, and ext4 takes no longer names.
const FILE_NAME: &str = "%(title).120B [%(id)s].%(ext)s";
/// Entries of a playlist, and streams that are live, about to start or just ended (their recording
/// is not complete). `?` lets through the sites that say nothing.
const SINGLE_FINISHED_VIDEO: &str = "!playlist_index & !is_live & live_status!=?is_live & \
                                     live_status!=?is_upcoming & live_status!=?post_live";

/// What yt-dlp is told to print. JSON keeps the lines in ASCII whatever the console's encoding is.
const PAGE: &str = "@pt-page ";
const PLAN: &str = "@pt-plan ";
const PART: &str = "@pt-part ";
const FILE: &str = "@pt-file ";
const LIST: &str = "@pt-list ";

/// A program yt-dlp can use to solve the JavaScript challenges of some sites.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JsRuntime {
    Deno(PathBuf),
    Node(PathBuf),
}

#[derive(Clone, Debug, PartialEq)]
pub enum DownloadEvent {
    /// The site answered: this is the video about to be downloaded.
    Found {
        title: String,
        duration: Option<f64>,
    },
    /// Bytes so far, of the video and the audio together.
    Received { bytes: u64, total: Option<u64> },
    /// Everything arrived; the video and the audio are being put in one file.
    Assembling,
}

#[derive(Clone, Debug)]
pub struct YtDlp {
    program: PathBuf,
    ffmpeg: PathBuf,
    js_runtimes: Vec<JsRuntime>,
    cache: Option<PathBuf>,
    proxy: Option<String>,
    guards: Option<Guards>,
}

impl YtDlp {
    /// `ffmpeg` joins the video and the audio, which most sites serve apart.
    pub fn new(program: impl Into<PathBuf>, ffmpeg: impl Into<PathBuf>) -> Self {
        Self {
            program: absolute_or_same(program.into()),
            ffmpeg: absolute_or_same(ffmpeg.into()),
            js_runtimes: Vec::new(),
            cache: None,
            proxy: None,
            guards: None,
        }
    }

    /// yt-dlp uses only the runtimes given here, the first added first.
    #[must_use]
    pub fn with_js_runtime(mut self, runtime: JsRuntime) -> Self {
        self.js_runtimes.push(match runtime {
            JsRuntime::Deno(path) => JsRuntime::Deno(absolute_or_same(path)),
            JsRuntime::Node(path) => JsRuntime::Node(absolute_or_same(path)),
        });
        self
    }

    /// Where yt-dlp may keep what it learns about a site. Without it, it keeps nothing.
    #[must_use]
    pub fn with_cache(mut self, directory: impl Into<PathBuf>) -> Self {
        self.cache = Some(absolute_or_same(directory.into()));
        self
    }

    /// What a download with limits needs: who says where a host is, and who measures what came.
    /// Without them there is no such download.
    #[must_use]
    pub fn with_guards(mut self, names: Arc<dyn NameResolver>, probe: Ffmpeg) -> Self {
        self.guards = Some(Guards { names, probe });
        self
    }

    /// Every request goes through this proxy, but those of a download with limits.
    #[must_use]
    pub fn with_proxy(mut self, url: impl Into<String>) -> Self {
        self.proxy = Some(url.into());
        self
    }

    /// Sites change and old versions stop working: an error report needs it.
    pub fn version(&self, monitor: &dyn Monitor) -> Result<String, ToolError> {
        let unpacked = private_temp().map_err(run_error)?;
        let mut command = self.command(&unpacked);
        command.args(["--ignore-config", "--version"]);
        let printed = process::output(YT_DLP, command, monitor)?;
        Ok(String::from_utf8_lossy(&printed).trim().to_owned())
    }

    /// [`MediaDownloader::download`], telling more than a fraction.
    pub fn download_with_events(
        &self,
        request: &DownloadRequest<'_>,
        monitor: &dyn Monitor,
        on_event: &mut dyn FnMut(DownloadEvent),
    ) -> Result<PathBuf, DownloadError> {
        match (request.limits, &self.guards) {
            (None, _) => {
                let url = web_link(request.url)?;
                let file = self.run(url, request, None, monitor, on_event);
                file.map_err(DownloadError::from)
            }
            (Some(limits), Some(guards)) => {
                confined::download(self, guards, request, limits, monitor, on_event)
            }
            (Some(_), None) => Err(PortError::Unavailable {
                what: YT_DLP.to_owned(),
                reason: "nothing here can keep a download within limits".to_owned(),
            }
            .into()),
        }
    }

    fn run(
        &self,
        url: &str,
        request: &DownloadRequest<'_>,
        confinement: Option<&Confinement<'_>>,
        monitor: &dyn Monitor,
        on_event: &mut dyn FnMut(DownloadEvent),
    ) -> Result<PathBuf, Ended> {
        let directory = absolute_or_same(request.directory.to_owned());
        fs::create_dir_all(&directory)
            .map_err(|error| PortError::failed("the download folder cannot be created", error))?;
        let unpacked = private_temp().map_err(run_error)?;
        let mut command = self.command(&unpacked);
        // Running in the folder keeps its name out of the file name template, where `%` means
        // something else.
        command
            .args(self.arguments(url, request.audio_only, confinement))
            .current_dir(&directory);
        if let Some(confinement) = confinement {
            confinement.environment(&mut command, &unpacked);
        }
        let printed = process::run(YT_DLP, command, monitor, |stdout| {
            follow(stdout, monitor, on_event, confinement).map_err(Ended::from)
        })?;
        let file = directory.join(printed.ok_or_else(|| no_file(&directory))?);
        if file.is_file() {
            Ok(file)
        } else {
            Err(no_file(&directory).into())
        }
    }

    /// The program is a self-extracting archive. When it is ended it leaves tens of megabytes
    /// behind, so it unpacks into a folder that is deleted with the call.
    fn command(&self, unpacked: &TempDir) -> Command {
        let mut command = Command::new(&self.program);
        for variable in ["TMP", "TEMP", "TMPDIR"] {
            command.env(variable, unpacked.path());
        }
        command
    }

    /// Every argument of a download.
    fn arguments(
        &self,
        url: &str,
        audio_only: bool,
        confinement: Option<&Confinement<'_>>,
    ) -> Vec<OsString> {
        let mut arguments: Vec<OsString> = Vec::new();
        let mut add = |parts: &[&OsStr]| arguments.extend(parts.iter().map(OsString::from));
        let option = |name: &'static str| OsStr::new(name);

        // Nothing from the user's own yt-dlp, and no code from the network.
        add(&[option("--ignore-config")]);
        add(&[option("--no-plugin-dirs")]);
        add(&[option("--no-remote-components")]);
        add(&[option("--no-js-runtimes")]);
        for runtime in &self.js_runtimes {
            let (name, path) = match runtime {
                JsRuntime::Deno(path) => ("deno:", path),
                JsRuntime::Node(path) => ("node:", path),
            };
            let mut value = OsString::from(name);
            value.push(path);
            add(&[option("--js-runtimes"), &value]);
        }
        add(&[option("--ffmpeg-location"), self.ffmpeg.as_os_str()]);
        match &self.cache {
            Some(directory) => add(&[option("--cache-dir"), directory.as_os_str()]),
            None => add(&[option("--no-cache-dir")]),
        }
        match (confinement, &self.proxy) {
            (Some(confinement), _) => {
                let confined = confinement.arguments();
                add(&confined.each_ref().map(OsString::as_os_str));
            }
            (None, Some(proxy)) => add(&[option("--proxy"), OsStr::new(proxy)]),
            (None, None) => {}
        }

        add(&[option("--no-playlist")]);
        add(&[option("--playlist-items"), option("1")]);
        let filter = confinement.map(|its| its.filter(SINGLE_FINISHED_VIDEO));
        let filter = filter.as_deref().unwrap_or(SINGLE_FINISHED_VIDEO);
        add(&[option("--match-filters"), OsStr::new(filter)]);

        let format = if audio_only {
            AUDIO_FORMAT
        } else {
            VIDEO_FORMAT
        };
        let confined = confinement.map(|its| its.format(format));
        add(&[
            option("--format"),
            OsStr::new(confined.as_deref().unwrap_or(format)),
        ]);
        if !audio_only {
            add(&[option("--merge-output-format"), option("mp4")]);
        }
        add(&[option("--output"), option(FILE_NAME)]);

        for argument in ["--quiet", "--no-warnings", "--newline", "--progress"] {
            add(&[option(argument)]);
        }
        add(&[option("--encoding"), option("utf-8")]);
        let part = "%(progress.{status,downloaded_bytes,total_bytes,total_bytes_estimate})j";
        let part = OsString::from(format!("download:{PART}{part}"));
        add(&[option("--progress-template"), &part]);
        for (when, prefix, fields) in [
            (
                "pre_process",
                PAGE,
                "%(.{title,duration,is_live,live_status})j",
            ),
            (
                "before_dl",
                PLAN,
                // With its id, a format of unknown size still counts as one.
                "{\"whole\": %(.{filesize,filesize_approx})j, \"parts\": \
                 %(requested_formats.:.{format_id,filesize,filesize_approx})j}",
            ),
            ("after_move", FILE, "%(filepath)j"),
            ("playlist", LIST, "%(id)j"),
        ] {
            let print = OsString::from(format!("{when}:{prefix}{fields}"));
            add(&[option("--print"), &print]);
        }

        add(&[option("--"), OsStr::new(url)]);
        arguments
    }
}

impl MediaDownloader for YtDlp {
    fn download(
        &self,
        request: &DownloadRequest<'_>,
        monitor: &dyn Monitor,
    ) -> Result<PathBuf, DownloadError> {
        self.download_with_events(request, monitor, &mut |_| ())
    }
}

/// How a run of yt-dlp failed: by itself, or because of what it said.
#[derive(Debug)]
enum Ended {
    Tool(ToolError),
    Download(DownloadError),
}

impl From<ToolError> for Ended {
    fn from(error: ToolError) -> Self {
        Self::Tool(error)
    }
}

impl From<DownloadError> for Ended {
    fn from(error: DownloadError) -> Self {
        Self::Download(error)
    }
}

impl From<PortError> for Ended {
    fn from(error: PortError) -> Self {
        Self::Download(error.into())
    }
}

impl From<Ended> for DownloadError {
    fn from(ended: Ended) -> Self {
        match ended {
            Ended::Tool(error) => error.into(),
            Ended::Download(error) => error,
        }
    }
}

impl From<ToolError> for DownloadError {
    fn from(error: ToolError) -> Self {
        let site_changed = matches!(
            &error,
            ToolError::Failed { stderr, .. } if asks_for_a_later_version(stderr)
        );
        match site_changed {
            true => Self::SiteChanged(error.into()),
            false => Self::Port(error.into()),
        }
    }
}

/// Whether what yt-dlp said is what it says when a site has changed.
///
/// It is read from its text because there is nothing else: every failure ends with code 1. Only an
/// advice hangs on this, so a sentence that a later version writes in another way costs little.
fn asks_for_a_later_version(stderr: &str) -> bool {
    [
        // It ends with this every error that it did not expect.
        "Confirm you are on the latest version",
        // The site gave addresses that do not work: what it asks for them is something new.
        "unable to download video data: HTTP Error 403",
        // `VIDEO_FORMAT` accepts anything, so nothing was found where there is a video.
        "Requested format is not available",
    ]
    .iter()
    .any(|sign| stderr.contains(sign))
}

/// A relative path would be read from the download folder, where yt-dlp runs.
fn absolute_or_same(path: PathBuf) -> PathBuf {
    absolute(&path).unwrap_or(path)
}

fn web_link(text: &str) -> Result<&str, PortError> {
    let link = text.trim();
    let scheme = link.split_once("://").map(|(scheme, _)| scheme);
    match scheme {
        Some(scheme)
            if ["http", "https"]
                .iter()
                .any(|known| scheme.eq_ignore_ascii_case(known)) =>
        {
            Ok(link)
        }
        _ => Err(PortError::BadInput(format!("not a web link: {link}"))),
    }
}

fn private_temp() -> io::Result<TempDir> {
    tempfile::Builder::new().prefix("pt-yt-dlp-").tempdir()
}

fn run_error(source: io::Error) -> ToolError {
    ToolError::Run {
        tool: YT_DLP,
        source,
    }
}

fn no_file(directory: &Path) -> PortError {
    PortError::failed(
        "yt-dlp finished without a file",
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("nothing new in {}", directory.display()),
        ),
    )
}

/// Reads what yt-dlp prints until it ends, and returns the file it names.
fn follow(
    stdout: &mut impl Read,
    monitor: &dyn Monitor,
    on_event: &mut dyn FnMut(DownloadEvent),
    confinement: Option<&Confinement<'_>>,
) -> Result<Option<PathBuf>, DownloadError> {
    let mut stdout = BufReader::new(stdout);
    let mut line = Vec::new();
    let mut parts = Parts::default();
    let mut file = None;
    loop {
        line.clear();
        if stdout.read_until(b'\n', &mut line).map_err(run_error)? == 0 {
            return Ok(file);
        }
        let Some(message) = Message::parse(&String::from_utf8_lossy(&line)) else {
            continue;
        };
        match message {
            Message::Page(page) => {
                page.refuse_live()?;
                if let Some(confinement) = confinement {
                    confinement.allow_page(&page)?;
                }
                on_event(DownloadEvent::Found {
                    title: page.title.unwrap_or_default(),
                    duration: page.duration,
                });
            }
            Message::Playlist => return Err(DownloadError::Playlist),
            Message::Plan(plan) => {
                if let Some(confinement) = confinement {
                    confinement.allow_plan(&plan)?;
                }
                parts = Parts::new(&plan);
            }
            Message::Part(part) => {
                let event = parts.advance(&part);
                if let Some(fraction) = parts.fraction {
                    monitor.progress(fraction);
                }
                on_event(event);
            }
            Message::File(path) => file = Some(path),
        }
    }
}

#[derive(Debug)]
enum Message {
    Page(Page),
    Playlist,
    Plan(Plan),
    Part(Part),
    File(PathBuf),
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Page {
    title: Option<String>,
    duration: Option<f64>,
    is_live: Option<bool>,
    live_status: Option<String>,
}

/// The size of what will be downloaded, and of each format when there are several to join.
#[derive(Debug, Deserialize)]
struct Plan {
    whole: Size,
    parts: Vec<Size>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Size {
    filesize: Option<f64>,
    filesize_approx: Option<f64>,
}

/// The state of the format being downloaded.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Part {
    status: String,
    downloaded_bytes: Option<f64>,
    total_bytes: Option<f64>,
    total_bytes_estimate: Option<f64>,
}

impl Message {
    /// `None` for anything that was not asked for.
    fn parse(line: &str) -> Option<Self> {
        fn json<T: DeserializeOwned>(line: &str, prefix: &str) -> Option<T> {
            let value = line.trim_end().strip_prefix(prefix)?;
            serde_json::from_str(value)
                .inspect_err(|error| tracing::warn!(%error, line, "unexpected line from yt-dlp"))
                .ok()
        }
        if line.starts_with(LIST) {
            return Some(Self::Playlist);
        }
        json(line, PART)
            .map(Self::Part)
            .or_else(|| json(line, PAGE).map(Self::Page))
            .or_else(|| json(line, PLAN).map(Self::Plan))
            .or_else(|| json(line, FILE).map(Self::File))
    }
}

impl Plan {
    fn formats(&self) -> &[Size] {
        match &self.parts[..] {
            [] => slice::from_ref(&self.whole),
            parts => parts,
        }
    }
}

impl Page {
    fn refuse_live(&self) -> Result<(), DownloadError> {
        let status = self.live_status.as_deref();
        if self.is_live == Some(true)
            || matches!(status, Some("is_live" | "is_upcoming" | "post_live"))
        {
            Err(DownloadError::LiveStream)
        } else {
            Ok(())
        }
    }
}

/// The formats of one download, one after another, seen as a single amount of bytes.
#[derive(Debug)]
struct Parts {
    /// Bytes of the parts that are complete.
    finished: u64,
    /// The size of each part still missing, as far as it is known. The first is the current one.
    pending: VecDeque<Option<u64>>,
    /// Never goes back, although estimates of the total do.
    fraction: Option<f32>,
}

impl Default for Parts {
    fn default() -> Self {
        Self {
            finished: 0,
            pending: [None].into(),
            fraction: None,
        }
    }
}

impl Parts {
    fn new(plan: &Plan) -> Self {
        Self {
            pending: plan
                .formats()
                .iter()
                .map(|part| bytes(part.filesize).or(bytes(part.filesize_approx)))
                .collect(),
            ..Self::default()
        }
    }

    fn advance(&mut self, part: &Part) -> DownloadEvent {
        let received = bytes(part.downloaded_bytes).unwrap_or(0);
        let size = bytes(part.total_bytes).or(bytes(part.total_bytes_estimate));
        let mut so_far = self.finished + received;
        if part.status == "finished" {
            let planned = self.pending.pop_front().flatten();
            // A file that was already there is finished without having received a byte.
            self.finished += size.or(planned).unwrap_or(received);
            so_far = self.finished;
            if self.pending.is_empty() {
                self.fraction = Some(1.0);
                return DownloadEvent::Assembling;
            }
        } else if let (Some(current), Some(size)) = (self.pending.front_mut(), size) {
            *current = Some(size.max(received));
        }
        let total = self
            .pending
            .iter()
            .try_fold(self.finished, |sum, size| Some(sum + (*size)?));
        if let Some(total) = total.filter(|total| *total > 0) {
            let fraction = (so_far as f64 / total as f64).min(1.0) as f32;
            self.fraction = Some(self.fraction.map_or(fraction, |best| best.max(fraction)));
        }
        DownloadEvent::Received {
            bytes: so_far,
            total,
        }
    }
}

fn bytes(value: Option<f64>) -> Option<u64> {
    value
        .filter(|value| value.is_finite() && *value > 0.0)
        .map(|value| value as u64)
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, sync::Mutex};

    use pt_domain::ports::Unmonitored;

    use super::*;

    fn yt_dlp() -> YtDlp {
        YtDlp::new("/tools/yt-dlp", "/tools/ffmpeg")
    }

    fn arguments(tool: &YtDlp, audio_only: bool) -> Vec<String> {
        tool.arguments("https://youtu.be/abc", audio_only, None)
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect()
    }

    fn value<'a>(arguments: &'a [String], option: &str) -> Option<&'a str> {
        let position = arguments.iter().position(|argument| argument == option)?;
        Some(&arguments[position + 1])
    }

    /// What `follow` makes of these lines: its result, its events and the fractions reported.
    fn followed(
        lines: &str,
    ) -> (
        Result<Option<PathBuf>, DownloadError>,
        Vec<DownloadEvent>,
        Vec<f32>,
    ) {
        #[derive(Default)]
        struct Fractions(Mutex<Vec<f32>>);
        impl Monitor for Fractions {
            fn progress(&self, fraction: f32) {
                self.0.lock().unwrap().push(fraction);
            }
            fn is_cancelled(&self) -> bool {
                false
            }
        }
        let monitor = Fractions::default();
        let events = RefCell::new(Vec::new());
        let mut on_event = |event| events.borrow_mut().push(event);
        let result = follow(&mut lines.as_bytes(), &monitor, &mut on_event, None);
        (result, events.into_inner(), monitor.0.into_inner().unwrap())
    }

    #[test]
    fn the_format_prefers_h264_then_vp9_then_anything_up_to_720p() {
        let video = arguments(&yt_dlp(), false);
        assert_eq!(
            value(&video, "--format").unwrap(),
            "bv*[height<=720][vcodec^=avc]+ba/bv*[height<=720][vcodec~='^vp0?9']+ba/\
             bv*[height<=720]+ba/b[height<=720]/b"
        );
        assert_eq!(value(&video, "--merge-output-format"), Some("mp4"));
        let audio = arguments(&yt_dlp(), true);
        assert_eq!(value(&audio, "--format"), Some("ba/b"));
        assert_eq!(value(&audio, "--merge-output-format"), None);
    }

    #[test]
    fn the_link_comes_last_and_is_never_an_option() {
        let arguments = arguments(&yt_dlp(), false);
        assert_eq!(
            arguments[arguments.len() - 2..],
            ["--", "https://youtu.be/abc"]
        );
    }

    #[test]
    fn only_the_runtimes_given_are_used_and_no_code_is_downloaded() {
        let plain = arguments(&yt_dlp(), false);
        for option in [
            "--no-js-runtimes",
            "--no-remote-components",
            "--no-plugin-dirs",
        ] {
            assert!(plain.iter().any(|argument| argument == option), "{option}");
        }
        assert!(
            !plain
                .iter()
                .any(|a| a == "--js-runtimes" || a == "--remote-components")
        );

        let deno = absolute("/tools/deno").unwrap();
        let tool = yt_dlp().with_js_runtime(JsRuntime::Deno(deno.clone()));
        let with_deno = arguments(&tool, false);
        assert_eq!(
            value(&with_deno, "--js-runtimes").unwrap(),
            format!("deno:{}", deno.display())
        );
        let cleared = with_deno.iter().position(|a| a == "--no-js-runtimes");
        assert!(cleared < with_deno.iter().position(|a| a == "--js-runtimes"));
    }

    #[test]
    fn a_proxy_and_a_cache_are_used_only_when_given() {
        let plain = arguments(&yt_dlp(), false);
        assert_eq!(value(&plain, "--proxy"), None);
        assert!(plain.iter().any(|argument| argument == "--no-cache-dir"));
        let tool = yt_dlp()
            .with_proxy("http://127.0.0.1:9")
            .with_cache("/cache");
        let confined = arguments(&tool, false);
        assert_eq!(value(&confined, "--proxy"), Some("http://127.0.0.1:9"));
        assert!(value(&confined, "--cache-dir").is_some());
    }

    #[test]
    fn only_web_links_are_downloaded() {
        let folder = tempfile::tempdir().unwrap();
        for url in [
            "/home/me/video.webm",
            "video.mp4",
            "--exec=x",
            "file:///etc/passwd",
            "",
        ] {
            let request = DownloadRequest {
                url,
                audio_only: false,
                directory: folder.path(),
                limits: None,
            };
            assert!(
                matches!(
                    yt_dlp().download(&request, &Unmonitored),
                    Err(DownloadError::Port(PortError::BadInput(_)))
                ),
                "{url}"
            );
        }
        assert_eq!(
            web_link(" HTTPS://youtu.be/abc\n").unwrap(),
            "HTTPS://youtu.be/abc"
        );
    }

    #[test]
    fn video_and_audio_are_one_download() {
        let (file, events, fractions) = followed(
            r#"@pt-page {"title": "A \u00f1 video", "duration": 60, "live_status": "not_live"}
@pt-plan {"whole": {}, "parts": [{"format_id": "136", "filesize": 300}, {"filesize_approx": 100.4}]}
@pt-part {"status": "downloading", "downloaded_bytes": 150, "total_bytes": 300}
@pt-part {"status": "finished", "downloaded_bytes": 300, "total_bytes": 300}
@pt-part {"status": "downloading", "downloaded_bytes": 50, "total_bytes": 100}
@pt-part {"status": "finished", "downloaded_bytes": 100, "total_bytes": 100}
@pt-file "C:\\clips\\A \u00f1 video [abc].mp4"
"#,
        );
        assert_eq!(
            file.unwrap().unwrap(),
            Path::new("C:\\clips\\A ñ video [abc].mp4")
        );
        let received = |bytes| DownloadEvent::Received {
            bytes,
            total: Some(400),
        };
        assert_eq!(
            events,
            [
                DownloadEvent::Found {
                    title: "A ñ video".into(),
                    duration: Some(60.0)
                },
                received(150),
                received(300),
                received(350),
                DownloadEvent::Assembling,
            ]
        );
        assert_eq!(fractions, [0.375, 0.75, 0.875, 1.0]);
    }

    #[test]
    fn an_unknown_size_reports_bytes_and_no_fraction() {
        let (_, events, fractions) = followed(
            r#"@pt-plan {"whole": {}, "parts": [{"format_id": "0"}, {"filesize": 100}]}
@pt-part {"status": "downloading", "downloaded_bytes": 5000}
"#,
        );
        assert_eq!(
            events,
            [DownloadEvent::Received {
                bytes: 5000,
                total: None
            }]
        );
        assert!(fractions.is_empty());
    }

    #[test]
    fn progress_never_goes_back_when_the_estimate_grows() {
        let (_, _, fractions) = followed(
            r#"@pt-plan {"whole": {}, "parts": []}
@pt-part {"status": "downloading", "downloaded_bytes": 500, "total_bytes_estimate": 1000.5}
@pt-part {"status": "downloading", "downloaded_bytes": 600, "total_bytes_estimate": 2000.5}
@pt-part {"status": "downloading", "downloaded_bytes": 1500, "total_bytes_estimate": 2000.5}
"#,
        );
        assert_eq!(fractions, [0.5, 0.5, 0.75]);
    }

    #[test]
    fn a_file_already_downloaded_is_reused() {
        let (file, events, _) = followed(
            "@pt-page {\"title\": \"a\"}\n@pt-plan {\"whole\": {}, \"parts\": []}\n\
             @pt-part {\"status\": \"finished\", \"total_bytes\": 399501}\n\
             @pt-file \"a [abc].mp4\"\r\n",
        );
        assert_eq!(file.unwrap().unwrap(), Path::new("a [abc].mp4"));
        assert_eq!(events.last(), Some(&DownloadEvent::Assembling));
    }

    #[test]
    fn streams_and_playlists_are_refused_by_what_they_are() {
        for page in [
            r#"{"is_live": true}"#,
            r#"{"live_status": "is_live"}"#,
            r#"{"live_status": "is_upcoming"}"#,
            r#"{"live_status": "post_live"}"#,
        ] {
            let (result, events, _) = followed(&format!("@pt-page {page}\n"));
            assert!(matches!(result, Err(DownloadError::LiveStream)), "{page}");
            assert!(events.is_empty());
        }
        let (recorded, ..) = followed("@pt-page {\"live_status\": \"was_live\"}\n");
        assert!(recorded.unwrap().is_none());
        let (list, ..) = followed("@pt-list \"PL123\"\n");
        assert!(matches!(list, Err(DownloadError::Playlist)));
    }

    /// The sentences are those of yt-dlp 2026.12.12.
    #[test]
    fn a_site_that_changed_is_told_from_a_video_that_cannot_be_had() {
        let failed = |stderr: &str| {
            DownloadError::from(ToolError::Failed {
                tool: YT_DLP,
                code: Some(1),
                stderr: stderr.to_owned(),
            })
        };
        for stderr in [
            "ERROR: [youtube] abc: Failed to extract any player response; please report this issue \
             on  https://github.com/yt-dlp/yt-dlp/issues?q= , filling out the appropriate issue \
             template. Confirm you are on the latest version using  yt-dlp -U",
            "ERROR: unable to download video data: HTTP Error 403: Forbidden",
            "ERROR: [youtube] abc: Requested format is not available. Use --list-formats for a \
             list of available formats",
        ] {
            assert!(
                matches!(failed(stderr), DownloadError::SiteChanged(_)),
                "{stderr}"
            );
        }
        for stderr in [
            "ERROR: [youtube] abc: Private video. Sign in if you've been granted access",
            "ERROR: Unsupported URL: https://example.org/",
            "ERROR: unable to download video data: HTTP Error 404: Not Found",
            "",
        ] {
            assert!(matches!(failed(stderr), DownloadError::Port(_)), "{stderr}");
        }
        assert!(matches!(
            DownloadError::from(ToolError::Cancelled),
            DownloadError::Port(PortError::Cancelled)
        ));
    }

    #[test]
    fn lines_that_were_not_asked_for_are_ignored() {
        let (result, events, _) =
            followed("[download] 100% of 3MiB\n@pt-part not json\n@pt-new {}\n\n");
        assert!(result.unwrap().is_none() && events.is_empty());
    }
}
