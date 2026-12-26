//! Each view shares the same time window, beat ruler and editing cursor.
use super::{Area, Canvas, Role};
use crate::small::{PatternFrame, PatternLens, pattern::STEP};

mod expression;
mod notes;

#[derive(Clone, Copy)]
struct Timeline {
    area: Area,
    start: u32,
    width_ticks: u32,
}

impl Timeline {
    fn x(self, tick: u32) -> usize {
        self.area.x
            + ((tick.saturating_sub(self.start).min(self.width_ticks) as usize * self.area.width)
                / self.width_ticks as usize)
    }
    fn column(self, offset: usize) -> (usize, usize) {
        let tick = self.start + offset as u32 * STEP;
        (self.x(tick), self.x(tick + STEP))
    }
}

impl Canvas {
    pub(super) fn pattern(&mut self, frame: &PatternFrame) {
        self.pattern_header(frame);
        let w = self.grid.width;
        let height = self.grid.body;
        let top = self.grid.top;
        let ruler = if height >= 56 {
            12
        } else if height >= 29 {
            5
        } else {
            0
        };
        let sidebar = match frame.lens {
            PatternLens::Piano => {
                if w >= 180 {
                    25
                } else {
                    12
                }
            }
            PatternLens::Steps => {
                if w >= 100 {
                    20
                } else {
                    0
                }
            }
            _ => {
                if w >= 156 {
                    22
                } else {
                    0
                }
            }
        };
        let area = Area {
            x: sidebar,
            y: top + ruler,
            width: w - sidebar,
            height: height - ruler - 1,
        };
        let timeline = Timeline {
            area,
            start: frame.first as u32 * STEP,
            width_ticks: frame.count as u32 * STEP,
        };
        for offset in 0..frame.count {
            let (x, end) = timeline.column(offset);
            let selected = frame.first + offset == frame.step;
            self.ink = if selected {
                Role::Track
            } else if (offset / 4) % 2 == 0 {
                Role::Face
            } else {
                Role::Strip
            };
            self.fill(x, area.y, end - x, area.height);
            if ruler > 0 {
                self.ink = if selected {
                    Role::Focus
                } else if offset % 4 == 0 {
                    Role::Label
                } else {
                    Role::Tick
                };
                if selected {
                    self.fill(x, area.y - 4, end - x - 1, 2);
                    self.fill(x + (end - x) / 2 - 1, area.y - 2, 2, 1);
                } else {
                    self.fill(x, area.y - 3, if offset % 4 == 0 { 2 } else { 1 }, 2);
                }
                if ruler == 12 && offset % 4 == 0 && (end - x) * 4 >= 24 {
                    self.text(x, top, &format!("{:02}", frame.first + offset + 1), 4, 1);
                }
            }
        }
        if ruler == 12 && sidebar >= 20 {
            self.ink = Role::Secondary;
            self.text(1, top, "ST", 2, 1);
        }
        match frame.lens {
            PatternLens::Steps => self.step_pads(timeline, frame),
            PatternLens::Piano => self.piano_roll(timeline, frame),
            PatternLens::Velocity => self.velocity_bars(timeline, frame),
            PatternLens::Automation => self.automation_curve(timeline, frame),
        }
        let (x, end) = timeline.column(frame.step - frame.first);
        self.ink = if frame.editing {
            Role::Value
        } else {
            Role::Focus
        };
        self.fill(x, top + height - 1, end - x - 1, 1);
    }

    fn pattern_header(&mut self, frame: &PatternFrame) {
        if self.context_width < self.grid.width {
            self.section_context(
                &format!("{} {}", frame.title, frame.step + 1),
                &frame.readout,
            );
            return;
        }
        let width = self.grid.width;
        let height = self.grid.top;
        let y = (height - 8) / 2;
        self.ink = Role::Strip;
        self.fill(0, 0, width, height);
        let step = if width >= 126 && frame.total <= 99 {
            format!("{:02}/{:02}", frame.step + 1, frame.total)
        } else {
            format!("{:02}", frame.step + 1)
        };
        let badge = step.len() * 6 + 4;
        self.ink = if frame.editing {
            Role::Value
        } else {
            Role::Focus
        };
        self.fill(0, 0, badge, height - 1);
        self.ink = Role::OnFocus;
        self.text(2, y, &step, step.len(), 1);
        self.ink = Role::Value;
        let readout_len = frame.readout.len().min((width - badge - 4) / 6);
        let right = width - readout_len * 6;
        self.text(right, y, &frame.readout, readout_len, 1);
        self.ink = Role::Label;
        let available = (right - badge - 3) / 6;
        let title = if frame.lens == PatternLens::Automation && frame.title == "AUTOMATION" {
            let target = frame
                .detail
                .strip_suffix(frame.curve.name())
                .unwrap_or(&frame.detail)
                .trim();
            let short = match frame.curve {
                crate::small::pattern::Curve::Hold => "HLD",
                crate::small::pattern::Curve::Linear => "LIN",
                crate::small::pattern::Curve::Smooth => "SMT",
            };
            if available >= frame.detail.chars().count() + 5 {
                format!("AUTO {}", frame.detail)
            } else if available >= frame.detail.chars().count() {
                frame.detail.clone()
            } else if available >= target.chars().count() + 4 {
                format!("{target} {short}")
            } else if available >= target.chars().count() {
                target.into()
            } else {
                "AUT".into()
            }
        } else if available >= frame.title.len() + 2 + frame.detail.chars().count() {
            format!("{}  {}", frame.title, frame.detail)
        } else if available >= frame.title.len() {
            frame.title.clone()
        } else {
            match frame.title.as_str() {
                "STEPS" => "STP",
                "PIANO" => "PNO",
                "VELOCITY" => "VEL",
                "CHANCE" => "PRB",
                "GATE" => "LEN",
                _ => "KEY",
            }
            .into()
        };
        self.text(badge + 2, y, &title, available, 1);
    }
}
