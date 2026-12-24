#[path = "src/command_names.rs"]
mod command_names;

fn main() {
    let commands: &[&str] = if std::env::var_os("CARGO_FEATURE_PROBE").is_some() {
        &["app_info", "reference", "watch_jobs", "probe_jobs"]
    } else {
        command_names::COMMANDS
    };
    let manifest = tauri_build::AppManifest::new().commands(commands);
    let attributes = tauri_build::Attributes::new().app_manifest(manifest);
    if let Err(error) = tauri_build::try_build(attributes) {
        println!("cargo::error={error:#}");
    }
}
