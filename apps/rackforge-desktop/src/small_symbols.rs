//! Resolve drawings once during catalog construction, outside the audio and display loops.
use rackforge_surface_runtime::small::{MAX_INTERFACE_BYTES, PlaySymbol, PluginInterface};
use std::{
    fs,
    io::{self, Read},
    path::Path,
};

include!(concat!(env!("OUT_DIR"), "/plugin_symbols.rs"));

pub(super) fn load(package: &Path, id: &str) -> PlaySymbol {
    package_symbol(package)
        .or_else(|| bundled(id))
        .unwrap_or_default()
}

/// An installed interface always wins. Only a missing file may use a bundled
/// copy, so corrupt or unsupported packages still get the host's controls.
pub(super) fn load_interface(
    package: &Path,
    id: &str,
    symbol: &PlaySymbol,
) -> Option<PluginInterface> {
    let root = package.canonicalize().ok()?;
    let file = root.join("metadata/small.json");
    let source = match fs::symlink_metadata(&file) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => bundled_interface(id)?.to_owned(),
        Err(_) => return None,
        Ok(_) => read_asset(&root, &file, MAX_INTERFACE_BYTES)?,
    };
    match PluginInterface::parse(&source, id, symbol) {
        Ok(interface) => Some(interface),
        Err(reason) => {
            eprintln!("Ignoring SMALL interface for {id}: {reason}");
            None
        }
    }
}

fn package_symbol(package: &Path) -> Option<PlaySymbol> {
    let root = package.canonicalize().ok()?;
    let drawings = ["small", "medium", "large"].map(|tier| read_drawing(&root, tier));
    compile(drawings.each_ref().map(|text| text.as_deref()))
}

fn read_drawing(root: &Path, tier: &str) -> Option<String> {
    read_asset(
        root,
        &root.join("branding").join(format!("symbol-{tier}.svg")),
        64 * 1024,
    )
}

fn read_asset(root: &Path, file: &Path, limit: usize) -> Option<String> {
    let path = file.canonicalize().ok()?;
    if !path.starts_with(root) || !path.is_file() {
        return None;
    }
    let mut source = String::new();
    fs::File::open(path)
        .ok()?
        .take(limit as u64 + 1)
        .read_to_string(&mut source)
        .ok()?;
    (source.len() <= limit).then_some(source)
}

fn compile([small, medium, large]: [Option<&str>; 3]) -> Option<PlaySymbol> {
    if small.is_none() && medium.is_none() && large.is_none() {
        return None;
    }
    PlaySymbol::from_svg(small, medium, large).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_interface_is_optional_and_scoped_to_the_declared_plugin() {
        let dir = tempfile::tempdir().unwrap();
        let package = dir.path();
        let symbol = PlaySymbol::default();
        let load = |id: &str| load_interface(package, id, &symbol);
        assert!(load("piano").is_none());
        fs::create_dir(package.join("metadata")).unwrap();
        let file = package.join("metadata/small.json");
        fs::write(&file, r#"{"schema_version":1,"plugin_id":"piano","pages":[{"page":"tone","title":"Sound","layout":"portrait"}]}"#).unwrap();
        assert!(load("piano").is_some());
        assert!(load("other").is_none());
        fs::write(&file, " ".repeat(MAX_INTERFACE_BYTES + 1)).unwrap();
        assert!(load("piano").is_none());
        fs::write(&file, "{").unwrap();
        assert!(load("piano").is_none());
    }

    const ART: &str = r#"<svg viewBox="0 0 16 16"><path d="M2 2H14L8 14Z"/></svg>"#;

    #[test]
    fn symbol_is_optional_and_a_single_variant_is_enough() {
        let package = tempfile::tempdir().unwrap();
        let root = package.path();
        let id = "org.example.instrument";
        assert_eq!(load(root, id), PlaySymbol::default());
        fs::create_dir(root.join("branding")).unwrap();
        let file = root.join("branding/symbol-medium.svg");
        fs::write(&file, ART).unwrap();
        assert_ne!(load(root, id), PlaySymbol::default());
        fs::write(&file, "<svg><image href='outside'/></svg>").unwrap();
        assert_eq!(load(root, id), PlaySymbol::default());
        fs::write(&file, format!("{ART}{}", " ".repeat(65536))).unwrap();
        assert_eq!(load(root, id), PlaySymbol::default());
    }

    #[cfg(unix)]
    #[test]
    fn artwork_cannot_follow_links_outside_the_package() {
        let folder = tempfile::tempdir().unwrap();
        let package = folder.path().join("package");
        fs::create_dir_all(package.join("branding")).unwrap();
        let outside = folder.path().join("outside.svg");
        fs::write(&outside, ART).unwrap();
        std::os::unix::fs::symlink(outside, package.join("branding/symbol-large.svg")).unwrap();
        assert!(package_symbol(&package).is_none());
    }
}
