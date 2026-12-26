use super::typography::{Align, Face};
use super::{Area, Canvas, Role, clipped, font, footer::condensed_width};
use crate::small::{StageHeader, StageStrip, stage::STATUS_PADDING, symbols};

fn status_area(grid: &super::Layout, split: usize) -> Area {
    let height = (grid.top - 3).min((grid.width / 17).max(9));
    let badge = grid.width - (grid.top - 5) - 3;
    Area {
        x: split + 5,
        y: (grid.top - 1 - height) / 2,
        width: badge - split - 9,
        height,
    }
}

/// Measure proportional glyphs before scheduling frames. Keep a fitting
/// status still, even when a fixed-width estimate would report overflow.
pub(in crate::small) fn status_travel(grid: &super::Layout, split: usize, label: &str) -> usize {
    let area = status_area(grid, split);
    let width = Face::Label.width(label, area.height * grid.scale);
    let available = area.width * grid.scale;
    let minimum = (8 * grid.scale).clamp(10, 32).min(area.height * grid.scale);
    if width * 4 > available * 5 || Face::Label.width(label, minimum) > available {
        width.saturating_sub(available).div_ceil(grid.scale)
    } else {
        0
    }
}

impl Canvas {
    pub(super) fn section_context(&mut self, title: &str, counter: &str) {
        self.context_line(title, counter, 0);
    }

    pub(super) fn context_line(&mut self, title: &str, counter: &str, reserved_bottom: usize) {
        let width = self.context_width;
        let height = self.grid.top;
        let y = (height - 8 - reserved_bottom) / 2;
        self.ink = Role::Strip;
        self.fill(0, 0, width, height);
        self.ink = Role::Rule;
        self.fill(0, height - 1, width, 1);
        let mut left = 2;
        if title == "RACKFORGE" && counter.is_empty() && width >= 53 {
            let (w, h) = if width >= 84 && height >= 11 {
                (23, 10)
            } else {
                (13, 6)
            };
            let mark = Area {
                x: if self.viewport.spacious() { 4 } else { 1 },
                y: (height - h) / 2,
                width: w,
                height: h,
            };
            self.symbol(&symbols::LEG, mark, Role::Brand);
            self.symbol(&symbols::BOWL, mark, Role::Peak);
            self.symbol(&symbols::ARM, mark, Role::Value);
            left = mark.x + w + 2;
        }
        let available = width - left - 2;
        if self.viewport.spacious() {
            let h = height - reserved_bottom - 3;
            let right = if counter.is_empty() {
                0
            } else {
                (Face::Label
                    .width(counter, h * self.grid.scale)
                    .div_ceil(self.grid.scale)
                    + 3)
                .min(width / 2)
            };
            let start = left + 4;
            self.typeset(
                Area {
                    x: start,
                    y: 1,
                    width: width.saturating_sub(start + right + 6),
                    height: h,
                },
                &title.to_uppercase(),
                Face::Label,
                Role::Label,
                Align::Left,
            );
            if right > 0 {
                self.typeset(
                    Area {
                        x: width - right - 5,
                        y: 1,
                        width: right,
                        height: h,
                    },
                    counter,
                    Face::Label,
                    Role::Brand,
                    Align::Right,
                );
            }
            return;
        }
        let right = if counter.is_empty() {
            width - 2
        } else {
            let limit = available.saturating_sub(11).max(8);
            let value = compact(counter, limit);
            let value_width = condensed_width(&value);
            self.ink = Role::Brand;
            let x = width - 2 - value_width;
            self.condensed_text(x, y + 1, &value);
            x.saturating_sub(3)
        };
        self.ink = Role::Label;
        self.stage_label(left, y, title, right.saturating_sub(left));
    }

    pub(super) fn stage_header(&mut self, strip: &StageStrip) {
        let width = self.grid.width;
        let height = self.grid.top;
        let y = (height - 8) / 2;
        let (badge, accent) = match &strip.source {
            StageHeader::Play { .. } => (b'P', Role::Value),
            StageHeader::Live { .. } => (b'L', Role::Active),
            StageHeader::Idle => (b'-', Role::Secondary),
        };
        let split = self.context_width;
        self.ink = accent;
        self.fill(split, 0, width - split, height - 1);
        self.ink = Role::Rule;
        self.fill(split, height - 1, width - split, 1);
        if self.viewport.spacious() {
            let side = height - 5;
            let x = width - side - 3;
            self.ink = Role::OnFocus;
            self.fill(x, 2, side, side);
            self.typeset(
                Area {
                    x,
                    y: 2,
                    width: side,
                    height: side,
                },
                &char::from(badge).to_string(),
                Face::Title,
                accent,
                Align::Center,
            );
            self.scrolling_label(
                status_area(&self.grid, split),
                &strip.label,
                Role::OnFocus,
                strip.offset,
                strip.travel,
            );
            return;
        }
        self.ink = Role::OnFocus;
        self.fill(width - 10, y.saturating_sub(1), 9, 9.min(height - 1));
        self.ink = accent;
        self.glyph(width - 8, y, badge, 1);

        // Clip individual columns to the status window. At no point may a
        // partially visible glyph touch the page title or the pinned mode.
        let left = split + 2;
        let span = width - split - STATUS_PADDING;
        let text = clipped(&strip.label, strip.label.len());
        let skip = strip.offset / 6;
        let shift = strip.offset % 6;
        self.ink = Role::OnFocus;
        for (i, letter) in text.bytes().skip(skip).take(span / 6 + 2).enumerate() {
            let glyph = if letter == b'|' {
                [0, 0, 8, 0, 0]
            } else {
                font::columns(letter)
            };
            for (column, bits) in glyph.into_iter().enumerate() {
                let at = i * 6 + column;
                if !(shift..shift + span).contains(&at) {
                    continue;
                }
                for row in 0..7 {
                    if bits & (1 << row) != 0 {
                        self.fill(left + at - shift, y + row, 1, 1);
                    }
                }
            }
        }
    }

    fn stage_label(&mut self, x: usize, y: usize, text: &str, width: usize) {
        if text.chars().count() * 6 <= width {
            self.text(x, y, text, width / 6, 1);
        } else {
            self.condensed_text(x, y + 1, &compact(text, width));
        }
    }
}

// M and N need an extra column even in the condensed font.
pub(super) fn compact(text: &str, width: usize) -> String {
    let mut label = clipped(text, (width + 1) / 4);
    while condensed_width(&label) > width {
        label.pop();
        if label.pop().is_none() {
            break;
        }
        label.push('~');
    }
    label
}
