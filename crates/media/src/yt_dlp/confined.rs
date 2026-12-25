//! A download that somebody who is not at this computer asked for ([`DownloadRequest::limits`]).
//!
//! What yt-dlp is told, what is looked at before the first byte of the video, and what is looked
//! at once it is here. How its connections are watched is in [`crate::gate`].
//!
//! What this does not cover, besides what is said there:
//!
//! - "Public" is what the address says. The one that the router of this network has on the
//!   internet is public, and so may be the IPv6 ones of the devices behind it.
//! - The names are asked to the resolver of this computer, which hears about them.
//! - Any port of a public address is allowed: some sites serve their videos in strange ones.
//! - Node runs what YouTube sends without a limit on its connections (Deno has one).
//! - The list of extractors is of yt-dlp, whose later versions may add one whose links can name any
//!   host. It could then read pages of the internet, and no others.
//! - A site that sends little by little holds the queue until somebody cancels the job.
//! - The connections are direct: where only a proxy leads out, a phone cannot ask for a video.

use std::{
    collections::HashSet,
    ffi::OsString,
    fmt,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

use pt_domain::{
    ports::{DownloadError, DownloadRequest, Monitor, NameResolver, PhoneLimits, PortError},
    web::{LinkError, WebLink},
};
use tempfile::TempDir;

use super::{DownloadEvent, Ended, Page, Plan, YtDlp, asks_for_a_later_version, bytes};
use crate::{Ffmpeg, ffmpeg::SELF_CONTAINED, gate::Gate, process::ToolError};

/// `generic` reads any page and follows what it finds in it, and the links of Mediasite may name
/// any host. The rest are each for one site.
const EXTRACTORS: &str = "default,-generic,-mediasite.*";
/// What yt-dlp downloads by itself. For RTMP, RTSP and others it runs programs that know of no
/// proxy.
const PROTOCOLS: &str = "[protocol~='^(https?|m3u8(_native)?|http_dash_segments)$']";
/// A site rounds the seconds, and the container adds some.
const DURATION_MARGIN: f64 = 5.0;

/// What a download with limits needs, besides yt-dlp.
#[derive(Clone)]
pub(super) struct Guards {
    pub(super) names: Arc<dyn NameResolver>,
    pub(super) probe: Ffmpeg,
}

impl fmt::Debug for Guards {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Guards").finish_non_exhaustive()
    }
}

/// One download with limits, while it runs.
#[derive(Debug)]
pub(super) struct Confinement<'a> {
    limits: PhoneLimits,
    gate: Gate,
    directory: &'a Path,
}

/// Also stops the program when more comes than there is room for.
struct Bounded<'a> {
    monitor: &'a dyn Monitor,
    gate: &'a Gate,
}

impl Monitor for Bounded<'_> {
    fn progress(&self, fraction: f32) {
        self.monitor.progress(fraction);
    }

    fn is_cancelled(&self) -> bool {
        self.monitor.is_cancelled() || self.gate.is_spent()
    }
}

pub(super) fn download(
    tool: &YtDlp,
    guards: &Guards,
    request: &DownloadRequest<'_>,
    limits: PhoneLimits,
    monitor: &dyn Monitor,
    on_event: &mut dyn FnMut(DownloadEvent),
) -> Result<PathBuf, DownloadError> {
    let link = WebLink::parse(request.url)
        .map_err(|error| PortError::BadInput(format!("not a link to download: {error}")))?;
    // It was checked when the phone asked for it, which may be hours ago.
    link.check(&*guards.names).map_err(|error| match error {
        LinkError::Refused => DownloadError::RefusedAddress,
        LinkError::Invalid | LinkError::Unresolved => {
            DownloadError::Network(PortError::failed("the link could not be checked", error))
        }
    })?;
    let before = files_in(request.directory);
    // The pages, and what is asked for twice, come out of an eighth more.
    let budget = limits.max_bytes.saturating_add(limits.max_bytes / 8);
    let gate = Gate::open(Arc::clone(&guards.names), budget)
        .map_err(|error| PortError::failed("the download could not be confined", error))?;
    let confinement = Confinement {
        limits,
        gate,
        directory: request.directory,
    };
    let bounded = Bounded {
        monitor,
        gate: &confinement.gate,
    };
    let result = tool
        .run(
            link.as_str(),
            request,
            Some(&confinement),
            &bounded,
            on_event,
        )
        .map_err(|ended| confinement.reason(ended, monitor.is_cancelled()))
        .and_then(|file| {
            confinement.allow_file(&file, &guards.probe, monitor)?;
            Ok(file)
        });
    let is_refused = matches!(
        result,
        Err(DownloadError::RefusedAddress | DownloadError::TooLong | DownloadError::NoSpace)
    );
    if is_refused {
        for path in files_in(request.directory).difference(&before) {
            if let Err(error) = fs::remove_file(path) {
                tracing::warn!(%error, "a piece of a refused download stays");
            }
        }
    }
    result
}

