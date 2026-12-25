//! The engines and tools installed on this computer, as the equipment of the library.
//!
//! The one place that knows which crates the engines come from. The window and the command line
//! share it, so that both make the same analysis.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use pt_app::{
    library::{Analyze, Component, Equipment, Needs, NotReady},
    pipeline::{Analyzer, Engines},
};
use pt_asr::{Compute, WhisperCpp};
use pt_assets::{
    Asset, AssetError, Store, Tool, Update,
    catalog::{
        self, DENO, DIALOGUE_SEPARATOR, FFMPEG, GPU_PROVIDER, PHONE_RECOGNIZER, WHISPER_VAD, YT_DLP,
    },
};
use pt_domain::ports::{
    DialogueSeparator, MediaDownloader, MediaInspector, Monitor, NameResolver, PortError,
    phone_library::MediaFacts,
};
use pt_media::{Ffmpeg, JsRuntime, SystemNames, YtDlp};
use pt_onnx::{GPU_PROVIDER_FILE, HtDemucs, Wav2Vec2};

/// For the filter of a log: the engines tell every step of their work, and ONNX Runtime warns of
/// what is as it should be.
pub const QUIET_ENGINES: &str = "whisper_rs=warn,ort=error";

/// What the managed folder holds, and the tools the user has on the `PATH`.
#[derive(Clone, Debug)]
pub struct Installed(Store);

impl Installed {
    pub const fn new(store: Store) -> Self {
        Self(store)
    }

    /// What has to be installed before a job with these needs.
    pub fn missing(&self, needs: &Needs<'_>) -> Vec<&'static Asset> {
        let mut parts = vec![FFMPEG];
        if needs.download {
            parts.extend([YT_DLP, DENO]);
        }
        let mut assets: Vec<_> = parts.into_iter().filter_map(catalog::find).collect();
        assets.extend(catalog::whisper(needs.options.whisper_model));
        let mut models = vec![WHISPER_VAD, PHONE_RECOGNIZER];
        if needs.options.separate_dialogue {
            models.push(DIALOGUE_SEPARATOR);
        }
        assets.extend(models.into_iter().filter_map(catalog::find));
        assets.retain(|asset| !self.has(asset));
        assets
    }

    /// Whether it is installed, or the user has one of their own that serves.
    pub fn has(&self, asset: &Asset) -> bool {
        let tool = |tool| self.0.tool(tool).is_some();
        match asset.id {
            FFMPEG => tool(Tool::Ffmpeg) && tool(Tool::Ffprobe),
            YT_DLP => tool(Tool::YtDlp),
            DENO => self.js_runtime().is_some(),
            _ => self.0.installed(asset).is_some(),
        }
    }

    /// Looks for a later yt-dlp, installs it if there is one and it runs here, and uses it from
    /// then on. `Store::undo_yt_dlp_update` goes back.
    pub fn update_yt_dlp(&self, monitor: &dyn Monitor) -> Result<Update, AssetError> {
        let says_its_version = |program: &Path| {
            // It only needs ffmpeg to download.
            let version = YtDlp::new(program, "ffmpeg").version(monitor);
            version.map_err(PortError::from)
        };
        self.0.update_yt_dlp(&says_its_version, monitor)
    }

    /// The engines of an analysis. They read their models when they are first used.
    pub fn engines(&self) -> Result<Engines, PortError> {
        let speech = self.model(WHISPER_VAD)?;
        let speech = speech.parent().map(PathBuf::from).unwrap_or_default();
        let gpu = catalog::find(GPU_PROVIDER)
            .and_then(|asset| self.0.installed(asset))
            .map(|folder| folder.join(GPU_PROVIDER_FILE));

        let mut phones = Wav2Vec2::new(self.model(PHONE_RECOGNIZER)?);
        if let Some(gpu) = &gpu {
            phones = phones.with_gpu(gpu);
        }
        // Not every job needs it: the ones that do are not queued without it.
        let separator = match self.model(DIALOGUE_SEPARATOR) {
            Ok(weights) => {
                let mut separator = HtDemucs::new(weights, Box::new(self.ffmpeg()?));
                if let Some(gpu) = &gpu {
                    separator = separator.with_gpu(gpu);
                }
                Some(Box::new(separator) as Box<dyn DialogueSeparator>)
            }
            Err(_) => None,
        };
        tracing::info!(
            gpu = gpu.is_some(),
            separator = separator.is_some(),
            "engines chosen"
        );
        Ok(Engines {
            media: Box::new(self.ffmpeg()?),
            separator,
            // On the CPU also where there is a GPU: with whisper.cpp built for Vulkan, the
            // application would not start on a computer without Vulkan.
            speech: Box::new(WhisperCpp::new(speech, Compute::Cpu)),
            phones: Box::new(phones),
        })
    }

    /// Where the hosts of the links are. The same for checking a link of a phone and for
    /// downloading it.
    pub fn names() -> Arc<dyn NameResolver> {
        Arc::new(SystemNames)
    }

    fn ffmpeg(&self) -> Result<Ffmpeg, PortError> {
        Ok(Ffmpeg::new(
            self.tool(Tool::Ffmpeg, FFMPEG)?,
            self.tool(Tool::Ffprobe, FFMPEG)?,
        ))
    }

    /// YouTube hides the addresses of its videos behind a JavaScript puzzle.
    fn js_runtime(&self) -> Option<JsRuntime> {
        let deno = self.0.tool(Tool::Deno).map(JsRuntime::Deno);
        deno.or_else(|| self.0.tool(Tool::Node).map(JsRuntime::Node))
    }

    fn tool(&self, tool: Tool, id: &str) -> Result<PathBuf, PortError> {
        self.0.tool(tool).ok_or_else(|| not_installed(id))
    }

    fn model(&self, id: &str) -> Result<PathBuf, PortError> {
        catalog::find(id)
            .and_then(|asset| self.0.installed(asset))
            .ok_or_else(|| not_installed(id))
    }
}

fn not_installed(id: &str) -> PortError {
    PortError::Unavailable {
        what: catalog::find(id).map_or(id, |asset| asset.name).to_owned(),
        reason: "it is not installed".to_owned(),
    }
}

impl Equipment for Installed {
    fn check(&self, needs: &Needs<'_>) -> Result<(), NotReady> {
        let missing = self.missing(needs);
        if missing.is_empty() {
            return Ok(());
        }
        let component = |asset: &Asset| Component {
            id: asset.id.to_owned(),
            name: asset.name.to_owned(),
            size: asset.size,
        };
        Err(NotReady::Missing(
            missing.into_iter().map(component).collect(),
        ))
    }

