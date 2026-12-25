//! The application: from a media file to a finished analysis.
//!
//! - [`pipeline`]: the analysis itself, with every engine behind a port.
//! - [`store`]: a finished analysis in its folder.
//! - [`library`]: every analysis of a workspace, and the queue that makes them.
//! - [`phone`]: the library, for the phones paired with this computer.
//! - [`index`]: what an index of the library is told.
//! - [`corpus`]: that index, and what it answers about every analysis together.
//! - [`review`]: what a person who listens says of an analysis.
//! - [`practice`]: a learner's recording next to a phrase of a clip.
//! - [`report`]: an analysis as a page to read without the application.
//! - [`reference`]: the texts and choices every interface shows.

pub mod corpus;
pub mod index;
pub mod library;
pub mod phone;
pub mod pipeline;
pub mod practice;
pub mod reference;
pub mod report;
pub mod review;
pub mod store;
#[cfg(test)]
mod test_support;
