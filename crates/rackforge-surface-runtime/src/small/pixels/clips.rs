use super::{Area, Canvas, Role};
use crate::small::{ClipFrame, ClipLane, clips::Page};
mod transport;

impl Canvas {
    pub(super) fn clips(&mut self, frame: &ClipFrame) {
        let clock = frame.session.transport;
        self.transport_header(clock);
        let selected = frame.cursor.lane;
        let current = &frame.session.lanes[selected];
        match frame.cursor.page {
            Page::Tempo { tenths, .. } => self.tempo_ruler(tenths),
            Page::Slots(slot) => self.variations(selected, current, slot, clock.running),
            Page::Lanes => {
                let lanes = &frame.session.lanes;
                let rows = (self.grid.body / 12).clamp(1, lanes.len());
                let first = selected
                    .saturating_sub((rows - 1) / 2)
                    .min(lanes.len() - rows);
                for (index, lane) in lanes.iter().enumerate().skip(first).take(rows) {
                    let row = index - first;
                    let start = row * self.grid.body / rows;
                    let end = (row + 1) * self.grid.body / rows;
                    let area = Area {
                        x: 0,
                        y: self.grid.top + start,
                        width: self.grid.width,
                        height: end - start,
                    };
                    self.lane_row(area, lane, index, selected == index, clock.running);
                }
            }
        }
    }

    fn lane_row(
        &mut self,
        area: Area,
        lane: &ClipLane,
        index: usize,
        selected: bool,
        running: bool,
    ) {
        let y = area.y + (area.height - 8) / 2;
        let width = area.width;
        let number_width = if width < 100 { 10 } else { 16 };
        let slot_width = if width < 94 {
            0
        } else {
            (width / 9).clamp(12, 34)
        };
        let slot_start = width - 4 * slot_width;
        let status_width = if width >= 184 { 54 } else { 0 };
        self.ink = if selected { Role::Focus } else { Role::Strip };
        self.fill(1, area.y + 1, slot_start - 2, area.height - 2);
        self.ink = if selected {
            Role::OnFocus
        } else {
            Role::Secondary
        };
        let number = if number_width == 10 {
            format!("{}", index + 1)
        } else {
            format!("{:02}", index + 1)
        };
        self.text(3, y, &number, 2, 1);
        let x = number_width + 2;
        self.ink = if selected {
            Role::OnFocus
        } else {
            state_color(lane, running)
        };
        self.state_mark(x, y, lane, running);
        let name_x = x + 10;
        let name = lane
            .slots
            .get(lane.active)
            .and_then(Option::as_deref)
            .unwrap_or("--");
        self.ink = if selected {
            Role::OnFocus
        } else if lane.muted {
            Role::Secondary
        } else {
            Role::Label
        };
        self.text(
            name_x,
            y,
            name,
            (slot_start - name_x - status_width - 1) / 6,
            1,
        );
        if status_width > 0 {
            self.ink = if selected {
                Role::OnFocus
            } else {
                state_color(lane, running)
            };
            self.text(slot_start - status_width, y, lane.status(running), 8, 1);
        }
        if slot_width > 0 {
            for (slot, name) in lane.slots.iter().enumerate() {
                let left = slot_start + slot * slot_width;
                let active = slot == lane.active && name.is_some();
                self.slot_pad(
                    Area {
                        x: left + 1,
                        y: area.y + 1,
                        width: slot_width - 2,
                        height: area.height - 2,
                    },
                    slot,
                    name.is_some(),
                    active.then(|| state_color(lane, running)),
                    false,
                );
            }
        }
    }

