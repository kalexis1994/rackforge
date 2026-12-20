use super::{Area, Canvas, Position, Role};

impl Canvas {
    /// Reference marks are symmetric around the track. The thumb's inset
    /// line denotes the precise position even at either end of the rail.
    pub(in crate::small::pixels) fn fader(
        &mut self,
        area: Area,
        position: Position,
        origin: Position,
    ) {
        let center = area.x + area.width / 2;
        let half_height = (area.height / 14).clamp(2, 5);
        let half_width = (area.width / 5).clamp(5, 13);
        let top = area.y + half_height;
        let travel = area.height - 2 * half_height - 1;
        let bottom = top + travel;
        let thumb = bottom - position.at(travel);
        let reference = bottom - origin.at(travel);
        self.ink = Role::Track;
        self.fill(center - 1, top, 3, travel + 1);
        let divisions = if travel < 20 { 4 } else { 10 };
        for step in 0..=divisions {
            let y = top + step * travel / divisions;
            let length = if step % (divisions / 2) == 0 { 5 } else { 3 };
            self.ink = Role::Rule;
            self.fill(center - 4 - length, y, length, 1);
            self.fill(center + 5, y, length, 1);
        }
        self.ink = Role::Meter;
        self.fill(
            center - 1,
            thumb.min(reference),
            3,
            thumb.abs_diff(reference) + 1,
        );
        self.ink = Role::Value;
        self.fill(
            center - half_width + 1,
            thumb - half_height,
            2 * half_width - 1,
            2 * half_height + 1,
        );
        self.fill(
            center - half_width,
            thumb - half_height + 1,
            2 * half_width + 1,
            2 * half_height - 1,
        );
        self.ink = Role::OnFocus;
        self.fill(center - half_width + 2, thumb, 2 * half_width - 3, 1);
    }
}
