//! A connection-local, read-only view over the currently routed physical controls.
use super::{
    Control, PluginInterface, Row, SmallScreen, SoftKey, Viewport, controls::parameter_widget,
};
use crate::{Input, Menu, little_parameter_display};
use rackforge_controller_api::small::ControlGroup;
use rackforge_session_api::RackForgeParameterValue;

#[derive(Clone, Copy, Default)]
pub struct LayerCursor {
    position: usize,
}

#[derive(Clone, Copy)]
pub enum LayerTarget {
    Parameter(u32),
    Master(RackForgeParameterValue),
    Unassigned,
}

/// Interleave physical rows by position. Shorter rows simply end.
fn ordered_controls(groups: &[ControlGroup]) -> impl Iterator<Item = (&ControlGroup, usize, u8)> {
    let width = groups
        .iter()
        .map(|group| group.controllers.len())
        .max()
        .unwrap_or(0);
    (0..width).flat_map(move |position| {
        groups.iter().filter_map(move |group| {
            group
                .controllers
                .get(position)
                .map(|&cc| (group, position, cc))
        })
    })
}

impl LayerCursor {
    pub fn follow(&mut self, groups: &[ControlGroup], messages: &[[u8; 3]]) {
        for &[status, cc, _] in messages.iter().rev() {
            if status == 0xb0
                && let Some(index) =
                    ordered_controls(groups).position(|(_, _, address)| address == cc)
            {
                self.position = index;
                return;
            }
        }
    }

    pub fn browse(&mut self, groups: &[ControlGroup], inputs: &[Input]) {
        let count = groups.iter().map(|g| g.controllers.len()).sum::<usize>();
        if count == 0 {
            self.position = 0;
            return;
        }
        self.position %= count;
        for &input in inputs {
            match input {
                Input::EncoderLeft | Input::Button2 => {
                    self.position = (self.position + count - 1) % count
                }
                Input::EncoderRight | Input::Button3 => self.position = (self.position + 1) % count,
                _ => {}
            }
        }
    }

    pub fn render(
        self,
        viewport: Viewport,
        groups: &[ControlGroup],
        alternate: bool,
        label: impl Fn(u8) -> (String, String),
    ) -> Option<SmallScreen> {
        let count = groups.iter().map(|g| g.controllers.len()).sum();
        let title = if alternate { "Part B" } else { "Part A" };
        let mut screen = viewport.list(title, self.position, count, |index| {
            let (group, position, cc) = ordered_controls(groups)
                .nth(index)
                .expect("visible control index");
            let (name, value) = label(cc);
            Row::new(format!("{}{} {}", group.prefix, position + 1, name)).value(value)
        })?;
        screen.keys = [
            SoftKey::Unavailable,
            SoftKey::Up,
            SoftKey::Down,
            SoftKey::Unavailable,
        ];
        Some(screen)
    }
}

impl Menu {
    pub fn layer_target_label(
        &self,
        instance: &str,
        ui: Option<&PluginInterface>,
        target: LayerTarget,
    ) -> (String, String) {
        let index = match target {
            LayerTarget::Parameter(index) => index,
            LayerTarget::Master(value) => return (value.label().into(), value.display_value()),
            LayerTarget::Unassigned => return ("Unassigned".into(), String::new()),
        };
        let parameter = self
            .plugin_parameter_schema
            .as_ref()
            .filter(|_| {
                self.active_plugin_instance_id.as_deref() == Some(instance)
                    && self.parameter_target.is_none()
            })
            .and_then(|schema| {
                schema
                    .parameters
                    .iter()
                    .find(|p| p.index == index)
                    .map(|p| (schema, p))
            });
        let Some((schema, parameter)) = parameter else {
            return ("Unavailable".into(), String::new());
        };
        let value = self.plugin_parameter_value(parameter);
        let mut control = Control {
            name: parameter.name.clone(),
            value: little_parameter_display(parameter, value, schema.display_decimals),
            widget: parameter_widget(parameter, value),
            action: SoftKey::Unavailable,
        };
        if let Some(page) = ui.and_then(|ui| ui.page(&parameter.page)) {
            page.present(parameter, value, &mut control);
        }
        (control.name, control.value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::small::{Body, PixelFormat};
    fn groups() -> [ControlGroup; 2] {
        [
            ControlGroup {
                label: "Faders".into(),
                prefix: "F".into(),
                controllers: (105..=113).collect(),
            },
            ControlGroup {
                label: "Knobs".into(),
                prefix: "K".into(),
                controllers: (96..=104).collect(),
            },
        ]
    }

    #[test]
    fn encoder_alone_visits_all_eighteen_controls_in_physical_pairs() {
        let groups = groups();
        for alternate in [false, true] {
            let mut cursor = LayerCursor::default();
            for position in 0..18 {
                let screen = cursor
                    .render(Viewport::KEYLAB, &groups, alternate, |cc| {
                        (format!("CC{cc}"), "25%".into())
                    })
                    .unwrap();
                let Body::List {
                    ref rows,
                    first,
                    selected,
                    total,
                } = screen.body
                else {
                    panic!("expected one list")
                };
                assert_eq!((total, selected), (18, position));
                let (prefix, base) = if position % 2 == 0 {
                    ("F", 105)
                } else {
                    ("K", 96)
                };
                assert_eq!(
                    rows[selected - first].label,
                    format!("{prefix}{} CC{}", position / 2 + 1, base + position / 2)
                );
                if position == 0 {
                    assert_eq!(rows[0].label, "F1 CC105");
                    assert_eq!(rows[1].label, "K1 CC96");
                }
                assert_eq!(
                    screen.keys,
                    [
                        SoftKey::Unavailable,
                        SoftKey::Up,
                        SoftKey::Down,
                        SoftKey::Unavailable
                    ]
                );
                assert_eq!(screen.artwork().encode(PixelFormat::MonoPages).len(), 1024);
                cursor.browse(&groups, &[Input::EncoderPress, Input::Button1]);
                assert_eq!(cursor.position, position);
                cursor.browse(&groups, &[Input::EncoderRight]);
            }
            assert_eq!(cursor.position, 0);
            cursor.browse(&groups, &[Input::EncoderLeft]);
            assert_eq!(cursor.position, 17);
        }
    }

    #[test]
    fn physical_focus_and_scroll_share_a_cursor_even_for_unequal_groups() {
        let mut groups = groups();
        groups[0].controllers.truncate(2);
        let mut cursor = LayerCursor::default();
        cursor.follow(
            &groups,
            &[
                [0xb0, 105, 33],
                [0xb0, 104, 1],
                [0xb0, 115, 127],
                [0xe0, 5, 0],
            ],
        );
        assert_eq!(cursor.position, 10);
        cursor.browse(&groups, &[Input::Button3]);
        assert_eq!(cursor.position, 0);
        cursor.follow(&groups, &[[0xb0, 106, 3]]);
        assert_eq!(cursor.position, 2);
        cursor.browse(&groups, &[Input::Button2]);
        assert_eq!(cursor.position, 1);
        for (w, h) in [(64, 32), (128, 64), (240, 128), (480, 272)] {
            let screen = cursor
                .render(Viewport::new(w, h).unwrap(), &groups, false, |cc| {
                    (format!("CC{cc}"), "8".into())
                })
                .unwrap();
            assert!(screen.description().contains("K1 CC96"));
            assert_eq!(
                screen.artwork().encode(PixelFormat::MonoPages).len(),
                w * h / 8
            );
        }
    }
}
