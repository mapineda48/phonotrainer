//! With the real ffmpeg, on media generated here. Skipped when it is not installed.
#![cfg(test)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use pt_domain::ports::{MediaDecoder, Monitor, PortError, Unmonitored};
use pt_media::{Ffmpeg, MediaError, MediaInfo, wav};
use tempfile::TempDir;

fn on_path(name: &str) -> Option<PathBuf> {
    let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|folder| folder.join(&name))
        .find(|path| path.is_file())
}

struct Bench {
    ffmpeg: PathBuf,
    decoder: Ffmpeg,
    folder: TempDir,
}

/// A folder whose name every tool has to pass along untouched.
fn bench() -> Option<Bench> {
    let (Some(ffmpeg), Some(ffprobe)) = (on_path("ffmpeg"), on_path("ffprobe")) else {
        println!("skipped: ffmpeg is not installed");
        return None;
    };
    let folder = tempfile::Builder::new()
        .prefix("con espacios ñ 東京 ")
        .tempdir()
        .unwrap();
    Some(Bench {
        decoder: Ffmpeg::new(&ffmpeg, ffprobe),
        ffmpeg,
        folder,
    })
}

impl Bench {
    /// Runs ffmpeg in the folder and returns the path of `name`, which it must have written.
    fn make(&self, arguments: &str, name: &str) -> PathBuf {
        let status = Command::new(&self.ffmpeg)
            .args(["-v", "error", "-y", "-nostdin"])
            .args(arguments.split_whitespace())
            .arg(format!("file:{name}"))
            .current_dir(self.folder.path())
            .status()
            .unwrap();
        assert!(status.success());
        self.folder.path().join(name)
    }

    fn noise(&self, name: &str) -> PathBuf {
        self.make(
            "-f lavfi -i anoisesrc=d=2.3:r=44100:a=0.7:seed=7 \
             -f lavfi -i sine=440:r=44100:d=2.3 \
             -filter_complex [0][1]amerge=inputs=2",
            name,
        )
    }

    /// The command of the Python application, which wrote the WAV file directly.
    fn legacy_extract(&self, media: &Path) -> PathBuf {
        let out = self.folder.path().join("legacy.wav");
        let status = Command::new(&self.ffmpeg)
            .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
            .arg(media)
            .args(["-vn", "-ac", "1", "-ar", "16000", "-f", "wav"])
            .arg(&out)
            .status()
            .unwrap();
        assert!(status.success());
        out
    }
}

#[test]
fn mono_samples_equal_those_of_the_python_application() {
    let Some(bench) = bench() else { return };
    let surround = "-f lavfi -i anoisesrc=d=2:r=48000:a=0.5:seed=3 -af pan=5.1|c0=c0|c1=c0|c2=c0";
    for media in [
        bench.noise("stereo.wav"),
        bench.noise("lossy audio.mp3"),
        bench.noise("audio.m4a"),
        bench.make(surround, "surround.flac"),
        bench.make(
            "-f lavfi -i testsrc=s=64x64:d=2 -f lavfi -i sine=300:d=2 -c:v mpeg4",
            "vídeo.mp4",
        ),
    ] {
        let decoded = bench
            .decoder
            .decode_mono(&media, 16_000, &Unmonitored)
            .unwrap();
        let legacy = wav::read(&bench.legacy_extract(&media)).unwrap();
        assert!(legacy.samples.len() > 30_000);
        assert!(legacy.samples.iter().any(|sample| sample.abs() > 0.05));
        assert_eq!(decoded, legacy, "{}", media.display());

        let copy = bench.folder.path().join("copy.wav");
        wav::write(&copy, &decoded).unwrap();
        assert_eq!(wav::read(&copy).unwrap(), legacy);
    }
}

#[test]
fn the_track_with_most_channels_is_the_main_one() {
    let Some(bench) = bench() else { return };
    let media = bench.make(
        "-f lavfi -i sine=300:d=1 -f lavfi -i anoisesrc=d=1:seed=1 \
         -map 0:a -map 1:a -ac:a:0 1 -ac:a:1 2",
        "two tracks.mka",
    );
    let decoded = bench
        .decoder
        .decode_mono(&media, 16_000, &Unmonitored)
        .unwrap();
    let legacy = wav::read(&bench.legacy_extract(&media)).unwrap();
    assert_eq!(decoded, legacy);
}

#[test]
fn stereo_arrives_in_whole_frames_with_both_channels() {
    let Some(bench) = bench() else { return };
    let media = bench.noise("stereo.wav");
    let (mut frames, mut blocks, mut largest) = (0, 0, 0);
    let mut difference = 0.0_f32;
    bench
        .decoder
        .decode_stereo(&media, 44_100, &Unmonitored, &mut |block| {
            assert_eq!(block.len() % 2, 0);
            frames += block.len() / 2;
            blocks += 1;
            largest = largest.max(block.len());
            for frame in block.as_chunks::<2>().0 {
                difference = difference.max((frame[0] - frame[1]).abs());
            }
            Ok(())
        })
        .unwrap();
    assert_eq!(frames, (44_100.0_f64 * 2.3).round() as usize);
    assert!(
        blocks > 1 && largest <= 16_384,
        "{blocks} blocks, {largest}"
    );
    assert!(difference > 0.1);
}

