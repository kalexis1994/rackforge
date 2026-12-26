//! Prepare off-thread and return displaced patterns to the caller.
use super::*;

#[derive(Default)]
pub struct PartActivation {
    changes: Vec<LaneChange>,
    applied: bool,
}

struct LaneChange {
    index: usize,
    variation: Option<Arc<CompiledPattern>>,
    launch: Option<PendingLaunch>,
    name: Option<String>,
}

impl PartActivation {
    pub fn prepare(part: &SongPart, patterns: &[PatternDefinition]) -> (Self, Vec<String>) {
        let mut plan = Self::default();
        let mut warnings = Vec::new();
        for binding in &part.patterns {
            let index = usize::from(binding.lane);
            if index >= MAX_SEQUENCER_LANES
                || plan.changes.iter().any(|change| change.index == index)
            {
                warnings.push(format!("Invalid or duplicate lane {index}"));
                continue;
            }
            let Some(source) = patterns
                .iter()
                .find(|pattern| pattern.id == binding.pattern_id)
            else {
                warnings.push(format!(
                    "Lane {index} is missing {}",
                    binding.pattern_id.as_str()
                ));
                continue;
            };
            match CompiledPattern::compile(source) {
                Ok(pattern) => {
                    let pattern = Arc::new(pattern);
                    plan.changes.push(LaneChange {
                        index,
                        variation: Some(pattern.clone()),
                        launch: Some(PendingLaunch {
                            pattern,
                            at_beat: 0.,
                        }),
                        name: Some(source.name.clone()),
                    });
                }
                Err(error) => {
                    warnings.push(format!("Lane {index} rejected {} ({error:?})", source.name))
                }
            }
        }
        (plan, warnings)
    }

    pub fn arm(&mut self, engine: &mut SequencerEngine) {
        if self.applied {
            return;
        }
        let boundary = engine.boundary(SequencerQuantize::NextBar);
        for change in &mut self.changes {
            let lane = &mut engine.lanes[change.index];
            let slot = lane.active_slot();
            if let Some(launch) = &mut change.launch {
                launch.at_beat = boundary;
            }
            std::mem::swap(&mut lane.slots[slot], &mut change.variation);
            std::mem::swap(&mut lane.pending, &mut change.launch);
            std::mem::swap(&mut engine.slot_names[change.index][slot], &mut change.name);
            lane.stop_at = None;
        }
        self.applied = true;
    }
}
