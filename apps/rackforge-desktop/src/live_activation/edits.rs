//! Coordinate disk, session and stage for edits to a sounding graph.
use super::*;
use rackforge_core::rack_graph::compile_instrument_definition;
use rackforge_performance_api::{LibraryRevision, PerformanceEdit};

fn sounding_rack(
    library: &PerformanceLibrary,
    session: &SessionState,
) -> Result<Option<RackDefinition>> {
    if session.active_mode != SurfaceMode::Live {
        return Ok(None);
    }
    Ok(session
        .live
        .active
        .as_ref()
        .map(|location| library.resolve_playable(location))
        .transpose()?)
}

fn unchanged(
    old: &PerformanceLibrary,
    new: &PerformanceLibrary,
    before: &Option<RackDefinition>,
    after: &Option<RackDefinition>,
) -> bool {
    if before != after {
        return false;
    }
    let Some(rack) = before else { return true };
    // A song part can keep the same root and reference a modified child rack.
    old.racks == new.racks
        || compile_instrument_definition(old, rack) == compile_instrument_definition(new, rack)
}

impl DesktopApp {
    pub(crate) fn commit_performance(
        &mut self,
        expected: &LibraryRevision,
        edits: impl IntoIterator<Item = PerformanceEdit>,
    ) -> Result<()> {
        let _change = rackforge_core::persistence::changes::writing(&self.options.data_root);
        let mut repository = self.performance_repository.clone();
        let mut session = self.session.write().expect("session lock poisoned");
        let before = sounding_rack(repository.library(), &session)?;
        let applied = Cell::new(false);
        let confirmed = &applied;
        let host = &*self;
        let result = repository.commit_staged_edits(
            expected,
            edits,
            &mut session,
            &self.session_checkpoint,
            |library, next| {
                let after = sounding_rack(library, next)?;
                if unchanged(
                    host.performance_repository.library(),
                    library,
                    &before,
                    &after,
                ) {
                    return Ok(None);
                }
                let replacement = after
                    .map(|rack| {
                        host.prepare_with_links(library, &rack, &next.parameter_links)
                            .map(|prepared| (rack, prepared))
                    })
                    .transpose()
                    .map_err(anyhow::Error::msg)?;
                Ok(Some(move || {
                    match replacement {
                        Some((rack, prepared)) => {
                            host.publish_live_rack(&rack, prepared, PartActivation::default())
                        }
                        None => host.release_stage(),
                    }
                    .map_err(anyhow::Error::msg)?;
                    confirmed.set(true);
                    Ok(())
                }))
            },
        );
        if let Err(error) = result {
            // The remaining fallible step after audio confirmation is the
            // journal rename. Rebuild the original graph if that step fails.
            if applied.get() {
                let restore = match before {
                    Some(rack) => self
                        .prepare_with_links(
                            self.performance_repository.library(),
                            &rack,
                            &session.parameter_links,
                        )
                        .and_then(|prepared| {
                            self.publish_live_rack(&rack, prepared, PartActivation::default())
                        }),
                    None => self.release_stage(),
                };
                drop(session);
                self.previewed_rack_name = None;
                if let Err(reason) = restore {
                    self.status = format!("Live recovery failed. Restart RackForge. {reason}");
                    anyhow::bail!("{error:#}. {}", self.status);
                }
            }
            return Err(error);
        }
        self.performance_repository = repository;
        if applied.get() {
            self.previewed_rack_name = None;
        }
        self.publish_performance_revision();
        Ok(())
    }
}
