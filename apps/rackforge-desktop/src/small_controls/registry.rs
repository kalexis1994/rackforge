//! Retain bindings only for the active connection of each package.
use super::SurfaceProfile;
use rackforge_midi_api::ParameterLink;
use std::{collections::BTreeMap, sync::Arc};

#[derive(Default)]
pub(crate) struct ActiveSurfaces {
    by_driver: BTreeMap<String, Connection>,
    pub(super) holds: super::actions::HeldActions,
}

struct Connection {
    profile: Arc<SurfaceProfile>,
    alternate: bool,
}

impl ActiveSurfaces {
    pub fn profiles(&self) -> impl Iterator<Item = &SurfaceProfile> {
        self.by_driver
            .values()
            .map(|connection| connection.profile.as_ref())
    }

    pub fn set_alternate_layer(&mut self, profile: &Arc<SurfaceProfile>, alternate: bool) {
        if let Some(connection) = self.by_driver.get_mut(&profile.package.driver_id)
            && Arc::ptr_eq(&connection.profile, profile)
        {
            connection.alternate = alternate;
        }
    }

    pub fn alternate_layer(&self, profile: &Arc<SurfaceProfile>) -> bool {
        self.by_driver
            .get(&profile.package.driver_id)
            .is_some_and(|connection| {
                Arc::ptr_eq(&connection.profile, profile) && connection.alternate
            })
    }

    pub fn attach(&mut self, profile: &Arc<SurfaceProfile>) -> anyhow::Result<bool> {
        let id = &profile.package.driver_id;
        if self
            .by_driver
            .get(id)
            .is_some_and(|old| Arc::ptr_eq(&old.profile, profile))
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
        self.by_driver.insert(
            id.clone(),
            Connection {
                profile: Arc::clone(profile),
                alternate: false,
            },
        );
        Ok(true)
    }

    pub fn detach(&mut self, profile: &Arc<SurfaceProfile>) -> bool {
        let id = &profile.package.driver_id;
        if self
            .by_driver
            .get(id)
            .is_some_and(|active| Arc::ptr_eq(&active.profile, profile))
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
