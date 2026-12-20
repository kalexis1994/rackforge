//! The engine stores native parameter values on notes. Interpolate in control
//! travel so logarithmic cutoffs move at the same rate as their knobs.
use super::{PatternDefinition, PatternNoteSpec};
use rackforge_performance_api::{MAX_NOTE_LOCKS, ParameterLockSpec};
use rackforge_plugin_api::{ParameterDescriptor, ParameterKind, ParameterTaper};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Curve {
    Hold,
    Linear,
    #[default]
    Smooth,
}

impl Curve {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Hold => "HOLD",
            Self::Linear => "LINEAR",
            Self::Smooth => "SMOOTH",
        }
    }

    pub(super) fn next(self) -> Self {
        match self {
            Self::Hold => Self::Linear,
            Self::Linear => Self::Smooth,
            Self::Smooth => Self::Hold,
        }
    }

    pub(crate) fn sample(self, from: u16, to: u16, fraction: f64) -> u16 {
        let t = fraction.clamp(0.0, 1.0);
        let weight = match self {
            Self::Hold => {
                if t < 1.0 {
                    0.0
                } else {
                    1.0
                }
            }
            Self::Linear => t,
            Self::Smooth => t * t * (3.0 - 2.0 * t),
        };
        (f64::from(from) + (f64::from(to) - f64::from(from)) * weight).round() as u16
    }
}

#[derive(Clone)]
pub(super) struct Target {
    pub index: u32,
    pub name: String,
    min: f64,
    max: f64,
    increment: f64,
    log: bool,
    default: f64,
}

impl Target {
    pub fn from_parameter(p: &ParameterDescriptor) -> Option<Self> {
        if !p.flags.automatable || p.flags.read_only {
            return None;
        }
        let (min, max, increment, log, default) = match p.kind {
            ParameterKind::Float {
                minimum,
                maximum,
                step,
                taper,
                default,
                ..
            } => (
                minimum,
                maximum,
                step,
                taper == ParameterTaper::Logarithmic,
                default,
            ),
            ParameterKind::Integer {
                minimum,
                maximum,
                step,
                default,
                ..
            } => (
                minimum as f64,
                maximum as f64,
                step as f64,
                false,
                default as f64,
            ),
            _ => return None,
        };
        Some(Self {
            index: p.index,
            name: p.name.clone(),
            min,
            max,
            increment,
            log,
            default,
        })
    }

    fn position(&self, value: f64) -> u16 {
        let value = value.clamp(self.min, self.max);
        let fraction = if self.log {
            (value / self.min).ln() / (self.max / self.min).ln()
        } else {
            (value - self.min) / (self.max - self.min)
        };
        (fraction * 1000.0).round() as u16
    }

    fn native(&self, pos: u16) -> f64 {
        let t = f64::from(pos) / 1000.0;
        let raw = if self.log {
            self.min * (self.max / self.min).powf(t)
        } else {
            self.min + (self.max - self.min) * t
        };
        (self.min + ((raw - self.min) / self.increment).round() * self.increment)
            .clamp(self.min, self.max)
    }

    pub fn read(&self, note: &PatternNoteSpec) -> Option<u16> {
        note.locks
            .iter()
            .find(|lock| lock.parameter == self.index)
            .map(|lock| self.position(lock.value))
    }

    pub fn write(&self, note: &mut PatternNoteSpec, position: u16) -> Result<(), &'static str> {
        let value = self.native(position);
        if let Some(lock) = note
            .locks
            .iter_mut()
            .find(|lock| lock.parameter == self.index)
        {
            lock.value = value;
        } else if note.locks.len() < MAX_NOTE_LOCKS {
            note.locks.push(ParameterLockSpec {
                parameter: self.index,
                value,
            });
        } else {
            return Err("LOCK LIMIT");
        }
        Ok(())
    }

    // Respect coarse increments even when one percent is below half a step.
    pub fn adjust(&self, note: &mut PatternNoteSpec, delta: i16) {
        if let Some(lock) = note
            .locks
            .iter_mut()
            .find(|lock| lock.parameter == self.index)
        {
            let next = self
                .position(lock.value)
                .saturating_add_signed(10 * delta)
                .min(1000);
            let snapped = self.native(next);
            let adjacent = lock.value + self.increment * f64::from(delta);
            lock.value = if (snapped - lock.value).abs() < self.increment * 0.5 {
                adjacent.clamp(self.min, self.max)
            } else {
                snapped
            };
        }
    }

    pub fn anchors(&self, pattern: &PatternDefinition) -> Vec<(u32, u16)> {
        let mut points: Vec<_> = pattern
            .notes
            .iter()
            .filter_map(|note| Some((note.tick, self.read(note)?)))
            .collect();
        points.sort_by_key(|p| p.0);
        points.dedup_by_key(|p| p.0);
        points
    }

    pub fn value_at(&self, pattern: &PatternDefinition, curve: Curve, tick: u32) -> u16 {
        let points = self.anchors(pattern);
        let i = points.partition_point(|p| p.0 < tick);
        match (points.get(i.wrapping_sub(1)), points.get(i)) {
            (Some(&(a, left)), Some(&(b, right))) => {
                curve.sample(left, right, f64::from(tick - a) / f64::from(b - a))
            }
            (Some(&(_, value)), _) | (_, Some(&(_, value))) => value,
            _ => self.position(self.default),
        }
    }

    /// One event per onset, leaving existing points and simultaneous voices intact.
    pub fn fill(&self, pattern: &mut PatternDefinition, curve: Curve) -> Result<(), &'static str> {
        let points = self.anchors(pattern);
        if points.len() < 2 {
            return Err("NEED 2 POINTS");
        }
        let mut occupied = std::collections::BTreeSet::new();
        let mut writes = Vec::new();
        for (index, note) in pattern.notes.iter().enumerate() {
            let tick = note.tick;
            let i = points.partition_point(|p| p.0 < tick);
            if i == 0 || i == points.len() || points[i].0 == tick || !occupied.insert(tick) {
                continue;
            }
            if note.locks.len() >= MAX_NOTE_LOCKS {
                return Err("LOCK LIMIT");
            }
            let (a, left) = points[i - 1];
            let (b, right) = points[i];
            writes.push((
                index,
                curve.sample(left, right, f64::from(tick - a) / f64::from(b - a)),
            ));
        }
        if writes.is_empty() {
            return Err("NO GAPS");
        }
        for (index, value) in writes {
            self.write(&mut pattern.notes[index], value)?;
        }
        Ok(())
    }
}
