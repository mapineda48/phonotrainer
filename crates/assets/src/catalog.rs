//! What the application can download, as data.
//!
//! To add something, add one entry. What is already installed is not hashed again, so an entry
//! whose content changes must also change its folder or its file name.

use pt_domain::job::WhisperModel;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    WindowsX64,
    LinuxX64,
}

impl Platform {
    /// The one this application was built for, if there are tools for it.
    pub const fn current() -> Option<Self> {
        if cfg!(all(windows, target_arch = "x86_64")) {
            Some(Self::WindowsX64)
        } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            Some(Self::LinuxX64)
        } else {
            None
        }
    }
}

/// One download, pinned to its exact bytes.
#[derive(Clone, Copy, Debug)]
pub struct Asset {
    /// Names it in the code and in settings. A tool has one entry per platform with the same id.
    pub id: &'static str,
    pub name: &'static str,
    /// What the application does with it, for whoever has to accept the download.
    pub purpose: &'static str,
    pub version: &'static str,
    /// SPDX expression.
    pub license: &'static str,
    /// Where it is published, with its license and its source.
    pub source: &'static str,
    /// The platform a program runs on. Models work on all of them.
    pub platform: Option<Platform>,
    pub url: &'static str,
    /// Bytes to download.
    pub size: u64,
    pub sha256: &'static str,
    /// Where it is kept, relative to the managed directory.
    pub folder: &'static str,
    pub content: Content,
}

