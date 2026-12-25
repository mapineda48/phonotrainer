//! The engines of this build. This is the one place that knows which crates they come from.

use pt_app::pipeline::Engines;
use pt_assets::Store;
use pt_domain::ports::PortError;

/// Whether [`load`] can work at all. While it cannot, nothing is queued and the interface says
/// that this version makes no analyses, instead of asking for models that nothing would use.
pub(crate) const INCLUDED: bool = false;

/// Loads the engines from the managed folder, once `equipment::missing` finds nothing missing.
pub(crate) fn load(_store: &Store) -> Result<Engines, PortError> {
    Err(PortError::Unavailable {
        what: "the analysis".to_owned(),
        reason: "this build has no engines".to_owned(),
    })
}
