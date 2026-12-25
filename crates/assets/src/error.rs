use std::{
    error::Error,
    io,
    path::{Path, PathBuf},
};

use pt_domain::ports::PortError;

#[derive(Debug, thiserror::Error)]
pub enum AssetError {
    #[error("cancelled")]
    Cancelled,
    /// No connection, or one that was cut too many times. What arrived is kept: asking again
    /// continues from there.
    #[error("the connection failed while downloading {url}")]
    Connection {
        url: String,
        #[source]
        source: Box<dyn Error + Send + Sync>,
    },
    #[error("the server answered {status} for {url}")]
    Refused { url: String, status: u16 },
    #[error("{url} has {actual} bytes instead of {expected}")]
    WrongSize {
        url: String,
        expected: u64,
        actual: u64,
    },
    #[error("{url} is not the expected file: its SHA-256 is {actual} instead of {expected}")]
    WrongHash {
        url: String,
        expected: String,
        actual: String,
    },
    #[error("there is no space left on the disk for {}", path.display())]
    DiskFull { path: PathBuf },
    #[error("cannot use {}", path.display())]
    File {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("the archive does not contain {member}")]
    MissingMember { member: String },
    #[error("the archive cannot be read")]
    BadArchive(#[source] Box<dyn Error + Send + Sync>),
    #[error("the releases of yt-dlp could not be understood: {0}")]
    BadRelease(String),
    /// Whoever published it does not have the key of yt-dlp, or yt-dlp changed its key.
    #[error("the checksums of yt-dlp {0} are not signed with its key")]
    NotSigned(String),
    /// It is what its authors published, and this computer does not run it.
    #[error("yt-dlp {version} does not run here")]
    DoesNotRun {
        version: String,
        #[source]
        source: PortError,
    },
    #[error("there is no {0} for this computer")]
    UnsupportedPlatform(&'static str),
}

impl AssetError {
    pub(crate) fn file(path: &Path, source: io::Error) -> Self {
        let path = path.to_owned();
        match source.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Self::DiskFull { path },
            _ => Self::File { path, source },
        }
    }
}

impl From<AssetError> for PortError {
    fn from(error: AssetError) -> Self {
        match error {
            AssetError::Cancelled => Self::Cancelled,
            error => Self::failed("the download failed", error),
        }
    }
}

/// Ends the call once the user cancels.
pub(crate) fn checkpoint(monitor: &dyn pt_domain::ports::Monitor) -> Result<(), AssetError> {
    if monitor.is_cancelled() {
        Err(AssetError::Cancelled)
    } else {
        Ok(())
    }
}
