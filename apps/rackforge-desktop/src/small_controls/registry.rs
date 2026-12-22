//! Retain bindings only for the active connection of each package.
use super::SurfaceProfile;
use rackforge_midi_api::ParameterLink;
use std::{collections::BTreeMap, sync::Arc};

#[derive(Default)]
pub(crate) struct ActiveSurfaces {
    by_driver: BTreeMap<String, Arc<SurfaceProfile>>,
}

impl ActiveSurfaces {
    pub fn profiles(&self) -> impl Iterator<Item = &SurfaceProfile> {
        self.by_driver.values().map(Arc::as_ref)
    }

    pub fn attach(&mut self, profile: &Arc<SurfaceProfile>) -> anyhow::Result<bool> {
        let id = &profile.package.driver_id;
        if self
            .by_driver
            .get(id)
            .is_some_and(|old| Arc::ptr_eq(old, profile))
        {
            return Ok(false);
        }
        anyhow::ensure!(
            !self
                .profiles()
                .any(|p| p.package.driver_id != *id && p.key == profile.key),
            "Conflicting SMALL source {}",
            profile.source.id
        );
        self.by_driver.insert(id.clone(), Arc::clone(profile));
        Ok(true)
    }

    pub fn detach(&mut self, profile: &Arc<SurfaceProfile>) -> bool {
        let id = &profile.package.driver_id;
        if self
            .by_driver
            .get(id)
            .is_some_and(|active| Arc::ptr_eq(active, profile))
        {
            self.by_driver.remove(id);
            return true;
        }
        false
    }

    pub fn adapt_saved(&self, link: &ParameterLink) -> ParameterLink {
        match self
            .profiles()
            .find(|p| p.source.id == link.source.source_id)
        {
            Some(profile) => profile.adapt(link.clone(), true),
            None => link.clone(),
        }
    }
}
