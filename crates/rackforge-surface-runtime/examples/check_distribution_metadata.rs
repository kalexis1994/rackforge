//! Validate static package metadata with the same parsers as the host.
//! The distribution audit supplies JSON on stdin. No plugin code runs.
use rackforge_plugin_api::{ParameterSchema, PresetCatalog, abi};
use rackforge_surface_runtime::small::{PlaySymbol, PluginInterface};
use serde::Deserialize;
use std::io;

#[derive(Deserialize)]
struct Package {
    id: String,
    api: [u16; 2],
    parameters: ParameterSchema,
    programs: PresetCatalog,
    symbols: [Option<String>; 3],
    interface: Option<String>,
}

impl Package {
    fn validate(&self) -> Result<(), String> {
        let [major, minor] = self.api;
        if !abi::is_compatible(abi::pack_version(major, minor)) {
            return Err(format!("unsupported API {major}.{minor}"));
        }
        self.parameters.validate().map_err(|e| e.to_string())?;
        self.programs.validate().map_err(|e| e.to_string())?;
        let symbol = if self.symbols.iter().all(Option::is_none) {
            PlaySymbol::default()
        } else {
            let [small, medium, large] = self.symbols.each_ref().map(|s| s.as_deref());
            PlaySymbol::from_svg(small, medium, large).map_err(|e| format!("{e:?}"))?
        };
        if let Some(source) = &self.interface {
            PluginInterface::parse(source, &self.id, &symbol)?;
        }
        Ok(())
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let packages: Vec<Package> = serde_json::from_reader(io::stdin().lock())?;
    let mut errors = Vec::new();
    for package in packages {
        if let Err(reason) = package.validate() {
            errors.push(format!("{}: {reason}", package.id));
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("\n").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_newer_api_and_cross_plugin_interface() {
        let mut package: Package = serde_json::from_value(serde_json::json!({
            "id": "piano",
            "api": [abi::ABI_VERSION_MAJOR, abi::ABI_VERSION_MINOR + 1],
            "parameters": {"schema_version": 2},
            "programs": {"schema_version": 1, "presets": [{"id": "init", "name": "Init"}]},
            "symbols": [null, null, null]
        }))
        .unwrap();
        assert!(package.validate().unwrap_err().contains("unsupported API"));
        package.api[1] = abi::ABI_VERSION_MINOR;
        package.validate().unwrap();
        package.interface = Some(
            r#"{"schema_version":1,"plugin_id":"other","pages":[{"page":"tone","title":"Tone","layout":"portrait"}]}"#
                .into(),
        );
        assert!(package.validate().is_err());
    }
}