#[derive(Clone, Copy, Debug)]
pub enum Content {
    /// The download is the file.
    File { name: &'static str },
    /// These members are kept, all directly in the folder, which holds nothing else.
    Archive {
        format: ArchiveFormat,
        /// What the name of every member starts with inside the archive.
        root: &'static str,
        members: &'static [&'static str],
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveFormat {
    Zip,
    TarXz,
}

pub const FFMPEG: &str = "ffmpeg";
pub const YT_DLP: &str = "yt-dlp";
pub const DENO: &str = "deno";
/// Optional: without it, everything that could run on a GPU runs on the CPU.
pub const GPU_PROVIDER: &str = "gpu-provider";
pub const WHISPER_VAD: &str = "whisper-vad";
pub const PHONE_RECOGNIZER: &str = "phone-recognizer";
pub const DIALOGUE_SEPARATOR: &str = "dialogue-separator";

/// The releases of yt-dlp live here, one folder per version.
pub(crate) const YT_DLP_FOLDER: &str = "tools/yt-dlp";

/// FFmpeg-Builds deletes daily builds after two weeks and keeps the last one of each month for two
/// years: pin only builds of the last day of a month. The `lgpl` variant has neither GPL nor
/// non-free libraries.
macro_rules! ffmpeg_build {
    ($file:literal) => {
        concat!(
            "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/\
             autobuild-2026-11-30-12-45/",
            $file
        )
    };
}

macro_rules! deno_release {
    ($file:literal) => {
        concat!(
            "https://github.com/denoland/deno/releases/download/v2.9.10/",
            $file
        )
    };
}

macro_rules! yt_dlp_release {
    ($file:literal) => {
        concat!(
            "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/",
            $file
        )
    };
}

/// The path of a file of PyPI holds its hash. A wheel is a zip archive.
macro_rules! python_wheel {
    ($path:literal, $file:literal) => {
        concat!(
            "https://files.pythonhosted.org/packages/",
            $path,
            "/",
            $file
        )
    };
}

/// Programs and libraries, one entry per platform.
pub const TOOLS: &[Asset] = &[
    Asset {
        id: FFMPEG,
        name: "FFmpeg",
        purpose: "Reads the audio of any video or audio file",
        version: "9.1",
        license: "LGPL-3.0-or-later",
        source: "https://github.com/FFmpeg-Builds/FFmpeg-Builds",
        platform: Some(Platform::WindowsX64),
        // The shared build is half the size of the static one, which repeats every library in
        // each program.
        url: ffmpeg_build!("ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-shared-9.1.zip"),
        size: 82_792_900,
        sha256: "6a8af335105d39a89a4314b03d913e5e2d37a54301ba3c88e9d4a02b04fdced7",
        folder: "tools/ffmpeg/n9.1-7-gb19b76de55",
        content: Content::Archive {
            format: ArchiveFormat::Zip,
            root: "ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-shared-9.1/",
            members: &[
                "bin/ffmpeg.exe",
                "bin/ffprobe.exe",
                "bin/avcodec-63.dll",
                "bin/avdevice-63.dll",
                "bin/avfilter-12.dll",
                "bin/avformat-63.dll",
                "bin/avutil-61.dll",
                "bin/swresample-7.dll",
                "bin/swscale-10.dll",
                "LICENSE.txt",
            ],
        },
    },
    Asset {
        id: FFMPEG,
        name: "FFmpeg",
        purpose: "Reads the audio of any video or audio file",
        version: "9.1",
        license: "LGPL-3.0-or-later",
        source: "https://github.com/FFmpeg-Builds/FFmpeg-Builds",
        platform: Some(Platform::LinuxX64),
        url: ffmpeg_build!("ffmpeg-n9.1-7-gb19b76de55-linux64-lgpl-9.1.tar.xz"),
        size: 58_722_972,
        sha256: "bf268ec74d429d326b1aabcce78012d463f383ada0a2d1c438f9343a753cb1d6",
        folder: "tools/ffmpeg/n9.1-7-gb19b76de55",
        content: Content::Archive {
            format: ArchiveFormat::TarXz,
            root: "ffmpeg-n9.1-7-gb19b76de55-linux64-lgpl-9.1/",
            members: &["bin/ffmpeg", "bin/ffprobe", "LICENSE.txt"],
        },
    },
    // The version a new installation starts with; `Store::update_yt_dlp` installs later ones.
    Asset {
        id: YT_DLP,
        name: "yt-dlp",
        purpose: "Downloads the video of a link",
        version: "2026.12.12",
        license: "GPL-3.0-or-later",
        source: "https://github.com/yt-dlp/yt-dlp",
        platform: Some(Platform::WindowsX64),
        url: yt_dlp_release!("yt-dlp.exe"),
        size: 23_676_803,
        sha256: "4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6",
        folder: "tools/yt-dlp/2026.12.12",
        content: Content::File { name: "yt-dlp.exe" },
    },
    Asset {
        id: YT_DLP,
        name: "yt-dlp",
        purpose: "Downloads the video of a link",
        version: "2026.12.12",
        license: "GPL-3.0-or-later",
        source: "https://github.com/yt-dlp/yt-dlp",
        platform: Some(Platform::LinuxX64),
        url: yt_dlp_release!("yt-dlp_linux"),
        size: 41_443_808,
        sha256: "57fb976d662123be366065e364f0f4a8924007c2988c7b1ca3b309201333cc7a",
        folder: "tools/yt-dlp/2026.12.12",
        content: Content::File { name: "yt-dlp" },
    },
    Asset {
        id: DENO,
        name: "Deno",
        purpose: "Runs the JavaScript some sites require before a download",
        version: "2.9.10",
        license: "MIT",
        source: "https://github.com/denoland/deno",
        platform: Some(Platform::WindowsX64),
        url: deno_release!("deno-x86_64-pc-windows-msvc.zip"),
        size: 44_231_544,
        sha256: "a450f28de01bcad49005eb4a1963883e871c19a0a1f642292882e5d079f3482d",
        folder: "tools/deno/2.9.10",
        content: Content::Archive {
            format: ArchiveFormat::Zip,
            root: "",
            members: &["deno.exe"],
        },
    },
    Asset {
        id: DENO,
        name: "Deno",
        purpose: "Runs the JavaScript some sites require before a download",
        version: "2.9.10",
        license: "MIT",
        source: "https://github.com/denoland/deno",
        platform: Some(Platform::LinuxX64),
        url: deno_release!("deno-x86_64-unknown-linux-gnu.zip"),
        size: 43_006_120,
        sha256: "8ce63c0f2940d01c56d01c24669876398f2308ace98791f0648e882e09cb2b63",
        folder: "tools/deno/2.9.10",
        content: Content::Archive {
            format: ArchiveFormat::Zip,
            root: "",
            members: &["deno"],
        },
    },
    Asset {
        id: GPU_PROVIDER,
        name: "ONNX Runtime WebGPU provider",
        purpose: "Separates the dialogue and hears the sounds on the graphics card",
        version: "0.6.0",
        license: "MIT",
        source: "https://github.com/microsoft/onnxruntime",
        platform: Some(Platform::WindowsX64),
        url: python_wheel!(
            "0e/12/25312b2220bdf969a6cdc937e0faad9d6456cadbd602e88bced36f1011af",
            "onnxruntime_ep_webgpu-0.6.0-py3-none-win_amd64.whl"
        ),
        size: 18_122_790,
        sha256: "00853e242f74f4b9072e1620bce9222547c2f988265eb674b5749680c8d62fb9",
        folder: "tools/onnxruntime-webgpu/0.6.0",
        content: Content::Archive {
            format: ArchiveFormat::Zip,
            root: "onnxruntime_ep_webgpu",
            members: &[
                "/onnxruntime_providers_webgpu.dll",
                "/dxcompiler.dll",
                "-0.6.0.dist-info/licenses/LICENSE",
                "-0.6.0.dist-info/licenses/ThirdPartyNotices.txt",
            ],
        },
    },
    Asset {
        id: GPU_PROVIDER,
        name: "ONNX Runtime WebGPU provider",
        purpose: "Separates the dialogue and hears the sounds on the graphics card",
        version: "0.6.0",
        license: "MIT",
        source: "https://github.com/microsoft/onnxruntime",
        platform: Some(Platform::LinuxX64),
        url: python_wheel!(
            "98/57/656e7b4071d754674fc9f749bcd9dc0229efc685b084ca71932a34d7cad4",
            "onnxruntime_ep_webgpu-0.6.0-py3-none-manylinux_2_28_x86_64.whl"
        ),
        size: 7_244_584,
        sha256: "791d991f2779ae23cdd273d4689413e798080cfa4b736012ec53da8cd14a7c79",
        folder: "tools/onnxruntime-webgpu/0.6.0",
        content: Content::Archive {
            format: ArchiveFormat::Zip,
            root: "onnxruntime_ep_webgpu",
            members: &[
                "/libonnxruntime_providers_webgpu.so",
                "-0.6.0.dist-info/licenses/LICENSE",
                "-0.6.0.dist-info/licenses/ThirdPartyNotices.txt",
            ],
        },
    },
];

/// A file of a Hugging Face repository at one commit.
macro_rules! hugging_face {
    ($repository:literal, $commit:literal, $file:literal) => {
        concat!(
            "https://huggingface.co/",
            $repository,
            "/resolve/",
            $commit,
            "/",
            $file
        )
    };
}

macro_rules! whisper {
    ($key:literal, $size:literal, $sha256:literal) => {
        Asset {
            id: concat!("whisper-", $key),
            name: concat!("Whisper ", $key),
            purpose: "Turns speech into words",
            version: "2024-10-29",
            license: "MIT",
            source: "https://huggingface.co/ggerganov/whisper.cpp",
            platform: None,
            url: concat!(
                "https://huggingface.co/ggerganov/whisper.cpp/resolve/",
                "5359861c739e955e79d9a303bcbc70fb988958b1/ggml-",
                $key,
                "-q8_0.bin"
            ),
            size: $size,
            sha256: $sha256,
            folder: "models/whisper",
            content: Content::File {
                // The name `pt-asr` looks for.
                name: concat!("ggml-", $key, "-q8_0.bin"),
            },
        }
    };
}

pub const MODELS: &[Asset] = &[
    whisper!(
        "tiny",
        43_537_433,
        "c2085835d3f50733e2ff6e4b41ae8a2b8d8110461e18821b09a15c40c42d1cca"
    ),
    whisper!(
        "base",
        81_768_585,
        "c577b9a86e7e048a0b7eada054f4dd79a56bbfa911fbdacf900ac5b567cbb7d9"
    ),
    whisper!(
        "small",
        264_464_607,
        "49c8fb02b65e6049d5fa6c04f81f53b867b5ec9540406812c643f177317f779f"
    ),
    whisper!(
        "medium",
        823_369_779,
        "42a1ffcbe4167d224232443396968db4d02d4e8e87e213d3ee2e03095dea6502"
    ),
    Asset {
        id: WHISPER_VAD,
        name: "Silero VAD",
        purpose: "Finds where there is speech, so that Whisper skips the silences",
        version: "6.2.0",
        license: "MIT",
        source: "https://huggingface.co/ggml-org/whisper-vad",
        platform: None,
        url: hugging_face!(
            "ggml-org/whisper-vad",
            "9ffd54a1e1ee413ddf265af9913beaf518d1639b",
            "ggml-silero-v6.2.0.bin"
        ),
        size: 885_098,
        sha256: "2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987",
        // Next to the Whisper models, where `pt-asr` looks for it.
        folder: "models/whisper",
        content: Content::File {
            name: "ggml-silero-v6.2.0.bin",
        },
    },
    Asset {
        id: PHONE_RECOGNIZER,
        name: "wav2vec2 TIMIT phone recognizer",
        purpose: "Hears which sounds were actually pronounced",
        version: "2025-05-05",
        license: "Apache-2.0",
        source: "https://huggingface.co/excalibur12/\
                 wav2vec2-large-lv60_phoneme-timit_english_timit-4k",
        platform: None,
        url: hugging_face!(
            "excalibur12/wav2vec2-large-lv60_phoneme-timit_english_timit-4k",
            "40a033c49d0a444c76ee0f3ee709d19b5f06a3a7",
            "model.safetensors"
        ),
        size: 1_262_078_032,
        sha256: "1f83cf195a4dcce2bb42a6c9531100410ef0a1a26b561da871d15bd8d9250bf1",
        folder: "models/wav2vec2-timit",
        content: Content::File {
            name: "model.safetensors",
        },
    },
    Asset {
        id: DIALOGUE_SEPARATOR,
        name: "Hybrid Transformer Demucs",
        purpose: "Separates the dialogue from music and effects",
        version: "2026-08-31",
        // Of the demucs project: the model card declares none of its own.
        license: "MIT",
        source: "https://huggingface.co/adefossez/HTDemucs",
        platform: None,
        url: hugging_face!(
            "adefossez/HTDemucs",
            "cbc8a9b1a87023b7fd74e7b3412e6321c0eab003",
            "955717e8.safetensors"
        ),
        size: 84_025_440,
        sha256: "d9fa14133cfcc034a6758923bb3a8ca9f8dfd0b582134643bbf83f72c17576dd",
        folder: "models/htdemucs",
        content: Content::File {
            name: "955717e8.safetensors",
        },
    },
];

/// The entry with this id that works on this computer.
pub fn find(id: &str) -> Option<&'static Asset> {
    let current = Platform::current();
    TOOLS
        .iter()
        .chain(MODELS)
        .find(|asset| asset.id == id && (asset.platform.is_none() || asset.platform == current))
}

pub fn whisper(model: WhisperModel) -> Option<&'static Asset> {
    find(&format!("whisper-{}", model.key()))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn all() -> impl Iterator<Item = &'static Asset> {
        TOOLS.iter().chain(MODELS)
    }

    #[test]
    fn every_entry_is_pinned_to_its_exact_bytes() {
        for asset in all() {
            let hash = asset.sha256;
            assert!(asset.size > 0, "{}", asset.id);
            assert!(
                hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
                "{}",
                asset.id
            );
        }
        let hashes: HashSet<_> = all().map(|asset| asset.sha256).collect();
        assert_eq!(hashes.len(), all().count());
    }

    #[test]
    fn every_url_names_one_version_forever() {
        for Asset { url, id, .. } in all() {
            assert!(url.starts_with("https://") && !url.contains(' '), "{url}");
            assert!(!url.contains("latest") && !url.contains("/main/"), "{url}");
            if let Some(path) = url.strip_prefix("https://huggingface.co/") {
                let commit = path.split('/').nth(3).unwrap();
                assert!(
                    commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_hexdigit()),
                    "{id}"
                );
            }
        }
    }

    #[test]
    fn every_entry_says_what_it_is_and_under_which_terms() {
        for asset in all() {
            for text in [asset.name, asset.purpose, asset.version, asset.license] {
                assert!(!text.is_empty(), "{}", asset.id);
            }
            assert!(asset.source.starts_with("https://"), "{}", asset.id);
        }
    }

    #[test]
    fn entries_never_share_a_file_and_stay_in_the_managed_directory() {
        for platform in [Platform::WindowsX64, Platform::LinuxX64] {
            let mut ids = HashSet::new();
            let mut files = HashSet::new();
            for asset in all().filter(|a| a.platform.is_none_or(|p| p == platform)) {
                assert!(ids.insert(asset.id), "{} is repeated", asset.id);
                let names: Vec<&str> = match asset.content {
                    Content::File { name } => vec![name],
                    Content::Archive { members, .. } => members
                        .iter()
                        .filter_map(|member| member.rsplit('/').next())
                        .collect(),
                };
                for name in names {
                    let file = format!("{}/{name}", asset.folder);
                    assert!(
                        file.split('/')
                            .all(|part| !matches!(part, "" | "." | "..") && !part.contains('\\')),
                        "{file}"
                    );
                    assert!(files.insert(file.clone()), "{file} is repeated");
                }
            }
            for tool in [FFMPEG, YT_DLP, DENO] {
                assert!(ids.contains(tool), "{tool} is missing on {platform:?}");
            }
        }
    }

    #[test]
    fn a_folder_with_an_archive_holds_nothing_else() {
        for asset in all() {
            if matches!(asset.content, Content::Archive { .. }) {
                let owners: HashSet<_> = all()
                    .filter(|other| other.folder.starts_with(asset.folder))
                    .map(|other| other.id)
                    .collect();
                assert_eq!(owners.len(), 1, "{}", asset.folder);
            }
        }
    }

    #[test]
    fn every_whisper_model_can_be_downloaded() {
        for model in [
            WhisperModel::Tiny,
            WhisperModel::Base,
            WhisperModel::Small,
            WhisperModel::Medium,
        ] {
            assert!(whisper(model).unwrap().url.contains(model.key()));
        }
        assert!(find(WHISPER_VAD).is_some());
        assert!(find("whisper-large").is_none());
    }

    #[test]
    fn a_version_of_yt_dlp_lives_in_a_folder_with_its_name() {
        for asset in TOOLS.iter().filter(|asset| asset.id == YT_DLP) {
            assert_eq!(asset.folder, format!("{YT_DLP_FOLDER}/{}", asset.version));
            assert!(asset.url.contains(asset.version));
        }
    }
}
