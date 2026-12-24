//! Dictionary, alignment, connected-speech rules and metrics: pure functions, no I/O.

pub mod diff;
pub mod lexicon;
pub mod metrics;
pub mod reference;
pub mod rules;

mod nuclei;
mod sum;
mod symbol;
#[cfg(test)]
mod test_support;