impl Confinement<'_> {
    pub(super) fn arguments(&self) -> [OsString; 8] {
        [
            "--proxy",
            &self.gate.url(),
            "--use-extractors",
            EXTRACTORS,
            // Never a program of the user, which would connect by itself.
            "--downloader",
            "native",
            // What came may be a list that names files of this computer.
            "--postprocessor-args",
            &format!("ffmpeg_i:-format_whitelist {SELF_CONTAINED}"),
        ]
        .map(OsString::from)
    }

    pub(super) fn format(&self, format: &str) -> String {
        format!("({format}){PROTOCOLS}")
    }

    pub(super) fn filter(&self, filter: &str) -> String {
        let limit = self.limits.max_link_duration.as_secs();
        format!("{filter} & duration<=?{limit}")
    }

    /// The programs that yt-dlp starts learn of the proxy from here.
    pub(super) fn environment(&self, command: &mut Command, empty: &TempDir) {
        let proxy = self.gate.url();
        for name in ["http_proxy", "https_proxy", "all_proxy"] {
            command.env(name, &proxy);
            command.env(name.to_ascii_uppercase(), &proxy);
        }
        for name in ["no_proxy", "NO_PROXY"] {
            command.env_remove(name);
        }
        // Some extractors use PhantomJS, a whole browser, when they find it. Those that
        // PhonoTrainer chose are given by their path. A yt-dlp installed with pip is a script, and
        // finds its Python this way.
        if !is_script(Path::new(command.get_program())) {
            command.env("PATH", empty.path());
        }
    }

    pub(super) fn allow_page(&self, page: &Page) -> Result<(), DownloadError> {
        let limit = self.limits.max_link_duration.as_secs_f64();
        match page.duration {
            Some(duration) if duration > limit => Err(DownloadError::TooLong),
            // Without one, it is measured when it is here.
            _ => Ok(()),
        }
    }

    pub(super) fn allow_plan(&self, plan: &Plan) -> Result<(), DownloadError> {
        self.allow_plan_with(plan, fs4::available_space(self.directory).ok())
    }

    fn allow_plan_with(&self, plan: &Plan, free: Option<u64>) -> Result<(), DownloadError> {
        let parts = plan.formats();
        let sizes = || {
            let sizes = parts.iter();
            sizes.map(|size| bytes(size.filesize).or(bytes(size.filesize_approx)))
        };
        if sizes().flatten().fold(0, u64::saturating_add) > self.limits.max_bytes {
            return Err(DownloadError::TooLong);
        }
        let total = sizes()
            .try_fold(0u64, |sum, size| Some(sum.saturating_add(size?)))
            .unwrap_or(self.limits.max_bytes);
        // The video and the audio are there until the file with both is whole.
        let copies = if parts.len() > 1 { 2 } else { 1 };
        let needed = total
            .saturating_mul(copies)
            .saturating_add(self.limits.min_free_bytes);
        match free {
            Some(free) if free < needed => Err(DownloadError::NoSpace),
            _ => Ok(()),
        }
    }

    /// The site may have said nothing, or something else.
    fn allow_file(
        &self,
        file: &Path,
        probe: &Ffmpeg,
        monitor: &dyn Monitor,
    ) -> Result<(), DownloadError> {
        let size = fs::metadata(file)
            .map_err(|error| PortError::failed("the download cannot be read", error))?;
        if size.len() > self.limits.max_bytes {
            return Err(DownloadError::TooLong);
        }
        let limit = self.limits.max_link_duration.as_secs_f64() + DURATION_MARGIN;
        let duration = probe.probe(file, monitor).map_err(PortError::from)?;
        match duration.duration {
            Some(duration) if duration <= limit => Ok(()),
            // One that nobody knows may be of days.
            _ => Err(DownloadError::TooLong),
        }
    }

    /// Why it ended. `cancelled` is that somebody asked for it.
    fn reason(&self, ended: Ended, cancelled: bool) -> DownloadError {
        match ended {
            _ if self.gate.is_spent() && !cancelled => DownloadError::TooLong,
            Ended::Download(error) => error,
            Ended::Tool(ToolError::Failed { .. }) if self.gate.has_refused() => {
                DownloadError::RefusedAddress
            }
            Ended::Tool(error) => explain(error, self.gate.was_unreachable()),
        }
    }
}