#[test]
fn whoever_receives_the_blocks_can_stop_the_decoding() {
    let Some(bench) = bench() else { return };
    let media = bench.make("-f lavfi -i anoisesrc=d=600:r=8000", "long.wav");
    let started = Instant::now();
    let result = bench
        .decoder
        .decode_stereo(&media, 44_100, &Unmonitored, &mut |_| {
            Err(PortError::Cancelled)
        });
    assert!(matches!(result, Err(PortError::Cancelled)));
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_decode_stops_soon_after_the_user_cancels() {
    /// Cancelled when it has been asked a few times: after ffmpeg started.
    struct Soon(AtomicUsize);
    impl Monitor for Soon {
        fn progress(&self, _fraction: f32) {}
        fn is_cancelled(&self) -> bool {
            self.0.fetch_add(1, Ordering::Relaxed) > 2
        }
    }
    let Some(bench) = bench() else { return };
    let media = bench.make("-f lavfi -i anoisesrc=d=1200:r=8000", "long.wav");
    let started = Instant::now();
    let result = bench
        .decoder
        .decode_mono(&media, 192_000, &Soon(AtomicUsize::new(0)));
    let took = started.elapsed();
    assert!(matches!(result, Err(PortError::Cancelled)), "{took:?}");
    assert!(took < Duration::from_millis(1500), "it took {took:?}");
}

#[test]
fn a_probe_tells_video_from_audio() {
    let Some(bench) = bench() else { return };
    let monitor = &Unmonitored;
    let video = bench.make(
        "-f lavfi -i testsrc=s=64x64:d=2 -f lavfi -i sine=300:d=2 -c:v mpeg4",
        "-starts with a dash.mp4",
    );
    let info = bench.decoder.probe(&video, monitor).unwrap();
    assert!(info.has_video && info.has_audio);
    assert!((info.duration.unwrap() - 2.0).abs() < 0.1);

    let silent = bench.make("-f lavfi -i testsrc=s=64x64:d=1 -c:v mpeg4", "silent.mp4");
    let info = bench.decoder.probe(&silent, monitor).unwrap();
    assert!(info.has_video && !info.has_audio);

    let sound = bench.noise("sound.wav");
    assert_eq!(
        bench.decoder.probe(&sound, monitor).unwrap(),
        MediaInfo {
            duration: Some(2.3),
            has_video: false,
            has_audio: true
        }
    );
}

#[test]
fn a_file_that_cannot_be_analyzed_says_why() {
    let Some(bench) = bench() else { return };
    let decode = |media: &Path| match bench.decoder.decode_mono(media, 16_000, &Unmonitored) {
        Err(PortError::BadInput(reason)) => reason,
        other => panic!("{}: {other:?}", media.display()),
    };
    let probe = |media: &Path| bench.decoder.probe(media, &Unmonitored);

    let silent = bench.make("-f lavfi -i testsrc=s=64x64:d=1 -c:v mpeg4", "silent.mp4");
    assert!(!probe(&silent).unwrap().has_audio);
    assert!(decode(&silent).contains("silent.mp4"));

    let text = bench.folder.path().join("Álvaro 東京.mp4");
    fs::write(&text, "not media").unwrap();
    let error = probe(&text).unwrap_err();
    assert!(matches!(error, MediaError::Unreadable { .. }), "{error:?}");
    // Once in our own words and once in ffmpeg's.
    assert!(decode(&text).matches("Álvaro 東京.mp4").count() >= 2);

    let missing = bench.folder.path().join("missing.mp4");
    assert!(matches!(probe(&missing), Err(MediaError::Open { .. })));
}

#[test]
fn a_playlist_in_disguise_never_reaches_the_network() {
    let Some(bench) = bench() else { return };
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let address = server.local_addr().unwrap();
    let list = bench.folder.path().join("clip.m3u8");
    fs::write(
        &list,
        format!(
            "#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXTINF:2,\nhttp://{address}/a.ts\n#EXT-X-ENDLIST\n"
        ),
    )
    .unwrap();
    bench
        .decoder
        .decode_mono(&list, 16_000, &Unmonitored)
        .unwrap_err();
    assert!(server.accept().is_err(), "ffmpeg connected to the server");
}

/// A phone may send any bytes with the name of a video, and then hears what was analyzed.
#[test]
fn a_file_that_names_another_one_of_this_computer_is_not_media() {
    let Some(bench) = bench() else { return };
    bench.noise("private.mp4");
    let dash = "<MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\" type=\"static\" \
                mediaPresentationDuration=\"PT2S\" \
                profiles=\"urn:mpeg:dash:profile:isoff-on-demand:2011\"><Period>\
                <AdaptationSet mimeType=\"audio/mp4\"><Representation id=\"1\" bandwidth=\"1\" \
                codecs=\"mp4a.40.2\"><BaseURL>private.mp4</BaseURL></Representation>\
                </AdaptationSet></Period></MPD>";
    let hls = "#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXTINF:2,\nprivate.mp4\n#EXT-X-ENDLIST\n";
    let list = "ffconcat version 1.0\nfile private.mp4\n";
    for (kind, content) in [("dash", dash), ("hls", hls), ("list", list)] {
        let sent = bench.folder.path().join(format!("{kind}.mp4"));
        fs::write(&sent, content).unwrap();
        let heard = bench.decoder.decode_mono(&sent, 16_000, &Unmonitored);
        assert!(matches!(heard, Err(PortError::BadInput(_))), "{kind}");
        let probed = bench.decoder.probe(&sent, &Unmonitored);
        assert!(
            matches!(probed, Err(MediaError::Unreadable { .. })),
            "{kind}"
        );
    }
}

/// The extension is what whoever saved the file wanted.
#[test]
fn a_format_under_the_extension_of_another_is_read() {
    let Some(bench) = bench() else { return };
    let sound = "-f lavfi -i sine=440:d=1";
    for (format, name) in [("mpegts", "a.mp4"), ("mp3", "b.wav"), ("ogg", "c.m4a")] {
        let file = bench.make(&format!("{sound} -f {format}"), name);
        let audio = bench.decoder.decode_mono(&file, 16_000, &Unmonitored);
        assert!(audio.unwrap().duration() > 0.9, "{format}");
    }
}
