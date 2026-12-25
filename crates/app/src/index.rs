//! What the library tells whoever keeps an index of its analyses.

use std::{collections::BTreeSet, error::Error};

use pt_domain::{Analysis, job::JobId};

use crate::store::AnalysisFolder;

/// The index could not be read or written. It can always be rebuilt from the documents, so this
/// never fails the analysis that caused it.
#[derive(Debug, thiserror::Error)]
#[error("the index of the library is not available")]
pub struct IndexError(#[from] pub Box<dyn Error + Send + Sync>);

/// An index of the finished analyses of a library. The documents are the truth: the library
/// compares [`LibraryIndex::jobs`] with its own when it is given the index, and whenever the index
/// asks for it ([`crate::library::Library::index_checker`]), and sends what is missing.
pub trait LibraryIndex: Send + Sync {
    /// Adds the analysis of a job, or replaces the one it had.
    fn index(
        &self,
        job: &JobId,
        folder: &AnalysisFolder,
        analysis: &Analysis,
    ) -> Result<(), IndexError>;

    /// The job is no longer in the library. Forgetting an unknown one is not an error.
    fn forget(&self, job: &JobId) -> Result<(), IndexError>;

    /// The jobs whose analysis is indexed as this version would index it.
    fn jobs(&self) -> Result<BTreeSet<JobId>, IndexError>;
}