/// What a phone is told of a failure, from what yt-dlp said. These are the signs of 8.2 of
/// `android/docs/server-contract.md`: a phrase that a later version writes in another way costs a
/// better explanation, and nothing else.
fn explain(error: ToolError, was_unreachable: bool) -> DownloadError {
    let ToolError::Failed { stderr, .. } = &error else {
        return error.into();
    };
    let said = stderr.to_ascii_lowercase();
    let has = |signs: &[&str]| signs.iter().any(|sign| said.contains(sign));
    // First: it is also how some sites answer to what they do not want to give.
    if has(&["http error 403"]) {
        return error.into();
    }
    if has(&[
        "private video",
        "video unavailable",
        "this video is private",
        "this video is unavailable",
        "sign in to confirm",
        "age-restricted",
        "members-only",
        "requires authentication",
        "login required",
        "has been removed",
        "http error 404",
        "http error 410",
        "no video could be found",
    ]) {
        return DownloadError::VideoUnavailable(error.into());
    }
    if has(&["no suitable extractor", "unsupported url"]) {
        return DownloadError::UnsupportedSite(error.into());
    }
    if has(&["no space left on device", "[errno 28]"]) {
        return DownloadError::NoSpace;
    }
    let is_network = has(&[
        "unable to download webpage",
        "failed to resolve",
        "name or service not known",
        "temporary failure in name resolution",
        "timed out",
        "connection refused",
        "connection reset",
        "network is unreachable",
        "http error 5",
        "incompleteread",
    ]);
    if is_network || (was_unreachable && !is_about_formats(stderr)) {
        return DownloadError::Network(error.into());
    }
    error.into()
}

/// The page did arrive.
fn is_about_formats(stderr: &str) -> bool {
    asks_for_a_later_version(stderr) && stderr.contains("Requested format is not available")
}

fn is_script(program: &Path) -> bool {
    let mut start = [0; 2];
    File::open(program)
        .and_then(|mut file| file.read_exact(&mut start))
        .is_ok_and(|()| start == *b"#!")
}

