//! With the real yt-dlp against a web server on this computer; no site is contacted. Skipped
//! unless `PT_YT_DLP` names the program or it is on PATH, and ffmpeg is too.
#![cfg(test)]

use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    net::{IpAddr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use pt_domain::ports::{
    DownloadError, DownloadRequest, MediaDownloader, Monitor, NameResolver, PhoneLimits, PortError,
    Unmonitored,
};
use pt_media::{DownloadEvent, Ffmpeg, YtDlp};
use tempfile::TempDir;

fn on_path(name: &str) -> Option<PathBuf> {
    let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|folder| folder.join(&name))
        .find(|path| path.is_file())
}

/// Says that a host is public once, and from then on that it is in this network.
#[derive(Default)]
struct MovesInside(AtomicBool);

impl NameResolver for MovesInside {
    fn addresses(&self, _: &str) -> io::Result<Vec<IpAddr>> {
        let address = match self.0.swap(true, Ordering::Relaxed) {
            false => "8.8.8.8",    // hygiene: test-vector
            true => "192.168.1.1", // hygiene: test-vector
        };
        Ok(vec![address.parse().unwrap()])
    }
}

struct Bench {
    yt_dlp: YtDlp,
    site: SocketAddr,
    folder: TempDir,
}

fn bench() -> Option<Bench> {
    let program = std::env::var_os("PT_YT_DLP")
        .map(PathBuf::from)
        .or_else(|| on_path("yt-dlp"));
    let (Some(program), Some(ffmpeg)) = (program, on_path("ffmpeg")) else {
        println!("skipped: yt-dlp or ffmpeg is not installed");
        return None;
    };
    let folder = tempfile::tempdir().unwrap();
    let site = folder.path().join("site");
    fs::create_dir(&site).unwrap();
    let make = |arguments: &str| {
        let status = Command::new(&ffmpeg)
            .args(
                "-v error -nostdin -f lavfi -i testsrc=s=64x64:d=2 -f lavfi -i sine=300:d=2"
                    .split(' '),
            )
            .args(arguments.split(' '))
            .current_dir(&site)
            .status()
            .unwrap();
        assert!(status.success());
    };
    make("-c:v mpeg4 clip.mp4");
    // The video and the audio apart, as most sites serve them.
    make("-c:v libvpx-vp9 -c:a libopus -f dash -dash_segment_type mp4 apart.mpd");
    Some(Bench {
        yt_dlp: YtDlp::new(program, ffmpeg),
        site: serve(site),
        folder,
    })
}

/// The files of a folder, its clip under any other `.mp4` name, a page with two clips and a live
/// stream.
fn serve(files: PathBuf) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let files = files.clone();
            thread::spawn(move || answer(stream, &files));
        }
    });
    address
}

fn answer(mut stream: TcpStream, files: &Path) -> Option<()> {
    let mut lines = BufReader::new(stream.try_clone().ok()?).lines();
    let request = lines.next()?.ok()?;
    while !lines.next()?.ok()?.is_empty() {}
    let path = request.split(' ').nth(1)?;
    let file = fs::read(files.join(&path[1..]))
        .or_else(|_| fs::read(files.join("clip.mp4")))
        .ok()?;
    let (status, kind, body): (_, _, &[u8]) = match path {
        "/two.html" => (
            "200 OK",
            "text/html",
            b"<title>Two</title><video src=\"a.mp4\"></video><video src=\"b.mp4\"></video>",
        ),
        "/live.m3u8" => (
            "200 OK",
            "application/x-mpegURL",
            b"#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXTINF:2,\na.ts\n",
        ),
        _ if path.ends_with(".mpd") => ("200 OK", "application/dash+xml", &file),
        _ if path.ends_with(".mp4") || path.ends_with(".m4s") => ("200 OK", "video/mp4", &file),
        _ => ("404 Not Found", "text/plain", b""),
    };
    let length = body.len();
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\n\
         Connection: close\r\n\r\n"
    )
    .ok()?;
    if path.starts_with("/slow") {
        for byte in body {
            stream.write_all(&[*byte]).ok()?;
            thread::sleep(Duration::from_millis(20));
        }
    }
    stream.write_all(body).ok()
}

impl Bench {
    fn download(
        &self,
        page: &str,
        directory: &Path,
        monitor: &dyn Monitor,
    ) -> Result<PathBuf, DownloadError> {
        self.yt_dlp.download(
            &DownloadRequest {
                url: &format!("http://{}{page}", self.site),
                audio_only: false,
                directory,
                limits: None,
            },
            monitor,
        )
    }
}

#[test]
fn a_video_is_downloaded_once_whatever_its_name_and_folder() {
    let Some(bench) = bench() else { return };
    // `%` and `$` mean something in yt-dlp's file name templates.
    let directory = bench.folder.path().join("sal%(id)s ñ 東京 $HOME");
    let events = Mutex::new(Vec::new());
    let request = DownloadRequest {
        url: &format!("http://{}/ca%C3%B1%C3%B3n%20100%25.mp4", bench.site),
        audio_only: false,
        directory: &directory,
        limits: None,
    };
    let download = || {
        bench
            .yt_dlp
            .download_with_events(&request, &Unmonitored, &mut |event| {
                events.lock().unwrap().push(event);
            })
            .unwrap()
    };
    let file = download();
    assert_eq!(file, directory.join("cañón 100% [cañón 100%].mp4"));
    let written = fs::metadata(&file).unwrap().modified().unwrap();
    {
        let events = events.lock().unwrap();
        assert!(matches!(&events[0], DownloadEvent::Found { title, .. } if title == "cañón 100%"));
        assert!(matches!(events[1], DownloadEvent::Received { .. }));
        assert_eq!(events.last(), Some(&DownloadEvent::Assembling));
    }

    assert_eq!(download(), file);
    assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), written);
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
}

