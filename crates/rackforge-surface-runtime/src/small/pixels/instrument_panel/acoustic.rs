//! Normalized side views of an acoustic piano and its recording space.
use super::{Area, Canvas, Diagram, Panel, Role};
mod studio;

pub(super) fn accent(view: Diagram) -> Role {
    match view {
        Diagram::PianoAction | Diagram::KeyAttack => Role::Edit,
        Diagram::Microphones | Diagram::Dampers => Role::Brand,
        Diagram::AcousticRoom => Role::Meter,
        Diagram::MechanicalNoise => Role::Cancel,
        _ => Role::Value,
    }
}

impl Canvas {
    pub(super) fn acoustic_panel(&mut self, area: Area, panel: &Panel, selected: usize) {
        let level = |i: usize| panel.levels[i].at(1000) as f32 / 1000.;
        let mut line = |a, b, w, color| self.mechanical_stroke(area, a, b, w, color);
        match panel.diagram {
            Diagram::GrandPiano => self.grand_profile(area, level(0)),
            Diagram::PianoAction => {
                let upright = level(0) > 0.5;
                let mut stroke = |(x, y), (u, v), w, ink| {
                    if upright {
                        line((42. - y, 2. + x * 0.63), (42. - v, 2. + u * 0.63), w, ink)
                    } else {
                        line((x, y), (u, v), w, ink)
                    }
                };
                let strike = 34. - 15. * level(2);
                let lift = 16. - 7. * level(1);
                stroke((4., 4.), (44., 4.), 1.5, Role::Value);
                stroke((9., 21.), (strike, lift), 2., Role::Secondary);
                stroke((9., 21.), (9., 21.), 5., Role::Label);
                stroke((9., 21.), (9., 21.), 2., Role::Face);
                stroke((strike, lift), (strike + 2., lift - 2.), 6., Role::Edit);
                stroke(
                    (strike + 1., lift - 4.),
                    (strike + 4., lift - 4.),
                    1.5,
                    Role::Label,
                );
                stroke((4., 28.), (42., 28.), 3., Role::Label);
                stroke((16., 26.), (16., 22.), 2., Role::Brand);
            }
            Diagram::PianoStrings => {
                let end = 29. + 14. * level(0);
                let spread = 1.5 + level(2) * 3.;
                let skew = 6. - level(1) * 5.;
                for i in -1..=1 {
                    let y = 15. + i as f32 * spread;
                    let pin = (7. + i as f32 * 2., 15. + i as f32 * 9.);
                    line(pin, (15., y + skew), 1., Role::Secondary);
                    line((15., y + skew), (end, y), 1.3, Role::Value);
                    line(pin, pin, 4., Role::Label);
                    line(pin, pin, 1.8, Role::Face);
                }
                line((end - 1., 6.), (end - 1., 24.), 2., Role::Brand);
                if panel.levels.len() == 4 {
                    let marker = 15. + level(3) * 27.;
                    line((15., 28.), (42., 28.), 1., Role::Rule);
                    line((marker, 26.), (marker, 30.), 2., Role::Value);
                }
            }
            Diagram::Dampers => {
                let end = level(2) * 24. + 10.;
                let height = 6. + level(1) * 6.;
                for i in 0..6 {
                    let x = 5. + i as f32 * 7.5;
                    if x <= end {
                        line((x, height), (x, 16.), 4., Role::Brand);
                    }
                    line((x, 20.), (x, 28.), 5., Role::Label);
                }
                line((4., 3.), (9. + 34. * level(0), 3.), 1.5, Role::Value);
            }
            Diagram::KeyAttack => {
                for i in 0..2 {
                    let center = 8. + i as f32 * 16.;
                    let color = if i == selected {
                        Role::Edit
                    } else {
                        Role::Secondary
                    };
                    let mut last = (3., center);
                    for step in 1..=80 {
                        let t = step as f32 / 80.;
                        let amplitude = (1. + 5.5 * level(i)) * (1. - t).powi(2);
                        let next = (
                            3. + 42. * t,
                            center - amplitude * (t * if i == 0 { 25. } else { 73. }).sin(),
                        );
                        line(last, next, 1.3, color);
                        last = next;
                    }
                }
            }
            Diagram::MechanicalNoise => {
                for i in 0..3 {
                    let x = 10. + 14. * i as f32;
                    let y = 25. - level(i) * 18.;
                    let ink = if i == selected {
                        Role::Cancel
                    } else {
                        Role::Label
                    };
                    line((x, 4.), (x, 28.), 1., Role::Rule);
                    line((x, y), (x, 28.), 2., ink);
                    line((x - 4., y), (x + 4., y), 4., ink);
                    line((x - 3., y), (x + 3., y), 1., Role::Face);
                }
            }
            Diagram::Microphones | Diagram::AcousticRoom => self.piano_studio(area, panel),
            _ => unreachable!(),
        }
    }

    fn grand_profile(&mut self, area: Area, opening: f32) {
        let mut line = |a, b, w, ink| self.mechanical_stroke(area, a, b, w, ink);
        // Foreshorten the lid in side view and stop the prop at its underside.
        let angle = (3. + 43. * opening).to_radians();
        let hinge = (8., 15.);
        let tip = (hinge.0 + 35. * angle.cos(), hinge.1 - 18. * angle.sin());
        let prop = (
            hinge.0 + (tip.0 - hinge.0) * 0.73,
            hinge.1 + (tip.1 - hinge.1) * 0.73 + 0.8,
        );
        line((32., 17.), prop, 1.2, Role::Secondary);
        line(hinge, tip, 1.8, Role::Value);
        // Key slip, rim, tapered tail, legs and pedal lyre.
        line((4., 18.), (10., 18.), 1.7, Role::Label);
        line((11., 19.5), (40., 19.5), 5., Role::Label);
        line((39., 19.), (43., 18.), 2.8, Role::Label);
        line((4., 21.), (39., 21.), 2., Role::Label);
        for x in [8., 38.] {
            let foot = if x < 20. { 7. } else { 39. };
            line((x, 22.), (foot, 29.), 1.9, Role::Label);
            line((foot - 0.5, 30.), (foot + 0.5, 30.), 1.4, Role::Value);
        }
        line((17., 22.), (17., 27.), 1.3, Role::Secondary);
        line((21., 22.), (21., 27.), 1.3, Role::Secondary);
        line((16., 28.), (22., 28.), 1.7, Role::Value);
    }
}
