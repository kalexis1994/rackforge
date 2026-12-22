//! The browser and the dashboard share the same title and instrument portrait.
use super::typography::{Align, Face};
use super::{Area, Canvas, Role, font, stage::compact};
use crate::small::program_card::ProgramMemory;
use crate::small::{PlaySymbol, PluginHome, ProgramCard};

impl Canvas {
    pub(super) fn program_card(&mut self, card: &ProgramCard) {
        let mut count = format!("{}/{}", card.selected + 1, card.total);
        if self.context_width < count.len() * 4 + 19 {
            count = (card.selected + 1).to_string();
        }
        if self.context_width < count.len() * 4 + 19 {
            count.clear();
        }
        let label = match (card.active, self.context_width >= 60) {
            (true, true) => "Playing",
            (true, false) => "On",
            (false, true) => "Program",
            (false, false) => "Pgm",
        };
        self.header(label, &count);
        self.program_portrait(
            &card.name,
            &card.symbol,
            &[],
            self.grid.body,
            card.memory.as_ref(),
        );
    }

    pub(super) fn program_home(&mut self, title: &str, home: &PluginHome) {
        let width = self.grid.width;
        let height = self.grid.body;
        let title = if home.selected == 0 && self.context_width < 50 {
            "Pgm"
        } else {
            title
        };
        self.header(
            title,
            &if self.context_width < 36 {
                String::new()
            } else {
                format!("{}/{}", home.selected + 1, home.tiles.len())
            },
        );
        let indicators = &home.tiles[1..];
        if !home.knobs.is_empty() && height >= 32 && width >= 98 {
            self.knob_bank(home);
            return;
        }
        if indicators.is_empty() || height < 32 || width < 98 {
            self.program_portrait(
                &home.tiles[0].value,
                &home.symbol,
                &home.illustration_rows,
                height,
                home.memory.as_ref(),
            );
            return;
        }
        let scale = (height / 42).min(width / 116).clamp(1, 3);
        let spacious = self.viewport.spacious();
        let band = if spacious {
            (height / 3).clamp(20, 34)
        } else {
            10 * scale + usize::from(home.memory.is_none())
        };
        self.program_portrait(
            &home.tiles[0].value,
            &home.symbol,
            &home.illustration_rows,
            height - band,
            home.memory.as_ref(),
        );
        let top = self.grid.top + height - band;
        let span = width / indicators.len();
        for (index, tile) in indicators.iter().enumerate() {
            let pad = if spacious {
                (width / 40).clamp(3, 8)
            } else {
                0
            };
            let x = index * span + pad;
            let area = Area {
                x,
                y: top,
                width: span - 1 - 2 * pad,
                height: band - 1 - pad,
            };
            let focused = index + 1 == home.selected;
            if let Some(switches) = &tile.switches {
                self.switch_bank(area, switches, focused);
                continue;
            }
            if spacious {
                self.program_indicator(area, &tile.label, &tile.value, focused);
                continue;
            }
            self.ink = if focused { Role::Focus } else { Role::Strip };
            self.fill(x, top, span - 1, band - 1);
            self.ink = if focused { Role::OnFocus } else { Role::Brand };
            let caption = format!("{} {}", tile.label, tile.value.replace(" deg", "°"));
            let size = if title_width(&caption, scale) < span - 3 {
                scale
            } else {
                1
            };
            let y = top + (band - 1 - 7 * size) / 2;
            let inset = (span.saturating_sub(title_width(&caption, size)) / 2).max(2);
            self.program_line(x + inset, y, span - inset - 1, &caption, size);
        }
    }

