// Shared with build.rs, which gives each command a permission, and with the generated TypeScript.

/// The commands the interface can call. A command missing here is refused at run time.
pub(crate) const COMMANDS: &[&str] = &[
    "app_info",
    "reference",
    "watch_jobs",
    "choose_media",
    "choose_results",
    "create_job",
    "import_results",
    "cancel_job",
    "delete_job",
    "rerun_job",
    "analysis",
    "library_info",
    "choose_library",
    "use_usual_library",
    "reopen_library",
    "components",
    "install_components",
    "cancel_component",
    "update_yt_dlp",
    "undo_yt_dlp_update",
    "show_logs",
];
