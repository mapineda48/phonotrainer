//! Every analysis of the library together.
//!
//! A document answers what happens in its clip. It cannot answer "show me every flap so far", or
//! how "to" has been said across six episodes: for that, the words and the labels of each finished
//! analysis are kept in an SQLite file. That file is a cache of the documents and holds nothing of
//! its own, so it can be deleted at any time.

mod answers;
mod database;
mod error;
mod keys;
mod queries;
#[cfg(test)]
mod tests;
mod writing;

use std::{collections::BTreeSet, path::Path};

use pt_domain::{Analysis, job::JobId};

pub use answers::{
    CorpusAnalyses, CorpusAnalysis, CorpusReduction, CorpusStats, LabeledWord, Occurrence,
    OccurrenceQuery, Occurrences, PhenomenonCount, WordVariant, WordVariants,
};
pub use error::CorpusError;

use crate::{
    index::{IndexError, LibraryIndex},
    store::AnalysisFolder,
};
use database::Database;

/// The index of the library. It can be shared between threads: queries do not wait for each other
/// nor for an analysis being indexed.
#[derive(Debug)]
pub struct Corpus {
    database: Database,
}

impl Corpus {
    /// Opens the file, which is created when missing. One that is damaged or of another version is
    /// set aside and the corpus starts empty, for the library to fill it again. One that is locked
    /// or cannot be read is left as it is.
    pub fn open(path: &Path) -> Result<Self, CorpusError> {
        Ok(Self {
            database: Database::open(path)?,
        })
    }
}

impl LibraryIndex for Corpus {
    fn index(
        &self,
        job: &JobId,
        folder: &AnalysisFolder,
        analysis: &Analysis,
    ) -> Result<(), IndexError> {
        Ok(self.store(job, folder, analysis)?)
    }

    fn forget(&self, job: &JobId) -> Result<(), IndexError> {
        Ok(self.remove(job)?)
    }

    fn jobs(&self) -> Result<BTreeSet<JobId>, IndexError> {
        Ok(self.current_jobs()?)
    }
}
