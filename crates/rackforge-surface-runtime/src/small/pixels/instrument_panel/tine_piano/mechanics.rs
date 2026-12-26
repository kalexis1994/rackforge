//! Side views of the hammer, tone generator and pickup. Geometry is illustrative.
use super::{Area, Canvas, Diagram, Panel, Role};

impl Canvas {
    pub(super) fn tine_mechanism(&mut self, area: Area, panel: &Panel) {
        let level = |i: usize| panel.levels[i].at(1000) as f32 / 1000.;
        let mut line = |a, b, weight, color| self.mechanical_stroke(area, a, b, weight, color);
        match panel.diagram {
            Diagram::Hammer => {
                let contact = 21. - 8. * level(2);
                let mass = 4. + 3. * level(1);
                line((5., 5.), (43., 5.), 1.6, Role::Brand);
                line((7., 26.), (33., contact + 3.), 2.3, Role::Secondary);
                line((7., 26.), (7., 26.), 6., Role::Label);
                line((7., 26.), (7., 26.), 2., Role::Face);
                line((33., contact + 3.), (33., contact), mass, Role::Value);
                let tip = 3. - 2. * level(0);
                line(
                    (33. - tip, contact - mass / 2.),
                    (33. + tip, contact - mass / 2.),
                    2.,
                    Role::Label,
                );
                for i in 0..3 {
                    let y = 18. - i as f32 * 4.;
                    line(
                        (13. + i as f32 * 2., y),
                        (16. + i as f32 * 2., y - 1.),
                        1.,
                        Role::Rule,
                    );
                }
            }
            Diagram::Tonebar => {
                let end = 25. + 17. * level(1);
                let height = 10. - 5. * level(3);
                line((8., 8.), (8., 22.), 6., Role::Secondary);
                line((8., 9.), (17., height), 4., Role::Value);
                line((17., height), (end, height), 4., Role::Value);
                line((8., 22.), (42., 22.), 1. + level(0) * 2., Role::Brand);
                let spring = 35. - 13. * level(2);
                for i in 0..4 {
                    let x = spring + i as f32 * 2.4;
                    line((x, 19.), (x + 1., 25.), 1., Role::Label);
                }
            }
            Diagram::Pickup => {
                let y = 23. - 16. * level(1);
                let radius = 3. + 5. * level(2);
                let tip = 20. - level(0) * 13.;
                line((4., y), (tip, y), 2., Role::Brand);
                line((27., 16.), (43., 16.), radius, Role::Label);
                for i in 0..4 {
                    let x = 31. + i as f32 * 3.;
                    line((x, 7.), (x, 25.), 2., Role::Cancel);
                }
                for i in 0..=panel.levels[3].at(2) {
                    let x = 7. + i as f32 * 4.;
                    line((x, 28.), (x + 1., 28.), 2., Role::Value);
                }
            }
            _ => unreachable!(),
        }
    }
}