#[test]
fn a_video_served_apart_from_its_audio_is_one_download_and_one_file() {
    let Some(bench) = bench() else { return };
    let mut events = Vec::new();
    let file = bench
        .yt_dlp
        .download_with_events(
            &DownloadRequest {
                url: &format!("http://{}/apart.mpd", bench.site),
                audio_only: false,
                directory: bench.folder.path(),
                limits: None,
            },
            &Unmonitored,
            &mut |event| events.push(event),
        )
        .unwrap();
    assert_eq!(file, bench.folder.path().join("apart [apart].mp4"));
    let assembling = events
        .iter()
        .filter(|event| **event == DownloadEvent::Assembling);
    assert_eq!(assembling.count(), 1, "{events:?}");
    assert_eq!(events.last(), Some(&DownloadEvent::Assembling));

    let ffprobe = on_path("ffprobe").expect("it comes with ffmpeg");
    let info = Ffmpeg::new("ffmpeg", ffprobe)
        .probe(&file, &Unmonitored)
        .unwrap();
    assert!(info.has_video && info.has_audio);
}

#[test]
fn playlists_and_live_streams_are_refused_before_any_media() {
    let Some(bench) = bench() else { return };
    let directory = bench.folder.path().join("downloads");
    let list = bench.download("/two.html", &directory, &Unmonitored);
    assert!(matches!(list, Err(DownloadError::Playlist)), "{list:?}");
    let live = bench.download("/live.m3u8", &directory, &Unmonitored);
    assert!(matches!(live, Err(DownloadError::LiveStream)), "{live:?}");
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 0);
}

#[test]
fn a_failure_carries_what_yt_dlp_said() {
    let Some(bench) = bench() else { return };
    let missing = bench.download("/missing", bench.folder.path(), &Unmonitored);
    let Err(DownloadError::Port(error @ PortError::Failed { .. })) = missing else {
        panic!("{missing:?}");
    };
    let cause = std::error::Error::source(&error).unwrap().to_string();
    assert!(cause.contains("404"), "{cause}");
}

/// What a phone may ask for. Nothing leaves this computer: the address that was public when the
/// link was checked no longer is when yt-dlp goes there.
#[test]
fn a_download_with_limits_only_goes_through_the_gate() {
    let Some(bench) = bench() else { return };
    let directory = bench.folder.path().join("phone");
    let ask = |url: &str| {
        let probe = Ffmpeg::new("ffmpeg", "ffprobe");
        let names = Arc::<MovesInside>::default();
        let tool = bench.yt_dlp.clone().with_guards(names.clone(), probe);
        let request = DownloadRequest {
            url,
            audio_only: false,
            directory: &directory,
            limits: Some(PhoneLimits::default()),
        };
        let result = tool.download(&request, &Unmonitored);
        assert!(names.0.load(Ordering::Relaxed));
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 0);
        result.unwrap_err()
    };
    for url in [
        "https://www.youtube.com/watch?v=jNQXAc9IVRw",
        "https://x.com/someone/status/1234567890",
        "https://vimeo.com/123456789",
    ] {
        let error = ask(url);
        assert!(matches!(error, DownloadError::RefusedAddress), "{error:?}");
    }
    // Neither these, whose links may name any host, nor a file or a page of any place.
    let id = "0123456789abcdef0123456789abcdef01";
    for url in [
        &format!("https://any.example/Mediasite/Play/{id}"),
        &format!("https://any.example/Mediasite/Catalog/Full/{id}"),
        "https://any.example/clip.mp4",
        "https://any.example/",
    ] {
        let error = ask(url);
        let is_unsupported = matches!(error, DownloadError::UnsupportedSite(_));
        assert!(is_unsupported, "{url}: {error:?}");
    }
}

#[test]
fn cancelling_a_download_ends_it_within_a_second() {
    /// Cancels as soon as the first bytes arrive.
    #[derive(Default)]
    struct AtFirstByte(AtomicBool, Mutex<Option<Instant>>);
    impl Monitor for AtFirstByte {
        fn progress(&self, _fraction: f32) {
            self.0.store(true, Ordering::Relaxed);
            self.1.lock().unwrap().get_or_insert_with(Instant::now);
        }
        fn is_cancelled(&self) -> bool {
            self.0.load(Ordering::Relaxed)
        }
    }
    let Some(bench) = bench() else { return };
    let monitor = AtFirstByte::default();
    let result = bench.download("/slow.mp4", bench.folder.path(), &monitor);
    let took = monitor.1.lock().unwrap().unwrap().elapsed();
    assert!(
        matches!(result, Err(DownloadError::Port(PortError::Cancelled))),
        "{result:?}"
    );
    assert!(took < Duration::from_secs(1), "it took {took:?}");
}

#[test]
fn the_version_is_known() {
    let Some(bench) = bench() else { return };
    let version = bench.yt_dlp.version(&Unmonitored).unwrap();
    assert!(version.starts_with("20"), "{version}");
}
