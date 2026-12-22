//! Scalable silhouettes. Sample at physical pixel centers so small displays
//! retain negative space and large displays get smooth outlines.
use super::{Area, Canvas, HomeItem, Role};

impl Canvas {
    pub(super) fn home_icon(&mut self, item: HomeItem, area: Area, ink: Role) {
        let shape = match item {
            HomeItem::Live => waveform,
            HomeItem::Play => keyboard,
            HomeItem::Settings => gear,
        };
        let scale = self.grid.scale;
        let stride = self.viewport.width();
        let size = area.width * scale;
        for row in 0..size {
            let start = (area.y * scale + row) * stride + area.x * scale;
            for (column, pixel) in self.roles[start..start + size].iter_mut().enumerate() {
                let x = (column as f32 + 0.5) / size as f32;
                let y = (row as f32 + 0.5) / size as f32;
                if shape(x, y, size) {
                    *pixel = ink;
                }
            }
        }
    }
}

// Snap bar centers to a regular rhythm at low resolutions.
fn waveform(x: f32, y: f32, size: usize) -> bool {
    let heights: &[f32] = if size < 14 {
        &[0.12, 0.29, 0.5, 0.23, 0.10]
    } else {
        &[0.11, 0.28, 0.47, 0.23, 0.36, 0.19, 0.09]
    };
    let pitch = (size + 1) / heights.len();
    let width = (pitch * 2 / 3).max(1);
    let margin = (size - (heights.len() - 1) * pitch - width) / 2;
    let column = (x * size as f32) as usize;
    let Some(offset) = column.checked_sub(margin) else {
        return false;
    };
    offset % pitch < width
        && heights
            .get(offset / pitch)
            .is_some_and(|half_height| (y - 0.5).abs() <= *half_height)
}

fn keyboard(x: f32, y: f32, size: usize) -> bool {
    if !(0.11..0.89).contains(&y) {
        return false;
    }
    // A continuous rail above the accidentals keeps the keyboard legible
    // when there is only one pixel between adjacent white keys.
    if y < 0.21 {
        return true;
    }
    let keys = if size < 19 { 3 } else { 5 };
    let division = (x * keys as f32).round() as usize;
    if division == 0 || division == keys {
        return true;
    }
    let pitch = size as f32 / keys as f32;
    let has_accidental = y < 0.6 && (keys == 3 || division != 3);
    let gap = (pitch * 0.18).round().max(1.0);
    let width = if has_accidental {
        (gap + 2.0 * (pitch * 0.22).round()).min(pitch.floor() - 1.0)
    } else {
        gap
    };
    let left = (division as f32 * pitch - width / 2.0).round();
    !(left..left + width).contains(&(x * size as f32))
}

// Fold the plane along the diagonals to draw eight teeth and a circular hub.
fn gear(x: f32, y: f32, _: usize) -> bool {
    let x = (2.0 * x - 1.0).abs();
    let y = (2.0 * y - 1.0).abs();
    let radius_squared = x * x + y * y;
    let across = x
        .min(y)
        .min((x - y).abs() * std::f32::consts::FRAC_1_SQRT_2);
    radius_squared >= 0.12
        && (radius_squared <= 0.57
            || (radius_squared <= 1.0 && across <= 0.25 - 0.08 * radius_squared))
}
