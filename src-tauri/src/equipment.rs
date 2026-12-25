//! What the library needs to make an analysis, out of the managed folder.

use pt_app::{
    library::{Analyze, Component, Equipment, Needs, NotReady},
    pipeline::Analyzer,
};
use pt_assets::{
    Asset, Store, Tool,
    catalog::{self, DENO, DIALOGUE_SEPARATOR, FFMPEG, PHONE_RECOGNIZER, WHISPER_VAD, YT_DLP},
};
use pt_domain::ports::{MediaDownloader, PortError};
use pt_media::{JsRuntime, YtDlp};

use crate::engines;

/// The engines and the tools installed on this computer.
#[derive(Clone, Debug)]
pub(crate) struct Installed(pub(crate) Store);

impl Equipment for Installed {
    fn check(&self, needs: &Needs<'_>) -> Result<(), NotReady> {
        if !engines::INCLUDED {
            return Err(NotReady::NoEngines);
        }
        match missing(&self.0, needs) {
            missing if missing.is_empty() => Ok(()),
            missing => Err(NotReady::Missing(missing)),
        }
    }

    fn analyzer(&self) -> Result<Box<dyn Analyze>, PortError> {
        let analyzer = Analyzer::new(engines::load(&self.0)?)
            .map_err(|error| PortError::failed("the engines cannot be used", error))?;
        Ok(Box::new(analyzer))
    }

    fn downloader(&self) -> Result<Box<dyn MediaDownloader>, PortError> {
        let store = &self.0;
        let tool = |tool, what: &str| {
            store.tool(tool).ok_or_else(|| PortError::Unavailable {
                what: what.to_owned(),
                reason: "it is not installed".to_owned(),
            })
        };
        let mut downloader = YtDlp::new(tool(Tool::YtDlp, YT_DLP)?, tool(Tool::Ffmpeg, FFMPEG)?);
        if let Some(runtime) = js_runtime(store) {
            downloader = downloader.with_js_runtime(runtime);
        }
        Ok(Box::new(downloader))
    }
}

/// YouTube hides the addresses of its videos behind a JavaScript puzzle.
fn js_runtime(store: &Store) -> Option<JsRuntime> {
    let deno = store.tool(Tool::Deno).map(JsRuntime::Deno);
    deno.or_else(|| store.tool(Tool::Node).map(JsRuntime::Node))
}

/// What has to be installed before a job with these needs.
pub(crate) fn missing(store: &Store, needs: &Needs<'_>) -> Vec<Component> {
    let mut missing: Vec<&Asset> = Vec::new();
    let mut need = |is_there: bool, asset: Option<&'static Asset>| {
        if !is_there {
            missing.extend(asset);
        }
    };
    need(has_own_or_managed(store, FFMPEG), catalog::find(FFMPEG));
    if needs.download {
        need(has_own_or_managed(store, YT_DLP), catalog::find(YT_DLP));
        need(js_runtime(store).is_some(), catalog::find(DENO));
    }
    let mut models = vec![
        catalog::whisper(needs.options.whisper_model),
        catalog::find(WHISPER_VAD),
        catalog::find(PHONE_RECOGNIZER),
    ];
    if needs.options.separate_dialogue {
        models.push(catalog::find(DIALOGUE_SEPARATOR));
    }
    for model in models.into_iter().flatten() {
        need(store.installed(model).is_some(), Some(model));
    }
    missing
        .into_iter()
        .map(|asset| Component {
            id: asset.id.to_owned(),
            name: asset.name.to_owned(),
            size: asset.size,
        })
        .collect()
}

/// A tool may also be the user's own, from PATH.
pub(crate) fn has_own_or_managed(store: &Store, id: &str) -> bool {
    let has = |tool| store.tool(tool).is_some();
    match id {
        FFMPEG => has(Tool::Ffmpeg) && has(Tool::Ffprobe),
        YT_DLP => has(Tool::YtDlp),
        DENO => has(Tool::Deno),
        _ => catalog::find(id).is_some_and(|asset| store.installed(asset).is_some()),
    }
}

#[cfg(test)]
mod tests {
    use pt_domain::job::{AnalysisOptions, WhisperModel};

    use super::*;

    #[test]
    fn only_what_a_job_uses_is_asked_for() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::new(folder.path());
        let mut options = AnalysisOptions {
            whisper_model: WhisperModel::Tiny,
            ..AnalysisOptions::default()
        };
        let models = |options: &AnalysisOptions| -> Vec<String> {
            let needs = Needs {
                options,
                download: false,
            };
            let missing = missing(&store, &needs).into_iter().map(|c| c.id);
            // This computer may have a copy of its own.
            missing.filter(|id| id != FFMPEG).collect()
        };
        assert_eq!(
            models(&options),
            [
                "whisper-tiny",
                WHISPER_VAD,
                PHONE_RECOGNIZER,
                DIALOGUE_SEPARATOR
            ]
        );
        options.separate_dialogue = false;
        assert_eq!(
            models(&options),
            ["whisper-tiny", WHISPER_VAD, PHONE_RECOGNIZER]
        );
    }

    #[test]
    fn a_build_without_engines_asks_for_no_downloads() {
        let folder = tempfile::tempdir().unwrap();
        let equipment = Installed(Store::new(folder.path()));
        let needs = Needs {
            options: &AnalysisOptions::default(),
            download: true,
        };
        if engines::INCLUDED {
            assert!(matches!(equipment.check(&needs), Err(NotReady::Missing(_))));
        } else {
            assert_eq!(equipment.check(&needs), Err(NotReady::NoEngines));
            assert!(equipment.analyzer().is_err());
        }
    }
}