    fn analyzer(&self) -> Result<Box<dyn Analyze>, PortError> {
        let analyzer = Analyzer::new(self.engines()?)
            .map_err(|error| PortError::failed("the engines cannot be used", error))?;
        Ok(Box::new(analyzer))
    }

    fn downloader(&self) -> Result<Box<dyn MediaDownloader>, PortError> {
        let downloader = YtDlp::new(
            self.tool(Tool::YtDlp, YT_DLP)?,
            self.tool(Tool::Ffmpeg, FFMPEG)?,
        )
        .with_guards(Self::names(), self.ffmpeg()?);
        Ok(Box::new(match self.js_runtime() {
            Some(runtime) => downloader.with_js_runtime(runtime),
            None => downloader,
        }))
    }
}

/// With the ffprobe there is when it is asked: it may have been installed a moment ago.
impl MediaInspector for Installed {
    fn inspect(&self, media: &Path) -> Result<MediaFacts, PortError> {
        self.ffmpeg()?.inspect(media)
    }
}

#[cfg(test)]
mod tests {
    use pt_domain::job::{AnalysisOptions, WhisperModel};

    use super::*;

    /// The models that a job would ask for where nothing is installed. This computer may have
    /// tools of its own.
    fn models(options: &AnalysisOptions) -> Vec<&'static str> {
        let folder = tempfile::tempdir().unwrap();
        let installed = Installed::new(Store::new(folder.path()));
        let needs = Needs {
            options,
            download: true,
        };
        let missing = installed.missing(&needs).into_iter().map(|asset| asset.id);
        missing
            .filter(|id| ![FFMPEG, YT_DLP, DENO].contains(id))
            .collect()
    }

    #[test]
    fn only_what_a_job_uses_is_asked_for() {
        let mut options = AnalysisOptions {
            whisper_model: WhisperModel::Tiny,
            ..AnalysisOptions::default()
        };
        let speech = ["whisper-tiny", WHISPER_VAD, PHONE_RECOGNIZER];
        assert_eq!(
            models(&options),
            [&speech[..], &[DIALOGUE_SEPARATOR]].concat()
        );
        options.separate_dialogue = false;
        assert_eq!(models(&options), speech);
    }

    #[test]
    fn without_models_there_are_no_engines() {
        let folder = tempfile::tempdir().unwrap();
        let installed = Installed::new(Store::new(folder.path()));
        assert!(matches!(
            installed.analyzer(),
            Err(PortError::Unavailable { .. })
        ));
    }
}
