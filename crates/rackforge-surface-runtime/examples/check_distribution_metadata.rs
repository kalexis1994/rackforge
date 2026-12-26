//! Validate static package metadata with the same parsers as the host.
//! The distribution audit supplies JSON on stdin. No plugin code runs.
use rackforge_controller_api::small::ActionLayout;
use rackforge_plugin_api::{ParameterKind, ParameterSchema, PresetCatalog, abi};
use rackforge_surface_runtime::small::{PlaySymbol, PluginInterface};
use rackforge_surface_runtime::{Menu, PlayPlugin};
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
    #[serde(default)]
    layouts: Vec<ActionLayout>,
}

impl Package {
    fn validate_controls(&self, ui: &PluginInterface, layout: &ActionLayout) -> Result<(), String> {
        let mut menu = Menu::default();
        let id = self.id.as_str();
        menu.set_play_plugins(vec![PlayPlugin::new(id, id, id)], Some(id));
        menu.sync_active_plugin(id, id, id, vec![], None);
        let defaults = self.parameters.parameters.iter().filter_map(|p| {
            let value = match p.kind {
                ParameterKind::Float { default, .. } => default,
                ParameterKind::Integer { default, .. } => default as f64,
                ParameterKind::Enum { default, .. } => f64::from(default),
                ParameterKind::Boolean { default } => f64::from(default),
                ParameterKind::Meter { .. } | ParameterKind::Trigger => return None,
            };
            Some((p.index, value))
        });
        menu.sync_plugin_parameters(self.parameters.clone(), defaults);
        for (group, assignments, alternate, second) in [
            ("primary", &layout.plugins, false, false),
            ("alternate", &layout.alternate_plugins, true, false),
            ("second", &layout.second_bank, false, true),
        ] {
            let Some(actions) = assignments.get(id) else {
                continue;
            };
            let guide = menu.plugin_actions_for_bank(id, ui, layout, alternate, second);
            for (index, action) in actions.iter().enumerate() {
                if index >= 32
                    || guide
                        .as_ref()
                        .and_then(|g| g.edit(index as u8 + 1))
                        .is_none()
                {
                    return Err(format!(
                        "{group} slot {} cannot edit {action} at schema defaults",
                        index + 1
                    ));
                }
            }
        }
        Ok(())
    }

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
            let ui = PluginInterface::parse(source, &self.id, &symbol)?;
            for layout in &self.layouts {
                self.validate_controls(&ui, layout)?;
            }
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
    fn detects_unusable_momentary_control_even_when_ids_match() {
        let mut package: Package = serde_json::from_value(serde_json::json!({
            "id": "organ",
            "api": [abi::ABI_VERSION_MAJOR, abi::ABI_VERSION_MINOR],
            "parameters": {"schema_version": 2, "pages": [{"id":"rotor","name":"Rotor"}],
                "parameters": [{"index":0,"id":"fast","name":"Fast","page":"rotor",
                    "kind":{"type":"boolean","default":false}}]},
            "programs": {"schema_version": 1, "presets": [{"id": "init", "name": "Init"}]},
            "symbols": [null, null, null],
            "interface": r#"{"schema_version":2,"plugin_id":"organ","actions":[
                {"id":"fast-hold","label":"Fast","parameter":"fast","momentary":true}
            ]}"#,
            "layouts": [{"guide":"bank","controls":[{"input":"pad1","label":"Pad 1"}],
                "plugins":{"organ":["fast-hold"]}}]
        }))
        .unwrap();
        assert!(
            package
                .validate()
                .unwrap_err()
                .contains("cannot edit fast-hold")
        );
        package.layouts[0].controls[0].reports_hold = true;
        package.validate().unwrap();
    }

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
