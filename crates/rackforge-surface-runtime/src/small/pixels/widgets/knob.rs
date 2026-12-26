use super::{Area, Canvas, Position, Role};
use std::f64::consts::PI;

impl Canvas {
    /// The sweep runs clockwise over 270 degrees. The thin inactive ring
    /// uses tick marks in mono and the pointer remains visible at zero.
    pub(in crate::small::pixels) fn knob(
        &mut self,
        area: Area,
        position: Position,
        origin: Position,
    ) {
        self.accented_knob(area, position, origin, Role::Brand);
    }

    pub(in crate::small::pixels) fn accented_knob(
        &mut self,
        area: Area,
        position: Position,
        origin: Position,
        accent: Role,
    ) {
        // Sample round contours at physical resolution on high-density panels.
        let scale = self.grid.scale;
        let radius = ((area.width.min(area.height) * scale - 1) / 2).min(44 * scale) as i32;
        let center_x = (area.x * scale + area.width * scale / 2) as i32;
        let center_y = (area.y * scale + area.height * scale / 2) as i32;
        let thickness = (radius / 5).max(2);
        let inner = radius - thickness;
        let face = inner - (radius / 9).max(2);
        let extent = PI * 0.75;
        let angle = |position: Position| (position.at(1000) as f64 / 500.0 - 1.0) * extent;
        let start = angle(origin);
        let end = angle(position);
        let (sin, cos) = end.sin_cos();
        let smooth = self.viewport.spacious() && radius >= 9;
        // Include one extra pixel around each contour for fractional coverage.
        let fringe = i32::from(smooth);
        let face_limit = (face + fringe) * (face + 1);
        let ring_start = inner * (inner + 1 - fringe);
        let ring_end = (radius + fringe) * (radius + 1);
        for y in -radius..=radius {
            for x in -radius..=radius {
                let distance = x * x + y * y;
                let index =
                    (center_y + y) as usize * self.viewport.width() + (center_x + x) as usize;
                if distance <= face_limit {
                    let along = x as f64 * sin - y as f64 * cos;
                    let across = (x as f64 * cos + y as f64 * sin).abs();
                    if !smooth {
                        self.roles[index] =
                            if along >= 0.0 && across <= (radius as f64 / 18.0).max(0.65) {
                                Role::Label
                            } else if distance > (face - 1) * face {
                                Role::Rule
                            } else {
                                Role::Face
                            };
                        continue;
                    }
                    let edge = (distance as f32).sqrt() - face as f32;
                    if edge > 0. {
                        self.paint_coverage(index, Role::Rule, 1. - edge);
                    } else {
                        self.roles[index] = Role::Face;
                        let line = (radius as f64 / 18.).max(1.) + 0.5 - across;
                        if line > 0. && along >= 0. {
                            self.paint_coverage(index, Role::Label, line as f32);
                        } else {
                            self.paint_coverage(index, Role::Rule, 1. + edge);
                        }
                    }
                    continue;
                }
                if distance <= ring_start || distance > ring_end {
                    continue;
                }
                let bearing = (x as f64).atan2(-y as f64);
                if bearing.abs() > extent + 0.005 {
                    continue;
                }
                let ink = if bearing >= start.min(end) && bearing <= start.max(end) {
                    accent
                } else {
                    let division = bearing / (extent / 6.0);
                    if (division - division.round()).abs() * extent / 6.0 * radius as f64 <= 0.58 {
                        Role::Tick
                    } else {
                        Role::Track
                    }
                };
                if smooth {
                    let r = (distance as f32).sqrt();
                    let coverage = (r - inner as f32).min((radius + 1) as f32 - r);
                    self.paint_coverage(index, ink, coverage);
                } else {
                    self.roles[index] = ink;
                }
            }
        }
    }
}
