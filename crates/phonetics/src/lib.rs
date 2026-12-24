//! Dictionary, alignment, connected-speech rules and metrics: pure functions, no I/O.

pub mod align;
pub mod arpabet;
pub mod canonical;
mod ctc;
pub mod dictionary;
pub mod diff;
pub mod g2p;
pub mod lexicon;
pub mod metrics;
pub mod notices;
mod nuclei;
pub mod numerals;
pub mod reference;
pub mod rules;
mod sum;
mod symbol;
pub mod timit;

#[cfg(test)]
mod parity;
#[cfg(test)]
mod test_support;

/// Data built into the program is not what this version reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the {0} is damaged or of another version")]
pub struct BadAsset(&'static str);
