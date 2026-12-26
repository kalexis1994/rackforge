//! Navigation declarations can only reference existing host destinations.
use super::{PlaySymbol, illustrations::Catalog, valid};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// Compare a declared enum value, independently of its display name or order.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChoiceCondition {
    pub parameter: String,
    pub value: u32,
}

#[derive(Deserialize)]
#[serde(tag = "layout", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum HomeSpec {
    Dashboard {
        components: Vec<Component>,
    },
    Instrument {
        sections: Vec<crate::small::instrument_panel::Section>,
    },
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct IllustrationRow {
    pub parameter: String,
    pub enabled_by: Option<String>,
}

pub(crate) fn valid_rows(rows: &[IllustrationRow]) -> bool {
    let mut seen = BTreeSet::new();
    (2..=4).contains(&rows.len())
        && rows.iter().all(|row| {
            valid(&row.parameter)
                && seen.insert(&row.parameter)
                && row.enabled_by.as_deref().is_none_or(valid)
        })
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Component {
    Program {
        illustration_parameter: Option<String>,
        #[serde(default)]
        illustration_rows: Vec<IllustrationRow>,
    },
    Drawbars {
        page: String,
        bank: String,
    },
    SwitchBank {
        page: String,
        label: String,
    },
    Indicator {
        parameter: String,
        label: String,
    },
    Knob {
        parameter: String,
        label: String,
        when: Option<ChoiceCondition>,
    },
}

pub(super) fn components(home: Option<HomeSpec>) -> Result<Vec<Component>, String> {
    let Some(HomeSpec::Dashboard { components }) = home else {
        return Ok(Vec::new());
    };
    let max_indicators = if matches!(components.first(), Some(Component::Drawbars { .. })) {
        3
    } else {
        2
    };
    let mut indicators = BTreeSet::new();
    let mut banks = BTreeSet::new();
    let mut knobs = BTreeSet::new();
    let mut selector = None;
    let mut shared = 0;
    let mut variants = BTreeMap::new();
    for (i, component) in components.iter().enumerate() {
        let supported = match component {
            Component::Program {
                illustration_parameter,
                illustration_rows,
            } => {
                i == 0
                    && if illustration_rows.is_empty() {
                        illustration_parameter.as_deref().is_none_or(valid)
                    } else {
                        illustration_parameter.is_none() && valid_rows(illustration_rows)
                    }
            }
            Component::Drawbars { page, bank } => i == 0 && valid(page) && valid(bank),
            Component::SwitchBank { page, label } => {
                matches!(components.first(), Some(Component::Program { .. }))
                    && valid(page)
                    && valid(label)
                    && banks.insert(page)
            }
            Component::Indicator { parameter, label } => {
                valid(parameter) && valid(label) && indicators.insert(parameter)
            }
            Component::Knob {
                parameter,
                label,
                when,
            } => {
                if let Some(condition) = when {
                    if !valid(&condition.parameter)
                        || *selector.get_or_insert(&condition.parameter) != &condition.parameter
                    {
                        return Err("Knobs must share a valid panel selector".into());
                    }
                    *variants.entry(condition.value).or_insert(0) += 1;
                } else {
                    shared += 1;
                }
                matches!(components.first(), Some(Component::Program { illustration_parameter: None, illustration_rows }) if illustration_rows.is_empty())
                    && valid(parameter)
                    && valid(label)
                    && knobs.insert(parameter)
            }
        };
        if !supported
            || indicators.len() + banks.len() > max_indicators
            || knobs.len() > 32
            || (!knobs.is_empty() && (!indicators.is_empty() || !banks.is_empty()))
        {
            return Err("Invalid SMALL dashboard component".into());
        }
    }
    if shared + variants.values().max().copied().unwrap_or(0) > 3 {
        return Err("Too many simultaneous SMALL knobs".into());
    }
    if components.is_empty() {
        return Err("Empty SMALL dashboard".into());
    }
    Ok(components)
}

#[derive(Deserialize)]
#[serde(tag = "layout", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum MenuSpec {
    Carousel { items: Vec<ItemSpec> },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ItemSpec {
    target: String,
    when: Option<ChoiceCondition>,
    label: Option<String>,
    parameter: Option<String>,
    illustration: Option<String>,
}

#[derive(Debug)]
pub(crate) struct MenuItem {
    pub target: String,
    pub when: Option<ChoiceCondition>,
    pub label: Option<String>,
    pub parameter: Option<String>,
    pub illustration: Option<PlaySymbol>,
}

pub(super) fn items(
    spec: Option<MenuSpec>,
    artwork: &mut Catalog,
) -> Result<Vec<MenuItem>, String> {
    let Some(MenuSpec::Carousel { items }) = spec else {
        return Ok(Vec::new());
    };
    if items.len() > 32 {
        return Err("Too many SMALL menu entries".into());
    }
    let mut seen = BTreeSet::new();
    let mut compiled = Vec::new();
    for item in items {
        let destination = match item.target.as_str() {
            "programs" | "presets" | "controls" => item.parameter.is_none() && item.when.is_none(),
            target => {
                target.strip_prefix("page:").is_some_and(valid)
                    && item
                        .when
                        .as_ref()
                        .is_none_or(|condition| valid(&condition.parameter))
                    && item.parameter.as_deref().is_none_or(valid)
            }
        };
        if !destination
            || item.label.as_deref().is_some_and(|label| !valid(label))
            || !seen.insert((item.target.clone(), item.parameter.clone()))
        {
            return Err("Invalid or duplicate SMALL menu destination".into());
        }
        compiled.push(MenuItem {
            target: item.target,
            when: item.when,
            label: item.label,
            parameter: item.parameter,
            illustration: item
                .illustration
                .as_deref()
                .map(|source| artwork.resolve(source))
                .transpose()?,
        });
    }
    Ok(compiled)
}
