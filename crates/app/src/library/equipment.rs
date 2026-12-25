//! What making an analysis takes, which the library is given and may not be there yet.

use std::path::Path;

use pt_domain::{
    Analysis,
    job::AnalysisOptions,
    ports::{MediaDownloader, PortError},
};

use crate::{
    pipeline::{AnalysisMonitor, AnalyzeError, Analyzer},
    store::AnalysisFolder,
};

/// Makes one analysis at a time. It is [`Analyzer`], or something that takes its place in a test.
pub trait Analyze: Send {
    fn analyze(
        &mut self,
        source: &Path,
        options: &AnalysisOptions,
        folder: &AnalysisFolder,
        monitor: &dyn AnalysisMonitor,
    ) -> Result<Analysis, AnalyzeError>;
}

impl Analyze for Analyzer {
    fn analyze(
        &mut self,
        source: &Path,
        options: &AnalysisOptions,
        folder: &AnalysisFolder,
        monitor: &dyn AnalysisMonitor,
    ) -> Result<Analysis, AnalyzeError> {
        Analyzer::analyze(self, source, options, folder, monitor)
    }
}

/// Where the library gets its engines. They are loaded for the first job that needs them and not
/// before, so that the library opens at once and also on a computer that has none.
pub trait Equipment: Send + Sync {
    /// Whether a job with these needs could run now. It is asked before queuing one and again
    /// when its turn comes, so it only looks at which files are there.
    fn check(&self, needs: &Needs<'_>) -> Result<(), NotReady>;

    /// Loads the engines. The library keeps the analyzer while there is work.
    fn analyzer(&self) -> Result<Box<dyn Analyze>, PortError>;

    fn downloader(&self) -> Result<Box<dyn MediaDownloader>, PortError>;
}

#[derive(Clone, Copy, Debug)]
pub struct Needs<'a> {
    pub options: &'a AnalysisOptions,
    /// The media is on the web.
    pub download: bool,
}

/// A job cannot run yet.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotReady {
    /// Nothing that can be installed would change it.
    #[error("this version of PhonoTrainer cannot make analyses")]
    NoEngines,
    #[error("some components have to be installed first: {}", names(.0))]
    Missing(Vec<Component>),
}

/// A tool or a model that can be installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Component {
    pub id: String,
    pub name: String,
    /// Bytes to download.
    pub size: u64,
}

fn names(components: &[Component]) -> String {
    let names: Vec<&str> = components.iter().map(|c| c.name.as_str()).collect();
    names.join(", ")
}
