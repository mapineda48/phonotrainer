//! ffmpeg, yt-dlp and WAV files, behind the domain ports.
//!
//! The tools run as separate processes and are never linked: the ffmpeg a user has may be built
//! with libraries whose licenses exclude the GPL, and a process boundary keeps the two works apart.

mod ffmpeg;
mod gate;
mod names;
mod process;
pub mod wav;
mod yt_dlp;

pub use ffmpeg::{Ffmpeg, MediaError, MediaInfo};
pub use names::SystemNames;
pub use process::ToolError;
pub use yt_dlp::{DownloadEvent, JsRuntime, YtDlp};
