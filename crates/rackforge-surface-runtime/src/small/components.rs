//! The renderer consumes these presentation values without knowing about
//! plugin schemas, parameter IDs, or the host's editing state machine.
use super::{Body, SmallScreen, SoftKey, VelocityHandle, Viewport};
use rackforge_midi_api::velocity_curve::VelocityCurve;

/// A normalized physical position with stable equality for frame reuse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position(u16);

impl Position {
    pub fn from_fraction(value: f64) -> Self {
        Self((value.clamp(0.0, 1.0) * 1000.0).round() as u16)
    }

    pub fn at(self, extent: usize) -> usize {
        (extent * self.0 as usize + 500) / 1000
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Widget {
    Envelope(super::Envelope),
    Waveform(super::Waveform),
    Velocity {
        curve: VelocityCurve,
        handle: VelocityHandle,
    },
    KeyRange {
        low: u8,
        high: u8,
        cursor: u8,
        split: bool,
    },
    Pan {
        position: Position,
    },
    Knob {
        position: Position,
        origin: Position,
    },
    Fader {
        position: Position,
        origin: Position,
    },
    Toggle {
        on: bool,
    },
    Selector {
        selected: usize,
        count: usize,
    },
    Trigger,
    Meter {
        level: Position,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Control {
    pub name: String,
    pub value: String,
    pub widget: Widget,
    pub action: SoftKey,
}

/// One bank per screen. Absolute selection stays with the menu across resizes.
/// Only this window of the bank participates in paint invalidation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlPanel {
    pub(super) drawbars: Option<super::plugin_interface::Drawbars>,
    pub(super) portrait: Option<super::plugin_interface::Portrait>,
    pub(super) visible: Vec<Control>,
    pub(super) columns: usize,
    pub(super) selected: usize,
    pub(super) total: usize,
    pub(super) focus: usize,
    pub(super) editing: bool,
}

impl Viewport {
    /// Keep the encoder's absolute position when a diagram needs the whole body.
    pub(super) fn spotlight(
        self,
        title: impl Into<String>,
        control: Control,
        index: usize,
        total: usize,
        editing: bool,
    ) -> SmallScreen {
        let mut keys = if editing {
            SoftKey::EDIT
        } else {
            SoftKey::browse(total)
        };
        if !editing {
            keys[0] = control.action;
        }
        SmallScreen {
            section: Default::default(),
            stage: None,
            feedback: None,
            viewport: self,
            title: title.into(),
            keys,
            body: Body::Controls(ControlPanel {
                drawbars: None,
                portrait: None,
                visible: vec![control],
                columns: 1,
                selected: index,
                total,
                focus: 0,
                editing,
            }),
        }
    }
}

impl ControlPanel {
    pub fn new(
        viewport: Viewport,
        total: usize,
        selected: usize,
        editing: bool,
        control: impl Fn(usize) -> Control,
    ) -> Option<Self> {
        if selected >= total {
            return None;
        }
        let grid = viewport.layout();
        // Keep two lines of type and at least 15 pixels of instrument height.
        let columns = (grid.width / 58).clamp(1, 4);
        let row_height = if viewport.spacious() { 46 } else { 49 };
        let rows = (grid.body / row_height).clamp(1, 2);
        let capacity = if editing || grid.body < 36 {
            1
        } else {
            columns * rows
        };
        let first = selected / capacity * capacity;
        let count = (total - first).min(capacity);
        let row_count = count.div_ceil(columns);
        let visible = (first..first + count).map(control).collect();
        Some(Self {
            drawbars: None,
            portrait: None,
            visible,
            columns: count.div_ceil(row_count),
            selected,
            total,
            focus: selected - first,
            editing,
        })
    }

    pub fn focused(&self) -> &Control {
        &self.visible[self.focus]
    }
    pub fn controls(&self) -> &[Control] {
        &self.visible
    }
    pub fn editing(&self) -> bool {
        self.editing
    }

    pub(super) fn description(&self) -> String {
        let control = self.focused();
        let detail = match control.widget {
            Widget::Velocity { curve, handle } => {
                let (input, output) = handle.coordinates(curve);
                format!("  MIDI {input} to {output}")
            }
            Widget::KeyRange {
                low, high, cursor, ..
            } => format!("  MIDI {cursor}  range {low} to {high}"),
            _ => String::new(),
        };
        if self.editing {
            format!("{}  {}{detail}", control.name, control.value)
        } else {
            let availability = if control.action.enabled() {
                ""
            } else {
                "  read only"
            };
            format!(
                "{} of {}  {}  {}{}{detail}",
                self.selected + 1,
                self.total,
                control.name,
                control.value,
                availability
            )
        }
    }
}