    fn program_indicator(&mut self, area: Area, label: &str, value: &str, focused: bool) {
        let Area {
            x,
            y,
            width,
            height,
        } = area;
        self.symbol_tile(area, if focused { Role::Focus } else { Role::Strip });
        let pad = (width / 15).clamp(3, 8);
        let label = label.to_uppercase();
        let value = value.replace(" %", "%").replace(" deg", "°");
        let available = width - 2 * pad - 2;
        let scale = self.grid.scale;
        let ideal = Face::Label
            .width(&label, (height - 4) * scale)
            .div_ceil(scale);
        let reserve = Face::Title
            .width(&value, (height - 2) * scale)
            .div_ceil(scale);
        let label_width = ideal.min(
            available
                .saturating_sub(reserve)
                .clamp(available / 3, available * 3 / 5),
        );
        let color = if focused {
            Role::OnFocus
        } else {
            Role::Secondary
        };
        self.typeset(
            Area {
                x: x + pad,
                y: y + 2,
                width: label_width,
                height: height - 4,
            },
            &label,
            Face::Label,
            color,
            Align::Left,
        );
        let color = if focused { Role::OnFocus } else { Role::Brand };
        self.typeset(
            Area {
                x: x + label_width + pad + 2,
                y: y + 1,
                width: width - label_width - 2 * pad - 2,
                height: height - 2,
            },
            &value,
            Face::Title,
            color,
            Align::Right,
        );
    }

    fn switch_bank(&mut self, area: Area, switches: &[bool], focused: bool) {
        if self.viewport.spacious() {
            self.numbered_switches(area, switches, focused);
            return;
        }
        let pitch = (area.width - 4) / switches.len();
        let left = area.x + (area.width - pitch * switches.len()) / 2;
        self.ink = Role::Strip;
        self.fill(area.x, area.y, area.width, area.height);
        let scale = ((area.height - 2) / 7).min((pitch - 1) / 5).max(1);
        for (index, &on) in switches.iter().enumerate() {
            let x = left + index * pitch;
            let width = pitch - 1;
            if on {
                self.ink = if focused { Role::Focus } else { Role::Brand };
                self.fill(x, area.y, width, area.height);
            }
            self.ink = if on { Role::OnFocus } else { Role::Secondary };
            if width >= 5 {
                self.glyph(
                    x + (width - 5 * scale) / 2,
                    area.y + (area.height - 7 * scale) / 2,
                    b'1' + index as u8,
                    scale,
                );
            } else {
                self.condensed_text(
                    x + (width - 3) / 2,
                    area.y + (area.height - 5) / 2,
                    &(index + 1).to_string(),
                );
            }
        }
        if focused {
            self.ink = Role::Focus;
            self.fill(area.x, area.y, 1, area.height);
            self.fill(area.x + area.width - 1, area.y, 1, area.height);
        }
    }

    fn numbered_switches(&mut self, area: Area, switches: &[bool], focused: bool) {
        let count = switches.len();
        let gap = (area.width / (count * 6)).clamp(1, 3);
        let accent = if focused { Role::Focus } else { Role::Brand };
        for (index, &on) in switches.iter().enumerate() {
            let left = index * (area.width + gap) / count;
            let right = (index + 1) * (area.width + gap) / count;
            let button = Area {
                x: area.x + left,
                width: right - left - gap,
                height: area.height - if focused { 3 } else { 0 },
                ..area
            };
            self.rounded_panel(button, 2, if on { accent } else { Role::Strip });
            self.typeset(
                Area {
                    y: button.y + 1,
                    height: button.height - 2,
                    ..button
                },
                &(index + 1).to_string(),
                Face::Label,
                if on { Role::OnFocus } else { Role::Secondary },
                Align::Center,
            );
        }
        if focused {
            self.ink = Role::Focus;
            self.fill(area.x, area.y + area.height - 2, area.width, 2);
        }
    }

