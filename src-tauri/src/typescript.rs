//! The types the interface shares with this side: `web/src/bindings.ts`.
//!
//! `cargo test -p phonotrainer-desktop` fails when that file is stale. To write it again:
//!
//! ```bash
//! UPDATE_BINDINGS=1 cargo test -p phonotrainer-desktop bindings
//! ```

use std::{collections::BTreeMap, fmt::Write, path::Path};

use pt_app::{
    corpus::{CorpusAnalyses, CorpusReduction, OccurrenceQuery, Occurrences, WordVariants},
    practice::{NativeContour, TakeComparison},
    review::{Review, ReviewRequest, ReviewSample},
};
use pt_domain::Analysis;
use ts_rs::{Config, TS, TypeVisitor};

use crate::{
    command_names::COMMANDS,
    commands::{
        AppInfo, MediaChoice,
        study::{self, CorpusSummary, TakeRequest},
    },
    components::ComponentView,
    error::CommandError,
    events::{self, DropMessage, JobsMessage},
    library_info::LibraryInfo,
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
    declarations.add::<AppInfo>();
    declarations.add::<CommandError>();
    declarations.add::<ComponentView>();
    declarations.add::<CorpusAnalyses>();
    declarations.add::<CorpusReduction>();
    declarations.add::<CorpusSummary>();
    declarations.add::<DropMessage>();
    declarations.add::<JobsMessage>();
    declarations.add::<LibraryInfo>();
    declarations.add::<MediaChoice>();
    declarations.add::<NativeContour>();
    declarations.add::<OccurrenceQuery>();
    declarations.add::<Occurrences>();
    declarations.add::<Review>();
    declarations.add::<ReviewRequest>();
    declarations.add::<ReviewSample>();
    declarations.add::<TakeComparison>();
    declarations.add::<TakeRequest>();
    declarations.add::<Track>();
    declarations.add::<WordVariants>();

    let mut file = HEADER.to_owned();
    let commands: Vec<_> = COMMANDS.iter().map(|name| format!("\"{name}\"")).collect();
    writeln!(file, "\n/** The commands `invoke` can call. */").unwrap();
    writeln!(file, "export type CommandName = {};", commands.join(" | ")).unwrap();
    for (name, event, carries) in [
        ("JOBS", events::JOBS, "JobsMessage"),
        ("COMPONENTS", events::COMPONENTS, "Component[]"),
        ("LIBRARY", events::LIBRARY, "LibraryInfo"),
        ("DROP", events::DROP, "DropMessage"),
    ] {
        writeln!(file, "\n/** The event that carries {carries}. */").unwrap();
        writeln!(file, "export const {name}_EVENT = \"{event}\";").unwrap();
    }
    writeln!(file, "\n/** The scheme of `<job id>/<track>` URLs. */").unwrap();
    writeln!(file, "export const MEDIA_SCHEME = \"{}\";", media::SCHEME).unwrap();
    writeln!(
        file,
        "\n/** The header with the TakeRequest of `compare_take`. */"
    )
    .unwrap();
    writeln!(
        file,
        "export const TAKE_HEADER = \"{}\";",
        study::TAKE_HEADER
    )
    .unwrap();
    for declaration in declarations.found.values() {
        file.push('\n');
        for line in declaration.lines() {
            writeln!(file, "{}", line.trim_end()).unwrap();
        }
    }
    file
}

fn check(file: &str, expected: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../web/src")
        .join(file);
    if std::env::var_os("UPDATE_BINDINGS").is_some() {
        std::fs::write(&path, expected).unwrap();
    }
    let current = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        current == expected,
        "web/src/{file} is stale: run UPDATE_BINDINGS=1 cargo test -p phonotrainer-desktop bindings"
    );
}

#[test]
fn the_bindings_of_the_interface_are_up_to_date() {
    check("bindings.ts", &bindings());
}

/// The tests of the interface run on the real vocabulary, which is mostly text and has no type
/// of its own in the bindings.
#[test]
fn the_bindings_include_the_reference_the_tests_of_the_interface_use() {
    let mut json = serde_json::to_string_pretty(&pt_app::reference::reference()).unwrap();
    json.push('\n');
    check("test/reference.full.json", &json);
}
