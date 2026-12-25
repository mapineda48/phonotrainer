#[path = "src/command_names.rs"]
mod command_names;

fn main() {
    let mut commands = command_names::COMMANDS.to_vec();
    if std::env::var_os("CARGO_FEATURE_PROBE").is_some() {
        commands.push("probe_drop");
    }
    // It asks for `'static`, and this program is about to end.
    let manifest = tauri_build::AppManifest::new().commands(commands.leak());
    let attributes = tauri_build::Attributes::new().app_manifest(manifest);
    if let Err(error) = tauri_build::try_build(attributes) {
        println!("cargo::error={error:#}");
    }
}
