//! Dictionary, alignment, connected-speech rules and metrics: pure functions, no I/O.

pub mod diff;

mod nuclei;
mod sum;
mod symbol;
#[cfg(test)]
mod test_support;
