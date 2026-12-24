//! The application: from a media file to a finished analysis.
//!
//! - [`pipeline`]: the analysis itself, with every engine behind a port.
//! - [`store`]: a finished analysis in its folder.
//! - [`library`]: every analysis of a workspace, and the queue that makes them.
//! - [`index`]: what an index of the library is told.
//! - [`reference`]: the texts and choices every interface shows.

pub mod index;
pub mod library;
pub mod pipeline;
pub mod reference;
pub mod store;
