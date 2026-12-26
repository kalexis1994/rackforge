//! Optional SMALL artwork and interfaces for earlier installed packages.
//! No sibling checkout is required for a normal Desktop build.
use std::{collections::BTreeSet, env, fmt::Write, fs, path::PathBuf};

fn lookup(name: &str, result: &str, entries: &str) -> String {
    if entries.is_empty() {
        return format!("fn {name}(_: &str) -> Option<{result}> {{ None }}\n");
    }
    format!("fn {name}(id: &str) -> Option<{result}> {{ match id {{\n{entries}_ => None, }} }}\n")
}

pub fn generate() {
    const VARIABLE: &str = "RACKFORGE_BUNDLED_PLUGIN_SYMBOLS";
    println!("cargo:rerun-if-env-changed={VARIABLE}");
    let mut symbols = String::new();
    let mut interfaces = String::new();
    let mut ids = BTreeSet::new();
    if let Some(packages) = env::var_os(VARIABLE) {
        for package in env::split_paths(&packages) {
            let root = package.canonicalize().expect("missing symbol package");
            let manifest = root.join("rackforge-plugin.toml");
            println!("cargo:rerun-if-changed={}", manifest.display());
            let document: toml::Table =
                toml::from_str(&fs::read_to_string(manifest).expect("missing plugin manifest"))
                    .expect("invalid plugin manifest");
            let id = document["id"].as_str().expect("missing plugin ID");
            assert!(ids.insert(id.to_owned()), "duplicate symbol package {id}");
            write!(symbols, "{id:?} => compile([").unwrap();
            let interface = root.join("metadata/small.json");
            let metadata = root.join("metadata");
            if metadata.is_dir() {
                println!("cargo:rerun-if-changed={}", metadata.display());
            }
            if interface.is_file() {
                writeln!(interfaces, "{id:?} => Some(include_str!({interface:?})),").unwrap();
            }
            let directory = root.join("branding");
            println!("cargo:rerun-if-changed={}", directory.display());
            for tier in ["small", "medium", "large"] {
                let path = directory.join(format!("symbol-{tier}.svg"));
                if path.is_file() {
                    write!(symbols, "Some(include_str!({path:?})),").unwrap();
                } else {
                    symbols.push_str("None,");
                }
            }
            symbols.push_str("]),\n");
        }
    }
    let mut source = lookup("bundled", "PlaySymbol", &symbols);
    source.push_str(&lookup("bundled_interface", "&'static str", &interfaces));
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("plugin_symbols.rs");
    fs::write(output, source).expect("writing bundled plugin symbols");
}