fn files_in(directory: &Path) -> HashSet<PathBuf> {
    let entries = fs::read_dir(directory).into_iter().flatten().flatten();
    entries
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{ffi::OsStr, io, net::IpAddr, time::Duration};

    use pt_domain::ports::{MediaDownloader, Unmonitored};

    use super::*;
    use crate::yt_dlp::{Size, follow};

    /// The host is its address.
    struct Names;

    impl NameResolver for Names {
        fn addresses(&self, host: &str) -> io::Result<Vec<IpAddr>> {
            let address = match host {
                "router.example" => "192.168.1.1", // hygiene: test-vector
                "public.example" => "8.8.8.8",     // hygiene: test-vector
                _ => return Err(io::ErrorKind::NotFound.into()),
            };
            Ok(vec![address.parse().unwrap()])
        }
    }

    const LIMITS: PhoneLimits = PhoneLimits {
        max_bytes: 1000,
        max_link_duration: Duration::from_secs(60),
        min_free_bytes: 500,
    };

    fn confinement(directory: &Path) -> Confinement<'_> {
        Confinement {
            limits: LIMITS,
            gate: Gate::open(Arc::new(Names), 1).unwrap(),
            directory,
        }
    }

    fn arguments(confinement: Option<&Confinement<'_>>) -> Vec<String> {
        let tool = YtDlp::new("/tools/yt-dlp", "/tools/ffmpeg").with_proxy("http://127.0.0.1:9");
        let arguments = tool.arguments("https://youtu.be/abc", false, confinement);
        let as_text = |argument: OsString| argument.into_string().unwrap();
        arguments.into_iter().map(as_text).collect()
    }

    fn value<'a>(arguments: &'a [String], option: &str) -> Vec<&'a str> {
        let pairs = arguments.windows(2);
        pairs
            .filter(|pair| pair[0] == option)
            .map(|pair| &*pair[1])
            .collect()
    }

    #[test]
    fn a_download_with_limits_has_one_way_out() {
        let confinement = confinement(Path::new("."));
        let arguments = arguments(Some(&confinement));
        // The one of the user is not used.
        assert_eq!(value(&arguments, "--proxy"), [confinement.gate.url()]);
        assert_eq!(value(&arguments, "--use-extractors"), [EXTRACTORS]);
        assert_eq!(value(&arguments, "--downloader"), ["native"]);
        let joining = value(&arguments, "--postprocessor-args")[0];
        assert!(
            joining.starts_with("ffmpeg_i:-format_whitelist aac,") && !joining.contains("dash")
        );
        let format = value(&arguments, "--format")[0];
        assert!(format.starts_with("(bv*[height<=720]") && format.ends_with(PROTOCOLS));
        let filter = value(&arguments, "--match-filters")[0];
        assert!(filter.starts_with("!playlist_index & "));
        assert!(filter.ends_with(" & duration<=?60"));
        assert_eq!(
            arguments[arguments.len() - 2..],
            ["--", "https://youtu.be/abc"]
        );
    }

    #[test]
    fn a_download_of_the_window_has_nothing_of_this() {
        let arguments = arguments(None);
        assert_eq!(value(&arguments, "--proxy"), ["http://127.0.0.1:9"]);
        for option in ["--use-extractors", "--downloader", "--postprocessor-args"] {
            assert_eq!(value(&arguments, option), [""; 0]);
        }
        let all = arguments.join(" ");
        assert!(!all.contains("protocol") && !all.contains("duration<="));
    }

    #[test]
    fn the_programs_it_starts_go_the_same_way_and_no_other_is_found() {
        let empty = tempfile::tempdir().unwrap();
        let confinement = confinement(empty.path());
        let script = empty.path().join("yt-dlp");
        fs::write(&script, "#!/usr/bin/env python3\n").unwrap();
        for (program, has_path) in [("/tools/yt-dlp".into(), true), (script, false)] {
            let mut command = Command::new(&program);
            confinement.environment(&mut command, &empty);
            let set = |name: &str| {
                let mut all = command.get_envs();
                // Windows has one of each, whatever its case.
                let is_same = |its: &OsStr| match cfg!(windows) {
                    true => its.eq_ignore_ascii_case(name),
                    false => its == name,
                };
                all.find(|(its, _)| is_same(its))
                    .map(|(_, value)| value.map(ToOwned::to_owned))
            };
            let gate = Some(Some(confinement.gate.url().into()));
            assert_eq!((set("http_proxy"), set("ALL_PROXY")), (gate.clone(), gate));
            assert_eq!(set("NO_PROXY"), Some(None));
            let path = has_path.then(|| Some(empty.path().into()));
            assert_eq!(set("PATH"), path);
        }
    }

    fn plan(sizes: &[Option<f64>]) -> Plan {
        let size = |filesize: &Option<f64>| Size {
            filesize: *filesize,
            filesize_approx: None,
        };
        Plan {
            whole: size(&sizes[0]),
            parts: match sizes {
                [_] => Vec::new(),
                sizes => sizes.iter().map(size).collect(),
            },
        }
    }

    #[test]
    fn what_the_site_says_is_looked_at_before_the_video_comes() {
        let folder = tempfile::tempdir().unwrap();
        let confinement = confinement(folder.path());
        let allow = |sizes: &[Option<f64>], free| match confinement
            .allow_plan_with(&plan(sizes), Some(free))
        {
            Ok(()) => "yes",
            Err(DownloadError::TooLong) => "too long",
            Err(DownloadError::NoSpace) => "no space",
            Err(error) => panic!("{error:?}"),
        };
        for (sizes, free, expected) in [
            (&[Some(1000.0)][..], 1500, "yes"),
            (&[Some(1000.0)], 1499, "no space"),
            (&[Some(1001.0)], 9999, "too long"),
            // Together, and then twice.
            (&[Some(800.0), Some(200.0)], 2500, "yes"),
            (&[Some(800.0), Some(200.0)], 2499, "no space"),
            (&[Some(800.0), Some(201.0)], 9999, "too long"),
            // Nobody knows: it may be as large as it can.
            (&[None], 1499, "no space"),
            (&[Some(1.0), None], 2499, "no space"),
            (&[Some(1001.0), None], 9999, "too long"),
        ] {
            assert_eq!(allow(sizes, free), expected, "{sizes:?} in {free}");
        }

        for (page, is_allowed) in [
            (r#"{"duration": 60}"#, true),
            (r#"{"duration": 61}"#, false),
            ("{}", true),
        ] {
            let line = format!("@pt-page {page}\n");
            let mut on_event = |_| ();
            let mut read = |confinement| {
                follow(
                    &mut line.as_bytes(),
                    &Unmonitored,
                    &mut on_event,
                    confinement,
                )
            };
            assert!(read(None).is_ok());
            assert_eq!(read(Some(&confinement)).is_ok(), is_allowed, "{page}");
        }
    }

    #[test]
    fn a_link_that_leads_inside_does_not_start_anything() {
        let folder = tempfile::tempdir().unwrap();
        let directory = folder.path().join("media");
        let missing = folder.path().join("no yt-dlp");
        let tool = YtDlp::new(&missing, &missing);
        let guarded = tool
            .clone()
            .with_guards(Arc::new(Names), Ffmpeg::new(&missing, &missing));
        let ask = |tool: &YtDlp, url: &str| {
            let request = DownloadRequest {
                url,
                audio_only: false,
                directory: &directory,
                limits: Some(LIMITS),
            };
            tool.download(&request, &Unmonitored).unwrap_err()
        };
        for url in ["http://router.example/a", "http://127.0.0.1/a"] {
            assert!(matches!(ask(&guarded, url), DownloadError::RefusedAddress));
        }
        let unknown = ask(&guarded, "http://nobody.example/a");
        assert!(matches!(unknown, DownloadError::Network(_)));
        let invalid = ask(&guarded, "http://me@public.example/a");
        assert!(matches!(
            invalid,
            DownloadError::Port(PortError::BadInput(_))
        ));
        assert!(!directory.exists());
        // This one goes as far as starting yt-dlp.
        for tool in [&tool, &guarded] {
            assert!(matches!(
                ask(tool, "http://public.example/a"),
                DownloadError::Port(PortError::Unavailable { .. })
            ));
        }
    }

    /// The sentences are those of yt-dlp 2026.12.12.
    #[test]
    fn a_phone_is_told_why() {
        let failed = |stderr: &str, was_unreachable| {
            let error = ToolError::Failed {
                tool: "yt-dlp",
                code: Some(1),
                stderr: stderr.to_owned(),
            };
            match explain(error, was_unreachable) {
                DownloadError::VideoUnavailable(_) => "unavailable",
                DownloadError::UnsupportedSite(_) => "unsupported",
                DownloadError::Network(_) => "network",
                DownloadError::NoSpace => "no space",
                DownloadError::SiteChanged(_) => "changed",
                DownloadError::Port(_) => "failed",
                error => panic!("{error:?}"),
            }
        };
        let advice = "; please report this issue on  https://github.com/yt-dlp/yt-dlp/issues?q= , \
                      filling out the appropriate issue template. Confirm you are on the latest \
                      version using  yt-dlp -U";
        for (stderr, unreachable, expected) in [
            (
                "ERROR: No suitable extractor found for URL https://example.org/",
                false,
                "unsupported",
            ),
            (
                "ERROR: [youtube] abc: Private video. Sign in if you've been granted access",
                false,
                "unavailable",
            ),
            (
                "ERROR: [x] 1: Unable to download webpage: HTTP Error 404: Not Found",
                false,
                "unavailable",
            ),
            (
                "ERROR: unable to download video data: HTTP Error 403: Forbidden",
                false,
                "changed",
            ),
            (
                "ERROR: [x] 1: Unable to download webpage: HTTP Error 403: Forbidden",
                false,
                "failed",
            ),
            (
                "ERROR: [x] 1: Unable to download webpage: The read operation timed out",
                false,
                "network",
            ),
            (
                "ERROR: unable to write data: [Errno 28] No space left on device",
                false,
                "no space",
            ),
            ("ERROR: [x] 1: Something else", false, "failed"),
            (
                "ERROR: [x] 1: Tunnel connection failed: 502 Bad Gateway",
                true,
                "network",
            ),
            (
                "ERROR: [x] 1: Requested format is not available. Use --list-formats",
                true,
                "changed",
            ),
        ] {
            assert_eq!(failed(stderr, unreachable), expected, "{stderr}");
        }
        let api = format!("ERROR: [x] 1: Unable to download JSON metadata: 502{advice}");
        assert_eq!(failed(&api, true), "network");
        assert_eq!(failed(&api, false), "changed");
    }
}
