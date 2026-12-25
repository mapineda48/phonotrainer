use std::{error::Error, io};

use rusqlite::ErrorCode;

use crate::index::IndexError;

/// Why the corpus could not answer or be written.
#[derive(Debug, thiserror::Error)]
pub enum CorpusError {
    /// Another program holds the file. Trying again later may work.
    #[error("the index of the library is in use by another program")]
    Busy(#[source] rusqlite::Error),
    /// The one made again in its place was damaged too, more than once.
    #[error("the index of the library gets damaged again and again: the disk may be failing")]
    Damaged(#[source] rusqlite::Error),
    /// The file cannot be read or written: permissions, a full disk.
    #[error("the index of the library cannot be used")]
    Unavailable(#[source] Box<dyn Error + Send + Sync>),
}

impl From<rusqlite::Error> for CorpusError {
    fn from(error: rusqlite::Error) -> Self {
        use rusqlite::Error::{
            FromSqlConversionFailure, IntegralValueOutOfRange, InvalidColumnType,
        };
        match error.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Self::Busy(error),
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => Self::Damaged(error),
            // A value this version never writes.
            None if matches!(
                error,
                FromSqlConversionFailure(..) | IntegralValueOutOfRange(..) | InvalidColumnType(..)
            ) =>
            {
                Self::Damaged(error)
            }
            _ => Self::Unavailable(error.into()),
        }
    }
}

impl From<io::Error> for CorpusError {
    fn from(error: io::Error) -> Self {
        Self::Unavailable(error.into())
    }
}

impl From<CorpusError> for IndexError {
    fn from(error: CorpusError) -> Self {
        Self(error.into())
    }
}
