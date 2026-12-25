//! Where the application keeps its things, and what the user changed of that.

use std::{
    fs, io,
    io::Write,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tempfile::NamedTempFile;

/// The folder of this application among the local data of the user. The profile of the web view
/// is there too.
#[derive(Clone, Debug)]
pub(crate) struct Folders(PathBuf);

impl Folders {
    pub(crate) fn new(root: impl Into<PathBuf>) -> Self {
        Self(root.into())
    }

    /// The library, unless the user chose another place.
    pub(crate) fn library(&self) -> PathBuf {
        self.0.join("library")
    }

    /// Tools and models.
    pub(crate) fn components(&self) -> PathBuf {
        self.0.join("components")
    }

    /// The index of a library, which can be deleted at any time. It is here and not in the folder
    /// of the library because that may be on a network, where SQLite is not to be trusted, or
    /// belong to the previous application. The id of a library stays when its folder moves.
    pub(crate) fn corpus(&self, library_id: &str) -> PathBuf {
        self.0.join("corpus").join(format!("{library_id}.sqlite"))
    }

    pub(crate) fn logs(&self) -> PathBuf {
        self.0.join("logs")
    }

    #[cfg(feature = "probe")]
    pub(crate) fn web_view(&self) -> PathBuf {
        self.0.join("webview")
    }

    pub(crate) fn settings(&self) -> PathBuf {
        self.0.join("settings.json")
    }
}

/// What the user chose of this computer. How the interface looks is a matter of its own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Settings {
    /// The folder of the library, if it is not the usual one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) library: Option<PathBuf>,
    /// Of a newer version.
    #[serde(flatten)]
    others: Map<String, Value>,
}

impl Settings {
    /// The usual ones when there are none, or when they cannot be understood.
    pub(crate) fn read(path: &Path) -> Self {
        match fs::read(path).map(|json| serde_json::from_slice(&json)) {
            Ok(Ok(settings)) => settings,
            Ok(Err(error)) => {
                tracing::warn!(%error, "the settings are damaged: using the usual ones");
                Self::default()
            }
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    tracing::warn!(%error, "the settings cannot be read: using the usual ones");
                }
                Self::default()
            }
        }
    }

    pub(crate) fn write(&self, path: &Path) -> io::Result<()> {
        let folder = path.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(folder)?;
        let mut file = NamedTempFile::new_in(folder)?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_and_so_do_those_of_a_newer_version() {
        let folder = tempfile::tempdir().unwrap();
        let path = Folders::new(folder.path().join("data")).settings();
        assert_eq!(Settings::read(&path), Settings::default());

        fs::create_dir(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"phone": {"usb": true}}"#).unwrap();
        let mut settings = Settings::read(&path);
        settings.library = Some("D:/analyses".into());
        settings.write(&path).unwrap();
        assert_eq!(Settings::read(&path), settings);
        assert!(fs::read_to_string(&path).unwrap().contains("usb"));

        fs::write(&path, "{").unwrap();
        assert_eq!(Settings::read(&path), Settings::default());
    }
}