    fn program_portrait(
        &mut self,
        title: &str,
        symbol: &PlaySymbol,
        rows: &[Option<PlaySymbol>],
        height: usize,
        memory: Option<&ProgramMemory>,
    ) {
        let width = self.grid.width;
        let spacious = self.viewport.spacious();
        let padding = if spacious {
            (height / 10).clamp(4, 12)
        } else {
            0
        };
        let top = self.grid.top + padding;
        let height = height - 2 * padding;
        let mut side = (height - 1).min(width / 3);
        let margin = if spacious {
            (width / 20).clamp(7, 18)
        } else {
            (width / 36).clamp(2, 10)
        };
        let title = title.trim();
        if !title.contains(' ') && height >= 16 {
            let remaining = width.saturating_sub(3 * margin + title_width(title, 2));
            if remaining >= side * 2 / 3 {
                side = side.min(remaining);
            }
        }
        let show_rows = !rows.is_empty() && height / rows.len() >= 6;
        if show_rows {
            side = (height / rows.len() * 4).min(width / 3);
        }
        let x = width - margin - side;
        if show_rows {
            self.program_rows(
                Area {
                    x,
                    y: top,
                    width: side,
                    height,
                },
                rows,
            );
        } else {
            self.symbol(
                symbol.drawing(),
                Area {
                    x,
                    y: top + (height - side) / 2,
                    width: side,
                    height: side,
                },
                Role::Value,
            );
        }
        let available = x - 2 * margin;
        if let Some(memory) = memory {
            self.program_memory(
                memory,
                title,
                Area {
                    x: margin,
                    y: top,
                    width: available,
                    height,
                },
            );
            return;
        }
        self.program_title(title, margin, top, available, height);
    }

    pub(super) fn program_title(
        &mut self,
        title: &str,
        margin: usize,
        top: usize,
        available: usize,
        height: usize,
    ) {
        if self.viewport.spacious() {
            self.display_title(
                Area {
                    x: margin,
                    y: top,
                    width: available,
                    height,
                },
                title,
            );
            return;
        }
        let split = title
            .match_indices(' ')
            .min_by_key(|(at, _)| at.abs_diff(title.len() / 2));
        self.ink = Role::Label;
        if height >= 16
            && let Some((at, _)) = split
        {
            let (first, second) = title.split_at(at);
            let second = second.trim_start();
            let gap = (height / 10).clamp(2, 8);
            let units = ((height - gap - 2) / 7).max(2);
            let primary = title_scale(first, available, units.div_ceil(2));
            let secondary = title_scale(second, available, (units - primary).min(primary));
            let top = top + (height - gap - 7 * (primary + secondary)) / 2;
            self.program_line(margin, top, available, first, primary);
            self.ink = Role::Brand;
            self.program_line(
                margin,
                top + 7 * primary + gap,
                available,
                second,
                secondary,
            );
        } else {
            let scale = title_scale(title, available, height / 7);
            self.program_line(
                margin,
                top + (height - 7 * scale) / 2,
                available,
                title,
                scale,
            );
        }
    }

    pub(super) fn program_line(
        &mut self,
        mut x: usize,
        y: usize,
        width: usize,
        text: &str,
        scale: usize,
    ) {
        if title_width(text, scale) > width {
            self.condensed_text(x, y + 1, &compact(text, width));
            return;
        }
        for glyph in text.chars().map(title_glyph) {
            let (left, span) = ink_span(glyph);
            self.glyph(x.saturating_sub(left * scale), y, glyph, scale);
            x += span * scale + scale.div_ceil(2);
        }
    }
}

pub(super) fn title_scale(text: &str, width: usize, limit: usize) -> usize {
    (2..=limit.min(6))
        .rev()
        .find(|&s| title_width(text, s) <= width)
        .unwrap_or(1)
}

fn title_width(text: &str, scale: usize) -> usize {
    let spacing = scale.div_ceil(2);
    text.chars()
        .map(title_glyph)
        .map(|glyph| ink_span(glyph).1 * scale + spacing)
        .sum::<usize>()
        .saturating_sub(spacing)
}

fn title_glyph(character: char) -> u8 {
    u8::try_from(character).unwrap_or(b'?')
}

fn ink_span(glyph: u8) -> (usize, usize) {
    let columns = font::columns(glyph);
    let Some(left) = columns.iter().position(|&bits| bits != 0) else {
        return (0, 2);
    };
    let right = columns.iter().rposition(|&bits| bits != 0).unwrap_or(left);
    (left, right - left + 1)
}
