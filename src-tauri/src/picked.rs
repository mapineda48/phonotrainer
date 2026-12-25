//! Files and folders the user chose, in a dialog or by dropping them on the window.
//!
//! The page receives a handle and a name. It cannot name a path itself, so nothing that runs in
//! it can read a file the user did not choose.

use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

use indexmap::IndexMap;
use pt_app::library::media_extensions;
use serde::Serialize;

use crate::state::lock;

/// Something the user chose. The handle stands for it in later calls.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(crate) struct Picked {
    handle: String,
    name: String,
    kind: PickedKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub(crate) enum PickedKind {
    /// It can be analyzed.
    Media,
    /// It may hold an analysis made elsewhere.
    Folder,
    Other,
}

/// What each handle stands for.
#[derive(Debug, Default)]
pub(crate) struct Picks(Mutex<Handles>);

#[derive(Debug, Default)]
struct Handles {
    paths: IndexMap<String, PathBuf>,
    given: u64,
}

impl Picks {
    /// The page uses one or two at a time.
    const KEPT: usize = 100;

    pub(crate) fn add(&self, path: PathBuf) -> Picked {
        let mut handles = lock(&self.0);
        handles.given += 1;
        let picked = Picked {
            handle: format!("picked-{}", handles.given),
            name: name_of(&path),
            kind: kind_of(&path),
        };
        if handles.paths.len() == Self::KEPT {
            handles.paths.shift_remove_index(0);
        }
        handles.paths.insert(picked.handle.clone(), path);
        picked
    }

    pub(crate) fn path(&self, handle: &str) -> Option<PathBuf> {
        lock(&self.0).paths.get(handle).cloned()
    }
}

fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

fn kind_of(path: &Path) -> PickedKind {
    let is_media = || {
        let extension = path.extension().unwrap_or_default();
        media_extensions().any(|known| extension.eq_ignore_ascii_case(known))
    };
    if path.is_dir() {
        PickedKind::Folder
    } else if is_media() {
        PickedKind::Media
    } else {
        PickedKind::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handle_stands_for_what_was_chosen_and_nothing_else_does() {
        let folder = tempfile::tempdir().unwrap();
        let picks = Picks::default();
        let chosen = |name: &str| picks.add(folder.path().join(name));
        let clip = chosen("Clip.MP4");
        assert_eq!(
            (clip.name.as_str(), clip.kind),
            ("Clip.MP4", PickedKind::Media)
        );
        assert_eq!(
            picks.path(&clip.handle),
            Some(folder.path().join("Clip.MP4"))
        );
        assert_eq!(chosen("thesis.docx").kind, PickedKind::Other);
        assert_eq!(chosen("").kind, PickedKind::Folder);
        assert_eq!(picks.path("C:/Windows/win.ini"), None);

        for _ in 0..Picks::KEPT {
            chosen("other.mp4");
        }
        assert_eq!(picks.path(&clip.handle), None);
        assert_eq!(lock(&picks.0).paths.len(), Picks::KEPT);
    }
}
