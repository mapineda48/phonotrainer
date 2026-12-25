//! The command line: the analysis of the window, on one file and without a library.
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "the terminal is its interface"
)]

mod terminal;

use std::{error::Error, path::PathBuf, process::ExitCode};

use clap::{Args, Parser, Subcommand};
use pt_app::{
    library::{Equipment, Needs},
    store::AnalysisFolder,
};
use pt_assets::{
    Asset, Store,
    catalog::{self, GPU_PROVIDER},
};
use pt_domain::{
    Analysis,
    job::{AnalysisOptions, WhisperModel},
    ports::DownloadRequest,
};
use pt_engines::{Installed, QUIET_ENGINES};
use tracing_subscriber::EnvFilter;

use terminal::Terminal;

/// The folder of the window among the local data of the user: both use the same components.
const APPLICATION: &str = "com.mapineda48.phonotrainer";

/// Phonetic analyzer of native English speech.
#[derive(Debug, Parser)]
#[command(name = "phonotrainer", version)]
struct Cli {
    /// Folder of the tools and models [default: the one of the application]
    #[arg(long, global = true, value_name = "FOLDER")]
    components: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Analyze a video, an audio file or a link
    Analyze(Analyze),
    /// Download the tools and models an analysis needs
    Install(Install),
}

#[derive(Debug, Args)]
struct Analyze {
    /// A file, or the link of a video
    media: String,
    /// Folder of the results
    #[arg(short, long, default_value = "out")]
    out: PathBuf,
    #[command(flatten)]
    options: Options,
    /// Of a link, download the audio only
    #[arg(long)]
    audio_only: bool,
    /// Folder for the video of a link
    #[arg(long, default_value = "downloads")]
    download_dir: PathBuf,
}

#[derive(Debug, Args)]
struct Install {
    #[command(flatten)]
    options: Options,
    /// Also what it takes to run on the graphics card
    #[arg(long)]
    gpu: bool,
}

#[derive(Debug, Args)]
struct Options {
    /// tiny, base, small or medium: larger ones make fewer mistakes and take longer
    #[arg(long, default_value = "small", value_parser = whisper_model)]
    whisper_model: WhisperModel,
    #[arg(long, default_value = "en")]
    language: String,
    /// Analyze the recording as it is, with its music and effects
    #[arg(long)]
    no_separate_dialogue: bool,
}

impl From<Options> for AnalysisOptions {
    fn from(options: Options) -> Self {
        Self {
            whisper_model: options.whisper_model,
            language: options.language,
            separate_dialogue: !options.no_separate_dialogue,
        }
    }
}

fn whisper_model(name: &str) -> Result<WhisperModel, String> {
    let known = WhisperModel::ALL.into_iter().find(|m| m.key() == name);
    known.ok_or_else(|| "it is tiny, base, small or medium".to_owned())
}

fn main() -> ExitCode {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(format!("warn,{QUIET_ENGINES}")));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            let mut cause = error.source();
            while let Some(error) = cause {
                eprintln!("  because {error}");
                cause = error.source();
            }
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), Box<dyn Error>> {
    let folder = match cli.components {
        Some(folder) => folder,
        None => dirs::data_local_dir()
            .ok_or("the folder of the components is not known: give it with --components")?
            .join(APPLICATION)
            .join("components"),
    };
    let store = Store::new(folder);
    let terminal = Terminal::new()?;
    match cli.command {
        Command::Analyze(request) => analyze(request, store, &terminal),
        Command::Install(request) => install(request, store, &terminal),
    }
}

fn analyze(request: Analyze, store: Store, terminal: &Terminal) -> Result<(), Box<dyn Error>> {
    let options = AnalysisOptions::from(request.options);
    let is_link = request.media.starts_with("https://") || request.media.starts_with("http://");
    let installed = Installed::new(store);
    let needs = Needs {
        options: &options,
        download: is_link,
    };
    installed
        .check(&needs)
        .map_err(|error| format!("{error}. `phonotrainer install` downloads them"))?;

    let media = if is_link {
        let request = DownloadRequest {
            url: &request.media,
            audio_only: request.audio_only,
            directory: &request.download_dir,
            limits: None,
        };
        installed.downloader()?.download(&request, terminal)?
    } else {
        PathBuf::from(request.media)
    };
    let folder = AnalysisFolder::new(&request.out);
    let analysis = installed
        .analyzer()?
        .analyze(&media, &options, &folder, terminal)?;
    terminal.end();
    let report = folder.write_report()?;
    summarize(&analysis, &[folder.document(), report]);
    Ok(())
}

fn summarize(analysis: &Analysis, files: &[PathBuf]) {
    let words: usize = analysis.segments.iter().map(|s| s.words.len()).sum();
    println!(
        "{}: {} phrases, {words} words",
        analysis.meta.source,
        analysis.segments.len()
    );
    for (phenomenon, count) in &analysis.summary.phenomena_counts {
        println!("{count:6}  {}", phenomenon.key());
    }
    for file in files {
        println!("{}", file.display());
    }
}

fn install(request: Install, store: Store, terminal: &Terminal) -> Result<(), Box<dyn Error>> {
    let options = AnalysisOptions::from(request.options);
    let needs = Needs {
        options: &options,
        download: true,
    };
    let mut wanted: Vec<&Asset> = Installed::new(store.clone()).missing(&needs);
    if request.gpu {
        let provider = catalog::find(GPU_PROVIDER).ok_or("there is none for this system")?;
        wanted.extend(store.installed(provider).is_none().then_some(provider));
    }
    if wanted.is_empty() {
        println!("Everything is installed.");
    }
    for asset in wanted {
        terminal.start(format!(
            "{} {} ({} MB, {})",
            asset.name,
            asset.version,
            asset.size.div_ceil(1_000_000),
            asset.license
        ));
        store.install(asset, terminal)?;
        terminal.end();
    }
    Ok(())
}
