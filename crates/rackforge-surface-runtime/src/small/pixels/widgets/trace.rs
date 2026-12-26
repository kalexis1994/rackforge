use super::{Area, Canvas, Role};

impl Canvas {
    pub(super) fn plot_grid(&mut self, area: Area) {
        self.ink = Role::Face;
        self.fill(area.x, area.y, area.width, area.height);
        self.ink = Role::Tick;
        for row in 1..4 {
            for x in (area.x + 2..area.x + area.width - 1).step_by(5) {
                self.fill(x, area.y + (area.height - 1) * row / 4, 1, 1);
            }
        }
    }

    /// Sample along the longer axis so vertical transitions remain connected.
    pub(in crate::small::pixels) fn trace(
        &mut self,
        from: (usize, usize),
        to: (usize, usize),
        dotted: bool,
        thick: bool,
    ) {
        let (x, y) = (from.0 as isize, from.1 as isize);
        let (dx, dy) = (to.0 as isize - x, to.1 as isize - y);
        let span = dx.abs().max(dy.abs()).max(1);
        let vertical = dy.abs() > dx.abs();
        for i in 0..=span {
            if dotted && i % 3 != 0 {
                continue;
            }
            let column = (x + dx * i / span) as usize;
            let row = (y + dy * i / span) as usize;
            self.fill(
                column,
                row,
                1 + usize::from(thick && vertical),
                1 + usize::from(thick && !vertical),
            );
        }
    }
}