    fn variations(&mut self, index: usize, lane: &ClipLane, slot: usize, running: bool) {
        let width = self.grid.width;
        let top = self.grid.top;
        let height = self.grid.body;
        let name = lane.slots[slot].as_deref().unwrap_or("EMPTY");
        let y = top + if height < 26 { (height - 8) / 2 } else { 2 };
        self.ink = Role::Focus;
        self.fill(1, y - 1, 16, 9);
        self.ink = Role::OnFocus;
        self.text(
            3,
            y,
            &format!("{}{}", index + 1, (b'A' + slot as u8) as char),
            2,
            1,
        );
        self.ink = Role::Label;
        let end = if width >= 116 { width - 52 } else { width - 10 };
        self.text(20, y, name, (end - 20) / 6, 1);
        // Browsing a different variation never moves the host's active slot.
        let current = slot == lane.active;
        self.ink = if current {
            state_color(lane, running)
        } else {
            Role::Secondary
        };
        if width >= 116 {
            let status = if current {
                lane.status(running)
            } else if lane.slots[slot].is_some() {
                "READY"
            } else {
                "--"
            };
            self.text(end, y, status, 8, 1);
        } else if current {
            self.state_mark(end, y, lane, running);
        }
        if height < 26 {
            return;
        }
        let show_names = height >= 47;
        for (i, clip) in lane.slots.iter().enumerate() {
            let left = i * width / 4;
            let tile_width = (i + 1) * width / 4 - left - 2;
            let area = Area {
                x: left + 1,
                y: top + 13,
                width: tile_width,
                height: height - 15 - if show_names { 10 } else { 0 },
            };
            let active = lane.active == i && clip.is_some();
            self.slot_pad(
                area,
                i,
                clip.is_some(),
                active.then(|| state_color(lane, running)),
                i == slot,
            );
            if show_names {
                self.ink = if i == slot {
                    Role::Focus
                } else {
                    Role::Secondary
                };
                self.label_in(
                    area.x,
                    tile_width,
                    top + height - 9,
                    clip.as_deref().unwrap_or("--"),
                    1,
                );
            }
        }
    }

    fn slot_pad(
        &mut self,
        area: Area,
        slot: usize,
        loaded: bool,
        active: Option<Role>,
        cursor: bool,
    ) {
        let Area {
            x,
            y,
            width,
            height,
        } = area;
        let inset = usize::from(cursor);
        if cursor {
            self.ink = Role::Focus;
            self.fill(x, y, width, height);
            self.ink = Role::Background;
            self.fill(x + 1, y + 1, width - 2, height - 2);
        }
        let pad = inset * 2;
        self.ink = active.unwrap_or(if loaded { Role::Face } else { Role::Strip });
        self.fill(x + pad, y + pad, width - 2 * pad, height - 2 * pad);
        self.ink = if active.is_some() {
            Role::OnFocus
        } else if loaded {
            Role::Label
        } else {
            Role::Tick
        };
        let scale = if height >= 32 && width >= 24 {
            3
        } else if height >= 20 && width >= 18 {
            2
        } else {
            1
        };
        if loaded || cursor {
            self.glyph(
                x + (width - 5 * scale) / 2,
                y + (height - 7 * scale) / 2,
                b'A' + slot as u8,
                scale,
            );
        } else {
            self.fill(x + width / 2 - 1, y + height / 2, 3, 1);
        }
    }

    fn state_mark(&mut self, x: usize, y: usize, lane: &ClipLane, running: bool) {
        let shape = if lane.stopping {
            [0, 62, 62, 62, 62, 62, 0]
        } else if lane.queued {
            [62, 34, 20, 8, 20, 34, 62]
        } else if lane.recording {
            [0, 28, 62, 62, 62, 28, 0]
        } else if lane.muted {
            [65, 99, 85, 73, 65, 65, 65]
        } else if lane.playing && running {
            [32, 48, 56, 60, 56, 48, 32]
        } else if lane.playing {
            [0, 54, 54, 54, 54, 54, 0]
        } else if lane.following {
            [62, 32, 32, 60, 32, 32, 32]
        } else {
            [0, 62, 34, 34, 34, 62, 0]
        };
        for (row, bits) in shape.iter().enumerate() {
            for col in 0..7 {
                if bits & (64 >> col) != 0 {
                    self.fill(x + col, y + row, 1, 1);
                }
            }
        }
    }
}

fn state_color(lane: &ClipLane, running: bool) -> Role {
    if lane.stopping || lane.muted || lane.recording {
        Role::Peak
    } else if lane.queued {
        Role::Value
    } else if lane.playing && running {
        Role::Active
    } else if lane.following {
        Role::Edit
    } else {
        Role::Secondary
    }
}
