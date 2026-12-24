//! The application: from a media file to a finished analysis.
//!
//! - [`pipeline`]: the analysis itself, with every engine behind a port.
//! - [`store`]: a finished analysis in its folder.
//! - [`index`]: what an index of the library is told.
//! - [`reference`]: the texts and choices every interface shows.

pub mod index;
pub mod pipeline;
pub mod reference;
pub mod store;
