use super::{Canvas, PatternFrame, Role, STEP, Timeline};

impl Canvas {
    fn expression_scale(&mut self, grid: Timeline, maximum: &str) {
        let area = grid.area;
        self.ink = Role::Tick;
        for i in 1..4 {
            for x in (area.x..area.x + area.width).step_by(5) {
                self.fill(x, area.y + area.height * i / 4, 1, 1);
            }
        }
        if area.x >= 20 && area.height >= 18 {
            self.ink = Role::Secondary;
            self.text(1, area.y, maximum, 3, 1);
            self.text(13, area.y + area.height - 7, "0", 1, 1);
        }
    }

    pub(super) fn velocity_bars(&mut self, grid: Timeline, frame: &PatternFrame) {
        let area = grid.area;
        self.expression_scale(grid, "127");
        let bottom = area.y + area.height;
        for offset in 0..frame.count {
            let (x, end) = grid.column(offset);
            let step = frame.first + offset;
            let velocity = frame
                .notes
                .iter()
                .filter(|n| n.tick / STEP == step as u32)
                .max_by_key(|n| (n.selected, n.velocity))
                .map_or(0, |n| usize::from(n.velocity));
            let selected = step == frame.step;
            let w = (end - x - 2).max(2);
            let h = (velocity * (area.height - 2) / 127).max(1);
            let top = bottom - h;
            self.ink = if selected {
                Role::Value
            } else if velocity >= 110 {
                Role::Edit
            } else if velocity >= 80 {
                Role::Brand
            } else {
                Role::Meter
            };
            self.fill(x + 1, top, w, h);
            if h >= 5 {
                self.ink = Role::OnFocus;
                self.fill(x + 1, top + 1, w, 1);
                if selected && w >= 4 {
                    self.fill(x + w / 2, top + 3, 1, h - 4);
                }
            }
            if selected {
                self.ink = Role::Value;
                self.fill(x, top - 1, end - x - 1, 1);
            }
        }
    }

    pub(super) fn automation_curve(&mut self, grid: Timeline, frame: &PatternFrame) {
        let area = grid.area;
        self.expression_scale(grid, "100");
        let last = area.x + area.width - 1;
        let center = |tick: u32| grid.x(tick + STEP / 2).min(last - 2).max(area.x + 2);
        let y = |value: u16| {
            area.y + 2 + ((1000 - usize::from(value)) * (area.height - 5) + 500) / 1000
        };
        let cursor = center(
            frame
                .notes
                .iter()
                .find(|n| n.selected)
                .map_or(frame.step as u32 * STEP, |n| n.tick),
        );
        self.ink = Role::Focus;
        for row in (area.y..area.y + area.height).step_by(3) {
            self.fill(cursor, row, 1, 1);
        }
        if frame.points.is_empty() {
            let label_y = area.y + (area.height - 7) / 2;
            self.ink = Role::Strip;
            self.fill(area.x, label_y - 1, area.width, 9);
            self.ink = Role::Secondary;
            self.label_in(
                area.x,
                area.width,
                area.y + (area.height - 7) / 2,
                if frame.detail == "NO TARGET" {
                    "NO TARGET"
                } else {
                    "ADD POINT"
                },
                1,
            );
            return;
        }
        for pair in frame.points.windows(2) {
            let [(start, left), (end, right)] = [pair[0], pair[1]];
            if end < grid.start || start >= grid.start + grid.width_ticks {
                continue;
            }
            let first = if start < grid.start {
                area.x
            } else {
                center(start)
            };
            let stop = if end >= grid.start + grid.width_ticks {
                last
            } else {
                center(end)
            };
            let mut previous = None;
            for x in first..=stop {
                let tick = grid.start as f64
                    + (x - area.x) as f64 * grid.width_ticks as f64 / area.width as f64
                    - f64::from(STEP) / 2.0;
                let t = if x == first && start >= grid.start {
                    0.0
                } else if x == stop && end < grid.start + grid.width_ticks {
                    1.0
                } else {
                    (tick - f64::from(start)) / f64::from(end - start)
                };
                let row = y(frame.curve.sample(left, right, t));
                if let Some(from) = previous {
                    self.ink = Role::Edit;
                    self.trace(from, (x, row), false, area.height > 64);
                }
                previous = Some((x, row));
            }
        }
        for &(tick, value) in &frame.points {
            if !(grid.start..grid.start + grid.width_ticks).contains(&tick) {
                continue;
            }
            let x = center(tick);
            let row = y(value);
            let selected = x == cursor;
            let radius = if selected || area.height >= 52 { 2 } else { 1 };
            self.ink = if selected { Role::Value } else { Role::Brand };
            self.fill(x - radius, row - radius, 2 * radius + 1, 2 * radius + 1);
            self.ink = Role::OnFocus;
            self.fill(
                x - radius + 1,
                row - radius + 1,
                2 * radius - 1,
                2 * radius - 1,
            );
            if selected {
                self.ink = Role::Value;
                self.fill(x, row, 1, 1);
            }
        }
    }
}
