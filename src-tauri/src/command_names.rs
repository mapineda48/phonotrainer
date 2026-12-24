// Shared with build.rs, which gives each command a permission, and with the generated TypeScript.

/// The commands the interface can call. A command missing here is refused at run time.
pub(crate) const COMMANDS: &[&str] = &["app_info", "reference", "watch_jobs"];
