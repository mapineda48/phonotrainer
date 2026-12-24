//! The types the interface shares with this side: `web/src/bindings.ts`.
//!
//! `cargo test -p phonotrainer-desktop` fails when that file is stale. To write it again:
//!
//! ```bash
//! UPDATE_BINDINGS=1 cargo test -p phonotrainer-desktop bindings
//! ```

use std::{collections::BTreeMap, fmt::Write, path::Path};

use pt_domain::{
    Analysis,
    job::{AnalysisOptions, JobStatus, Progress},
};
use ts_rs::{Config, TS, TypeVisitor};

use crate::{
    command_names::COMMANDS,
    commands::AppInfo,
    error::CommandError,
    events::{self, JobsMessage},
    media::{self, Track},
};

const HEADER: &str = "\
/** Generated from Rust by src-tauri/src/typescript.rs, which says how. Do not edit. */
";

/// Every declaration reached so far, by name.
struct Declarations<'a> {
    config: &'a Config,
    found: BTreeMap<String, String>,
}

impl Declarations<'_> {
    fn add<T: TS + 'static + ?Sized>(&mut self) {
        self.visit::<T>();
    }
}

impl TypeVisitor for Declarations<'_> {
    fn visit<T: TS + 'static + ?Sized>(&mut self) {
        // Primitives and containers are not declared, but what they hold may be.
        if T::output_path().is_some() {
            let name = T::ident(self.config);
            if self.found.contains_key(&name) {
                return;
            }
            let docs = T::docs().unwrap_or_default();
            let declaration = format!("{docs}export {}\n", T::decl(self.config));
            self.found.insert(name, declaration);
        }
        T::visit_dependencies(self);
        T::visit_generics(self);
    }
}

fn bindings() -> String {
    // Every count in these types is far below 2^53.
    let config = Config::new().with_large_int("number");
    let mut declarations = Declarations {
        config: &config,
        found: BTreeMap::new(),
    };
    declarations.add::<Analysis>();
    declarations.add::<AnalysisOptions>();
    declarations.add::<AppInfo>();
    declarations.add::<CommandError>();
    declarations.add::<JobStatus>();
    declarations.add::<JobsMessage<()>>();
    declarations.add::<Progress>();
    declarations.add::<Track>();

    let mut file = HEADER.to_owned();
    let commands: Vec<_> = COMMANDS.iter().map(|name| format!("\"{name}\"")).collect();
    writeln!(file, "\n/** The commands `invoke` can call. */").unwrap();
    writeln!(file, "export type CommandName = {};", commands.join(" | ")).unwrap();
    writeln!(file, "\n/** The event that carries JobsMessage. */").unwrap();
    writeln!(file, "export const JOBS_EVENT = \"{}\";", events::JOBS).unwrap();
    writeln!(file, "\n/** The scheme of `<job id>/<track>` URLs. */").unwrap();
    writeln!(file, "export const MEDIA_SCHEME = \"{}\";", media::SCHEME).unwrap();
    for declaration in declarations.found.values() {
        file.push('\n');
        for line in declaration.lines() {
            writeln!(file, "{}", line.trim_end()).unwrap();
        }
    }
    file
}

#[test]
fn the_bindings_of_the_interface_are_up_to_date() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../web/src/bindings.ts");
    let bindings = bindings();
    if std::env::var_os("UPDATE_BINDINGS").is_some() {
        std::fs::write(&path, &bindings).unwrap();
    }
    let current = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        current == bindings,
        "web/src/bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p phonotrainer-desktop bindings"
    );
}
