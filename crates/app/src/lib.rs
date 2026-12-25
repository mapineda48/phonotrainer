//! The application: from a media file to a finished analysis.
//!
//! - [`pipeline`]: the analysis itself, with every engine behind a port.
//! - [`store`]: a finished analysis in its folder.
//! - [`index`]: what an index of the library is told.
//! - [`corpus`]: that index, and what it answers about every analysis together.
//! - [`review`]: what a person who listens says of an analysis.
//! - [`practice`]: a learner's recording next to a phrase of a clip.

pub mod corpus;
pub mod index;
pub mod pipeline;
pub mod practice;
pub mod review;
pub mod store;
#[cfg(test)]
mod test_support;
