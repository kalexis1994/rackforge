//! Fixed digits above moving tabs keep the full registration readable.
use super::{Area, Canvas, Role};
use crate::small::{
    Control,
    plugin_interface::{Cap, DrawbarDirection, Drawbars},
};

impl Canvas {
    pub(super) fn drawbar_bank(&mut self, bank: &Drawbars, control: &Control, editing: bool) {
        let width = self.grid.width;
        let height = self.grid.body;
        let top = self.grid.top;
        let count = bank.stops.len();
        let readout = (width * 3 / 10).clamp(38, 96);
        let pitch = ((width - readout) / count).min((height / 2).clamp(16, 36));
        let span = pitch * count;
        let left = (width - readout - span) / 2;
        let accent = if editing { Role::Edit } else { Role::Focus };
        for (i, &(level, cap)) in bank.stops.iter().enumerate() {
            let slot = Area {
                x: left + i * pitch,
                y: top + 1,
                width: pitch,
                height: height - 2,
            };
            self.drawbar(
                slot,
                level,
                cap,
                bank.direction,
                (i == bank.focus).then_some(accent),
            );
        }
        let x = left + span + 2;
        let space = width - x;
        let scale = ((height - 14) / 7).clamp(2, 4);
        let name_scale = if space >= 12 * control.name.chars().count() && height >= 54 {
            2
        } else {
            1
        };
        let band = name_scale * 7 + 4;
        let name_y = top + (height - 7 * scale - band) / 2;
        self.ink = if editing { Role::Edit } else { Role::Strip };
        self.fill(x, name_y - 1, space, band - 1);
        self.ink = if editing { Role::OnFocus } else { Role::Label };
        self.portrait_text(x, space, name_y, &control.name, name_scale);
        self.ink = Role::Value;
        self.label_in(x, space, name_y + band, &control.value, scale);
    }

    pub(super) fn drawbar(
        &mut self,
        slot: Area,
        level: u8,
        color: Cap,
        direction: DrawbarDirection,
        focus: Option<Role>,
    ) {
        let Area {
            x,
            y,
            width,
            height,
        } = slot;
        let large = width >= 14 && height >= 54;
        let band = if large { 18 } else { 10 };
        let cap = (height / 6).clamp(5, 12);
        let travel = height - band - cap - 1;
        let extension = (travel * usize::from(level) + 4) / 8;
        let shaft = (width / 3).max(2);
        let stem_x = x + (width - shaft) / 2;
        let start = y + band;
        let (handle, stem_y) = match direction {
            DrawbarDirection::Down => (start + extension, start),
            DrawbarDirection::Up => {
                let handle = start + travel - extension;
                (handle, handle + cap)
            }
        };
        self.ink = focus.unwrap_or(Role::Strip);
        self.fill(x, y, width, if focus.is_some() { height } else { band - 1 });
        self.ink = if focus.is_some() {
            Role::OnFocus
        } else {
            Role::Label
        };
        let digit = level.to_string();
        if width < 8 {
            self.condensed_text(x + (width - 3) / 2, y + 2, &digit);
        } else {
            self.label_in(x, width, y + 1, &digit, if large { 2 } else { 1 });
        }
        if focus.is_none() {
            self.ink = Role::Track;
            self.fill(stem_x, start, shaft, travel + cap);
        }
        self.ink = if focus.is_some() {
            Role::OnFocus
        } else {
            Role::Secondary
        };
        self.fill(stem_x, stem_y, shaft, extension);
        let inset = (width / 8).max(1);
        let tab = width - 2 * inset;
        self.ink = match (focus, color) {
            (Some(_), _) => Role::OnFocus,
            (_, Cap::Brown) => Role::Value,
            (_, Cap::White) => Role::Label,
            (_, Cap::Black) => Role::Secondary,
        };
        self.fill(x + inset, handle + 1, tab, cap - 2);
        self.fill(x + inset + 1, handle, tab - 2, cap);
        self.ink = focus.unwrap_or(Role::Face);
        if color == Cap::Black && focus.is_none() {
            self.fill(x + inset + 1, handle + 1, tab - 2, cap - 2);
        } else {
            self.fill(x + inset + 1, handle + cap / 2, tab - 2, 1);
        }
    }
}
