//! Recording controls shown as a stereo pair or a room in perspective.
use super::{Area, Canvas, Diagram, Panel, Role};

impl Canvas {
    pub(super) fn piano_studio(&mut self, area: Area, panel: &Panel) {
        let level = |i: usize| panel.levels[i].at(1000) as f32 / 1000.;
        let mut line = |a, b, w, ink| self.mechanical_stroke(area, a, b, w, ink);
        if panel.diagram == Diagram::Microphones {
            let distance = 10. + level(0) * 10.;
            let spacing = 6. + level(1) * 11.;
            let tilt = 1. + level(2) * 4.;
            line((12., 3.), (36., 3.), 2., Role::Value);
            for side in [-1., 1.] {
                let x = 24. + spacing * side;
                line((x, distance + 3.), (x, 28.), 1.5, Role::Secondary);
                line((x - 3., 28.), (x + 3., 28.), 1.5, Role::Secondary);
                line(
                    (x - tilt * side, distance),
                    (x, distance + 5.),
                    4.5,
                    Role::Brand,
                );
                line(
                    (x - tilt * side, distance),
                    (x - tilt * side, distance),
                    3.,
                    Role::Label,
                );
            }
            for i in 0..=panel.levels[3].at(4) {
                let y = 27. - 3. * i as f32;
                line((23., y), (25., y), 1.2, Role::Meter);
            }
        } else {
            let inset = 7. + 10. * level(0);
            let top = 4. + inset * 0.35;
            let weight = 1. + level(1) * 1.5;
            for side in [-1., 1.] {
                let x = 24. + side * (21. - inset);
                let edge = 24. + side * 21.;
                line((edge, 3.), (x, top), weight, Role::Secondary);
                line((edge, 29.), (x, 32. - top), weight, Role::Secondary);
                line((x, top), (x, 32. - top), weight, Role::Label);
            }
            for y in [top, 32. - top] {
                line((3. + inset, y), (45. - inset, y), weight, Role::Label);
            }
            for i in 0..=panel.levels[2].at(3) {
                let y = 16. + i as f32 * 3.5;
                let half = 2. + i as f32 * 2.;
                line((24. - half, y), (24. + half, y), 1.6, Role::Meter);
            }
        }
    }
}
