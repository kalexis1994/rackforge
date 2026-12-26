use super::{Control, Position, Row, SmallScreen, SoftKey, Viewport, Widget};
use crate::{KEYBOARD_PART_EDITOR_ITEMS, Menu, Page, RACK_SLOT_EDITOR_ITEMS, midi_note_name};

impl Menu {
    pub(super) fn small_rack(&self, viewport: Viewport) -> Option<SmallScreen> {
        match self.page {
            Page::ConfigRackSlotEditor => return self.small_slot_settings(viewport),
            Page::KeyboardParts => return self.small_keyboard_part(viewport),
            _ => {}
        }
        let index = self.performance_value_index;
        let note = index.min(127) as u8;
        let (name, value, widget) = match self.page {
            Page::ConfigRackSlotLevel => (
                "LEVEL",
                format!("{index}%"),
                Widget::Fader {
                    position: Position::from_fraction(index as f64 / 100.0),
                    origin: Position::from_fraction(0.0),
                },
            ),
            Page::ConfigRackSlotPan => {
                let value = match index.cmp(&100) {
                    std::cmp::Ordering::Less => format!("L{}", 100 - index),
                    std::cmp::Ordering::Greater => format!("R{}", index - 100),
                    std::cmp::Ordering::Equal => "CENTER".to_owned(),
                };
                (
                    "PAN",
                    value,
                    Widget::Pan {
                        position: Position::from_fraction(index as f64 / 200.0),
                    },
                )
            }
            Page::ConfigRackSlotLowKey if self.keyboard_parts_editing => (
                "SPLIT KEY",
                midi_note_name(note),
                Widget::KeyRange {
                    low: note,
                    high: 127,
                    cursor: note,
                    split: true,
                },
            ),
            Page::ConfigRackSlotLowKey => (
                "LOW KEY",
                midi_note_name(note),
                Widget::KeyRange {
                    low: note,
                    high: self.focused_rack_slot()?.midi_note_high,
                    cursor: note,
                    split: false,
                },
            ),
            Page::ConfigRackSlotHighKey => (
                "HIGH KEY",
                midi_note_name(note),
                Widget::KeyRange {
                    low: self.focused_rack_slot()?.midi_note_low,
                    high: note,
                    cursor: note,
                    split: false,
                },
            ),
            _ => return None,
        };
        let title = if self.keyboard_parts_editing {
            "KEYBOARD"
        } else {
            self.focused_rack_slot()?.name.as_str()
        };
        let mut screen = viewport.spotlight(
            title,
            Control {
                name: name.into(),
                value,
                widget,
                action: SoftKey::Edit,
            },
            0,
            1,
            true,
        );
        let (minimum, maximum) = match self.page {
            Page::ConfigRackSlotLevel => (0, 100),
            Page::ConfigRackSlotPan => (0, 200),
            Page::ConfigRackSlotLowKey if self.keyboard_parts_editing => (1, 127),
            Page::ConfigRackSlotLowKey => (0, self.focused_rack_slot()?.midi_note_high as usize),
            Page::ConfigRackSlotHighKey => (self.focused_rack_slot()?.midi_note_low as usize, 127),
            _ => return None,
        };
        screen.keys = SoftKey::edit_limits(index > minimum, index < maximum);
        Some(screen)
    }

    fn small_slot_settings(&self, viewport: Viewport) -> Option<SmallScreen> {
        let selected = self.performance_child_editor_index;
        if self.keyboard_parts_editing {
            return viewport.list(
                format!("PART {}", self.keyboard_parts_index + 1),
                selected,
                KEYBOARD_PART_EDITOR_ITEMS.len(),
                |i| Row::new(KEYBOARD_PART_EDITOR_ITEMS[i]).value(self.keyboard_part_detail(i)),
            );
        }
        let slot = self.focused_rack_slot()?;
        viewport.list(&slot.name, selected, RACK_SLOT_EDITOR_ITEMS.len(), |i| {
            Row::new(RACK_SLOT_EDITOR_ITEMS[i]).value(self.rack_slot_detail(slot, i))
        })
    }

    fn small_keyboard_part(&self, viewport: Viewport) -> Option<SmallScreen> {
        self.keyboard_parts_rack()?;
        let parts = self.keyboard_parts_config();
        let index = self.keyboard_parts_index;
        let (low, high, cursor) = match (index, parts.split_key) {
            (0, Some(split)) => (0, split.saturating_sub(1), split.saturating_sub(1)),
            (1, Some(split)) => (split, 127, split),
            (0, None) => (0, 127, 60),
            _ => return None,
        };
        let title = format!("PART {} CH {}", index + 1, parts.part(index).midi_channel);
        Some(viewport.spotlight(
            title,
            Control {
                name: "RANGE".into(),
                value: format!("{}-{}", midi_note_name(low), midi_note_name(high)),
                widget: Widget::KeyRange {
                    low,
                    high,
                    cursor,
                    split: false,
                },
                action: SoftKey::Edit,
            },
            index,
            2,
            false,
        ))
    }
}
