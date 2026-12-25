//! Which library is open, or why none is.

use serde::Serialize;

use crate::error::CommandError;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(crate) struct LibraryInfo {
    /// Its folder, for the user to know. No command takes it.
    pub(crate) path: String,
    /// It is where PhonoTrainer puts it unless told otherwise.
    pub(crate) is_usual: bool,
    /// Why it is not open.
    pub(crate) problem: Option<CommandError>,
}
