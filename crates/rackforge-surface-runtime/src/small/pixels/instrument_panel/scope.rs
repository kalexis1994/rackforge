//! Shape previews use the actual display resolution, even on scaled grids.
use super::{Area, Canvas, Diagram, Panel, Role};
use std::f64::consts::TAU;

/// Normalized cycles illustrate the active shapes, not a sampled audio signal.
fn mixed_wave(t: f64, rate: f64, saw: f64, pulse: f64, width: f64, triangle: f64) -> f64 {
    let phase = (t * (1. + 2. * rate)).fract();
    let ramp = 2. * phase - 1.;
    let square = if phase < width { 1. } else { -1. };
    let mix = saw * ramp + pulse * square + triangle * (1. - 2. * ramp.abs());
    0.5 + 0.44 * mix / (saw + pulse + triangle).max(1.)
}

fn trace(panel: &Panel, t: f64, channel: usize) -> f64 {
    let level = |i: usize| panel.levels[i].at(1000) as f64 / 1000.;
    match panel.diagram {
        // A depth guide over two cycles, independent of the oscillator clock.
        Diagram::Tremolo => 0.5 + 0.43 * level(0) * (2. * TAU * t).sin(),
        Diagram::StereoPulse => {
            let amount = level(0) * level(2);
            let phase = TAU * t * (1. + level(1) * 4.);
            let side = if channel == 0 { 1. } else { -1. };
            0.5 + side * (0.24 + 0.2 * amount * phase.sin())
        }
        Diagram::GrandPiano
        | Diagram::PianoAction
        | Diagram::PianoStrings
        | Diagram::Dampers
        | Diagram::Microphones
        | Diagram::AcousticRoom
        | Diagram::KeyAttack
        | Diagram::MechanicalNoise
        | Diagram::TinePiano
        | Diagram::Hammer
        | Diagram::Tonebar
        | Diagram::Pickup
        | Diagram::ReedPiano
        | Diagram::Crossfade
        | Diagram::OscillatorMixer
        | Diagram::WaveSelector
        | Diagram::Fm
        | Diagram::Illustrated
        | Diagram::Bellows
        | Diagram::Analog
        | Diagram::Drawbars
        | Diagram::Rockers
        | Diagram::Scanner
        | Diagram::Rotor
        | Diagram::Dials => unreachable!("console panels have no trace"),
        Diagram::WaveBank | Diagram::WaveLfo => {
            let (pulse, width, triangle) = if panel.diagram == Diagram::WaveLfo {
                (level(3), 0.5, level(2))
            } else {
                (
                    level(2),
                    level(3),
                    panel.levels.get(4).map_or(0., |p| p.at(1) as f64),
                )
            };
            mixed_wave(t, level(0), level(1), pulse, width, triangle)
        }
        Diagram::Oscillator => {
            let phase = (t * 2.).fract();
            let pulse = if phase < 0.5 - 0.44 * level(0) {
                1.
            } else {
                -1.
            };
            let saw = 2. * phase - 1.;
            0.5 + 0.44 * (pulse * level(1) + saw * level(2)) / (level(1) + level(2)).max(1.)
        }
        Diagram::Ads | Diagram::Adsr => {
            let a = 0.06 + level(0) * 0.25;
            let d = a + 0.05 + level(1) * 0.22;
            let s = level(2);
            // ADS contours use the decay time for the optional release tail.
            let r = if panel.diagram == Diagram::Ads {
                if panel.levels.get(3).is_some_and(|p| p.at(1) == 0) {
                    0.98
                } else {
                    1.0 - (d - a)
                }
            } else {
                0.94 - level(3) * 0.25
            };
            if t < a {
                t / a
            } else if t < d {
                s + (1. - s) * ((d - t) / (d - a)).powi(2)
            } else if t < r {
                s
            } else {
                s * ((1. - t) / (1. - r)).powi(2)
            }
        }
        Diagram::LowPass => {
            let delta = t - (0.08 + 0.79 * level(0));
            0.58 / (1. + (delta * 26.).exp())
                + 0.49 * level(1) * (-((delta + 0.045) * 15.).powi(2)).exp()
        }
        Diagram::Modulation => {
            let amplitude = (3. * (t - 0.55 * level(1))).clamp(0., 1.);
            0.5 + 0.44 * amplitude * (t * TAU * (1. + level(0) * 5.)).sin()
        }
        Diagram::Stereo => {
            let spread = level(0) * channel as f64;
            0.5 + 0.4 * (t * TAU * 1.6 + spread * 1.8).sin()
        }
    }
}

impl Canvas {
    pub(super) fn panel_scope(&mut self, area: Area, panel: &Panel, accent: Role) {
        self.ink = Role::Face;
        self.fill(area.x, area.y, area.width, area.height);
        let scale = self.grid.scale;
        let stride = self.viewport.width();
        let start = (area.y + 2) * scale * stride + (area.x + 2) * scale;
        let width = (area.width - 4) * scale;
        let height = (area.height - 4) * scale;
        for col in 0..=8 {
            for row in 0..=4 {
                self.roles[start + row * (height - 1) / 4 * stride + col * (width - 1) / 8] =
                    Role::Rule;
            }
        }
        let stereo = panel.diagram == Diagram::StereoPulse
            || (panel.diagram == Diagram::Stereo && panel.levels[0].at(2) > 0);
        for channel in 0..=usize::from(stereo) {
            let mut previous = None;
            for x in 0..width {
                let t = x as f64 / (width - 1) as f64;
                let y = ((1. - trace(panel, t, channel).clamp(0., 1.)) * (height - scale) as f64)
                    .round() as usize;
                let last = previous.unwrap_or(y);
                if matches!(
                    panel.diagram,
                    Diagram::LowPass | Diagram::Ads | Diagram::Adsr
                ) {
                    for row in y..height {
                        self.roles[start + row * stride + x] = Role::Track;
                    }
                }
                for row in last.min(y)..last.max(y) + scale {
                    self.roles[start + row * stride + x] =
                        if channel == 0 { accent } else { Role::Brand };
                }
                previous = Some(y);
            }
        }
    }
}
