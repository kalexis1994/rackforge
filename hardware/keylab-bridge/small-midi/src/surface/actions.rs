//! Physical ownership is decided on press and lasts through release.
use super::{Colors, LAMPS, Profile};
use crate::performance_protocol::PAD_NOTES;
use anyhow::{Context, Result, ensure};
use rackforge_controller_api::small::{ActionColor, ActionLayout, ActionLights, PerformanceBatch};

const PROGRAM: usize = 6;
const PART: usize = 7;
const FIRST_PAD: usize = 28;
/// Decide on release so opening help never fires a short press first.
#[derive(Default)]
pub(crate) struct GuideButton {
    down: bool,
    pub(crate) held: bool,
}

impl GuideButton {
    fn tapped(&mut self, event: u8) -> bool {
        use crate::panel_protocol::{HOLD, RELEASE};
        match event & 0xc0 {
            0 => self.down = true,
            HOLD if self.down => self.held = true,
            RELEASE => {
                let tap = self.down && !self.held;
                *self = Self::default();
                return tap;
            }
            _ => {}
        }
        false
    }
}

#[derive(Default)]
pub(crate) struct Actions {
    guide: Option<usize>,
    program_button: GuideButton,
    pub(crate) open_programs: bool,
    pub(crate) program_light: rackforge_controller_api::small::ProgramLight,
    pub(crate) bank_button: GuideButton,
    pub(crate) layer_button: GuideButton,
    controls: Vec<usize>,
    lights: ActionLights,
    pending: Vec<u8>,
    captured: u8,
    hold_mask: u32,
    musical: u8,
    layer_cc: Option<u8>,
    alternate: bool,
    publish_layer: bool,
}
impl Actions {
    pub fn configure(&mut self, layout: &ActionLayout, layer: Option<u8>) -> Result<()> {
        let index = |id: &str| {
            LAMPS
                .iter()
                .position(|name| *name == id)
                .context("Unknown action input")
        };
        let guide = index(&layout.guide)?;
        ensure!(guide < 24 && guide != PART, "Invalid guide switch");
        self.guide = Some(guide);
        self.layer_cc = layer;
        self.hold_mask = layout.hold_mask();
        for control in &layout.controls {
            let i = index(&control.input)?;
            ensure!(
                !control.reports_hold || i >= FIRST_PAD,
                "Only pads report holds"
            );
            ensure!(
                i != PROGRAM && i != PART && !(24..FIRST_PAD).contains(&i),
                "Reserved action input"
            );
            self.controls.push(i);
        }
        Ok(())
    }
    pub fn present(&mut self, lights: ActionLights) {
        if self.lights.enabled != lights.enabled {
            self.pending.clear();
        }
        self.lights = lights;
    }
    fn slot(&self, i: usize) -> Option<u8> {
        self.controls
            .iter()
            .position(|&input| input == i)
            .map(|slot| slot as u8 + 1)
            .filter(|&slot| self.lights.accepts(slot))
    }
    pub fn switch(&mut self, profile: &Profile, event: u8) {
        let Some(i) = (event & 63).checked_sub(1).map(usize::from) else {
            return;
        };
        if i >= 24 || profile.reserved(i) {
            return;
        }
        if Some(i) == self.guide {
            if self.bank_button.tapped(event) {
                self.enqueue(0);
            }
        } else if i == PROGRAM {
            let held = self.program_button.held;
            let tapped = self.program_button.tapped(event);
            self.open_programs |= tapped || (!held && self.program_button.held);
        } else if i == PART && self.layer_cc.is_some() {
            if self.layer_button.tapped(event) {
                self.alternate = !self.alternate;
                self.publish_layer = true;
            }
        } else if event & 0xc0 == 0
            && let Some(slot) = self.slot(i)
        {
            self.enqueue(slot);
        }
    }
    fn enqueue(&mut self, slot: u8) {
        if self.pending.len() < rackforge_controller_api::small::MAX_GESTURES {
            self.pending.push(slot);
        }
    }
    pub fn finish(&mut self, controls: &mut Vec<[u8; 3]>) -> Vec<u8> {
        if let Some(cc) = self.layer_cc
            && self.publish_layer
        {
            self.publish_layer = false;
            controls.insert(0, [0xb0, cc, if self.alternate { 127 } else { 0 }]);
        }
        std::mem::take(&mut self.pending)
    }

    pub fn held_actions(&self) -> u32 {
        let mut held = 0;
        for pad in 0..PAD_NOTES.len() {
            if self.captured & (1 << pad) != 0
                && let Some(slot) = self.slot(FIRST_PAD + pad)
            {
                held |= 1 << (slot - 1);
            }
        }
        held & self.hold_mask
    }
    pub fn notes(&mut self, batch: &mut PerformanceBatch) {
        if batch.discontinuity {
            self.captured = 0;
            self.musical = 0;
            self.pending.clear();
        }
        batch.performance.retain(|&[status, note, velocity]| {
            if !matches!(status, 0x99 | 0x89) {
                return true;
            }
            let Some(pad) = PAD_NOTES.iter().position(|&n| n == note) else {
                return true;
            };
            let bit = 1 << pad;
            if status == 0x89 || velocity == 0 {
                let pass = self.captured & bit == 0;
                self.captured &= !bit;
                self.musical &= !bit;
                return pass;
            }
            if self.captured & bit != 0 {
                return false;
            }
            if self.musical & bit == 0
                && let Some(slot) = self.slot(FIRST_PAD + pad)
            {
                self.captured |= bit;
                self.enqueue(slot);
                return false;
            }
            self.musical |= bit;
            true
        });
    }
    pub fn illuminate(&self, profile: &Profile, colors: &mut Colors) {
        if let Some(i) = self.guide
            && !profile.reserved(i)
            && self.lights.enabled != 0
        {
            colors[i] = [0, 34, 63];
        }
        if self.layer_cc.is_some() && !profile.reserved(PART) {
            colors[PART] = if self.alternate {
                [48, 12, 63]
            } else {
                [0, 9, 15]
            };
        }
        for (slot, &lamp) in self.controls.iter().enumerate() {
            if self.lights.enabled & (1 << slot) != 0
                && (lamp >= FIRST_PAD || !profile.reserved(lamp))
            {
                colors[lamp] = action_color(
                    self.lights.colors[slot],
                    self.lights.active & (1 << slot) != 0,
                    self.lights.focus as usize == slot + 1,
                );
            }
        }
        if !profile.reserved(PROGRAM) {
            use rackforge_controller_api::small::ProgramLight;
            match self.program_light {
                ProgramLight::Browsing => colors[PROGRAM] = [0, 52, 63],
                ProgramLight::Available => colors[PROGRAM] = [0, 7, 10],
                _ => {}
            }
        }
    }
}

/// Hue identifies a family, brightness shows state, and the cursor lifts
/// the selected control without changing the state of the instrument.
fn action_color(family: ActionColor, active: bool, focused: bool) -> [u8; 3] {
    let rgb: [u8; 3] = match family {
        ActionColor::Green => [0, 63, 24],
        ActionColor::Cyan => [0, 52, 63],
        ActionColor::Amber => [63, 25, 0],
        ActionColor::Violet => [46, 6, 63],
        ActionColor::Blue => [5, 13, 63],
        ActionColor::Red => [63, 2, 5],
        ActionColor::White => [63; 3],
        ActionColor::Off => [0; 3],
    };
    rgb.map(|c| match (active, focused) {
        (false, false) => c / 8,
        (false, true) => c / 3,
        (true, false) => c,
        (true, true) => c + (63 - c) / 4,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel_protocol::{HOLD, INHERIT, LAMP_COUNT, RELEASE};
    fn setup() -> Actions {
        Actions {
            guide: Some(1),
            controls: vec![28, 8],
            layer_cc: Some(115),
            ..Default::default()
        }
    }

    #[test]
    fn program_light_follows_navigation_without_a_plugin_slot() {
        use rackforge_controller_api::small::ProgramLight;
        let profile = Profile::default();
        let mut actions = setup();
        for (state, expected) in [
            (ProgramLight::Off, INHERIT),
            (ProgramLight::Available, [0, 7, 10]),
            (ProgramLight::Browsing, [0, 52, 63]),
            (ProgramLight::Available, [0, 7, 10]),
        ] {
            actions.program_light = state;
            let mut colors = profile.colors(0, 0);
            actions.illuminate(&profile, &mut colors);
            assert_eq!(colors[PROGRAM], expected);
            assert!(actions.slot(PROGRAM).is_none());
        }
    }

    #[test]
    fn program_opens_once_per_press_and_never_sends_a_plugin_action() {
        let mut actions = setup();
        let profile = Profile::default();
        for events in [
            vec![7, 7 | RELEASE],
            vec![7, 7 | HOLD, 7 | HOLD, 7 | RELEASE],
        ] {
            let mut opens = 0;
            for event in events {
                actions.switch(&profile, event);
                opens += usize::from(std::mem::take(&mut actions.open_programs));
            }
            assert_eq!(opens, 1);
            assert!(actions.pending.is_empty());
        }
    }

    #[test]
    fn layer_help_does_not_switch_banks_or_publish_a_layer_change() {
        let mut actions = setup();
        let profile = Profile::default();
        let mut cc = vec![];
        for alternate in [false, true] {
            actions.switch(&profile, 8);
            assert!(actions.finish(&mut cc).is_empty());
            actions.switch(&profile, 8 | HOLD);
            assert!(actions.layer_button.held);
            assert!(!actions.bank_button.held);
            actions.switch(&profile, 8 | RELEASE);
            assert!(!actions.layer_button.held);
            assert_eq!(actions.alternate, alternate);
            assert!(actions.finish(&mut cc).is_empty());
            assert!(cc.is_empty());
            actions.switch(&profile, 8);
            actions.switch(&profile, 8 | RELEASE);
            actions.finish(&mut cc);
            assert_eq!(cc, [[176, 115, if alternate { 0 } else { 127 }]]);
            cc.clear();
        }
    }

    #[test]
    fn help_is_momentary_and_a_short_release_alone_changes_bank() {
        let mut actions = setup();
        let profile = Profile::default();
        actions.switch(&profile, 2);
        assert!(actions.pending.is_empty());
        actions.switch(&profile, HOLD | 2);
        assert!(actions.bank_button.held);
        actions.switch(&profile, RELEASE | 2);
        assert!(!actions.bank_button.held);
        assert!(actions.pending.is_empty());
        actions.switch(&profile, 2);
        actions.switch(&profile, RELEASE | 2);
        actions.switch(&profile, RELEASE | 2);
        assert_eq!(actions.pending, [0]);
    }

    #[test]
    fn live_reserves_dark_pads_and_lights_transport_from_host_state() {
        let mut actions = setup();
        actions.controls = vec![28, 29, 21, 20, 22, 23];
        let mut lights = ActionLights {
            enabled: 63,
            active: 5,
            ..Default::default()
        };
        lights.colors[..6].copy_from_slice(&[
            ActionColor::Green,
            ActionColor::Off,
            ActionColor::Green,
            ActionColor::White,
            ActionColor::Red,
            ActionColor::Violet,
        ]);
        actions.present(ActionLights::decode(lights.encode(), 6).unwrap());
        let mut colors = [INHERIT; LAMP_COUNT];
        let profile = Profile::default();
        actions.illuminate(&profile, &mut colors);
        assert_eq!(colors[28], [0, 63, 24]);
        assert_eq!(colors[29], [0; 3]);
        assert_eq!(colors[21], [0, 63, 24]);
        assert_eq!(colors[22], [7, 0, 0]);
        let mut batch = PerformanceBatch {
            performance: vec![[0x99, 41, 90], [0x89, 41, 0], [0x90, 41, 90]],
            ..Default::default()
        };
        actions.notes(&mut batch);
        assert_eq!(batch.performance, [[0x90, 41, 90]]);
        actions.switch(&profile, 22);
        actions.switch(&profile, 22 | RELEASE);
        assert_eq!(actions.finish(&mut vec![]), [2, 3]);
    }

    #[test]
    fn pads_keep_their_original_owner_across_guide_changes() {
        let mut actions = setup();
        let key = [0x90, 40, 104];
        let press = [0x99, 40, 90];
        let release = [0x89, 40, 0];
        let mut batch = PerformanceBatch {
            performance: vec![press],
            ..Default::default()
        };
        actions.notes(&mut batch);
        assert_eq!(batch.performance, [press]);
        actions.present(ActionLights {
            enabled: 1,
            active: 0,
            ..Default::default()
        });
        batch.performance = vec![release, press, key, [0x99, 41, 35]];
        actions.notes(&mut batch);
        assert_eq!(batch.performance, [release, key, [0x99, 41, 35]]);
        assert_eq!(actions.finish(&mut vec![]), [1]);
        actions.present(Default::default());
        batch.performance = vec![release, press, release];
        actions.notes(&mut batch);
        assert_eq!(batch.performance, [press, release]);
    }

    #[test]
    fn held_slot_follows_pad_ownership_until_release_or_discontinuity() {
        let mut actions = Actions {
            controls: vec![FIRST_PAD + 1, FIRST_PAD],
            hold_mask: 2,
            ..setup()
        };
        actions.present(ActionLights {
            enabled: 3,
            ..Default::default()
        });
        let mut batch = PerformanceBatch::default();
        let note = PAD_NOTES[0];
        for (message, held) in [
            ([0x99, note, 100], 2),
            ([0x99, PAD_NOTES[1], 100], 2),
            ([0x99, note, 0], 0),
            ([0x99, note, 100], 2),
            ([0x89, note, 64], 0),
            ([0x99, note, 100], 2),
        ] {
            batch.performance = vec![message];
            actions.notes(&mut batch);
            assert!(batch.performance.is_empty());
            assert_eq!(actions.held_actions(), held);
        }
        batch.discontinuity = true;
        actions.notes(&mut batch);
        assert_eq!(actions.held_actions(), 0);
        assert!(actions.finish(&mut vec![]).is_empty());
    }

    #[test]
    fn operator_lights_are_independent_of_voice_mode_and_modulation() {
        let profile = Profile::parse(include_str!("../../surface.txt")).unwrap();
        let mut actions = Actions {
            controls: (28..36).chain([8, 9]).collect(),
            ..setup()
        };
        let mut lights = ActionLights {
            enabled: 0x3ff,
            active: 0x3ff,
            ..Default::default()
        };
        lights.colors[..6].fill(ActionColor::Cyan);
        lights.colors[6..10].copy_from_slice(&[
            ActionColor::Amber,
            ActionColor::Violet,
            ActionColor::Green,
            ActionColor::Blue,
        ]);
        for operator in 0..6 {
            lights.active = 0x3ff ^ (1 << operator);
            actions.present(lights);
            let mut colors = profile.colors(0, 0);
            actions.illuminate(&profile, &mut colors);
            for (index, &rgb) in colors[28..34].iter().enumerate() {
                assert_eq!(
                    rgb,
                    if index == operator {
                        [0, 6, 7]
                    } else {
                        [0, 52, 63]
                    }
                );
            }
            assert_eq!(colors[34..36], [[63, 25, 0], [46, 6, 63]]);
            assert_eq!(colors[8..10], [[0, 63, 24], [5, 13, 63]]);
            assert_eq!(colors[PART], [0, 9, 15]);
            assert_eq!(colors[20..28], [INHERIT; 8]);
        }
    }

    #[test]
    fn part_replaces_register_colors_without_retriggering_a_held_pad() {
        let profile = Profile::parse(include_str!("../../surface.txt")).unwrap();
        let mut actions = Actions {
            controls: (28..36).chain([8, 9]).collect(),
            ..setup()
        };
        let mut lights = ActionLights {
            enabled: 0x3ff,
            active: 1,
            ..Default::default()
        };
        lights.colors[0] = ActionColor::Cyan;
        actions.present(lights);
        let press = [0x99, 40, 90];
        let release = [0x89, 40, 0];
        let mut batch = PerformanceBatch {
            performance: vec![press],
            ..Default::default()
        };
        actions.notes(&mut batch);
        assert_eq!(actions.finish(&mut vec![]), [1]);
        assert!(batch.performance.is_empty());
        for (value, color, active, pad, part) in [
            (127, ActionColor::Green, 0, [0, 7, 3], [48, 12, 63]),
            (0, ActionColor::Cyan, 1, [0, 52, 63], [0, 9, 15]),
        ] {
            actions.switch(&profile, PART as u8 + 1);
            actions.switch(&profile, (PART as u8 + 1) | RELEASE);
            lights.colors[0] = color;
            lights.active = active;
            actions.present(lights);
            let mut colors = profile.colors(0, 0);
            actions.illuminate(&profile, &mut colors);
            assert_eq!(colors[28], pad);
            assert_eq!(colors[PART], part);
            assert_eq!(colors[20..28], [INHERIT; 8]);
            batch.performance = vec![press];
            actions.notes(&mut batch);
            let mut controls = vec![];
            assert!(actions.finish(&mut controls).is_empty());
            assert_eq!(controls, [[0xb0, 115, value]]);
        }
        batch.performance = vec![release];
        actions.notes(&mut batch);
        assert!(batch.performance.is_empty());
    }

    #[test]
    fn cycling_filter_and_voice_colors_leave_the_chorus_and_part_unchanged() {
        let profile = Profile::parse(include_str!("../../surface.txt")).unwrap();
        let mut actions = Actions {
            controls: (28..36).chain([8, 9]).collect(),
            ..setup()
        };
        let mut lights = ActionLights {
            enabled: 0x3ff,
            active: 1 << 2,
            ..Default::default()
        };
        lights.colors[2..4].fill(ActionColor::Violet);
        for (filter, voices, pad_rgb, chord_rgb) in [
            (ActionColor::Blue, ActionColor::Red, [5, 13, 63], [63, 2, 5]),
            (ActionColor::Green, ActionColor::Green, [0, 7, 3], [0, 7, 3]),
            (
                ActionColor::Amber,
                ActionColor::Violet,
                [63, 25, 0],
                [46, 6, 63],
            ),
        ] {
            lights.colors[7] = filter;
            lights.colors[9] = voices;
            lights.active = (1 << 2)
                | if filter == ActionColor::Green {
                    0
                } else {
                    (1 << 7) | (1 << 9)
                };
            actions.present(lights);
            let mut colors = profile.colors(0, 0);
            actions.illuminate(&profile, &mut colors);
            assert_eq!(colors[35], pad_rgb);
            assert_eq!(colors[9], chord_rgb);
            assert_eq!(colors[30..32], [[46, 6, 63], [5, 0, 7]]);
            assert_eq!(colors[PART], [0, 9, 15]);
            assert_eq!(colors[20..28], [INHERIT; 8]);
        }
    }

    #[test]
    fn synth_waves_stack_and_filter_routes_keep_their_own_lamps() {
        let profile = Profile::parse(include_str!("../../surface.txt")).unwrap();
        let mut actions = Actions {
            controls: (28..36).chain([8, 9]).collect(),
            ..setup()
        };
        let mut lights = ActionLights {
            enabled: 0x3ff,
            ..Default::default()
        };
        lights.colors[..2].fill(ActionColor::Cyan);
        lights.colors[2..5].fill(ActionColor::Amber);
        lights.colors[5..7].fill(ActionColor::Violet);
        lights.colors[7..10].fill(ActionColor::Green);
        let mut previous = profile.colors(0, 0);
        actions.present(lights);
        actions.illuminate(&profile, &mut previous);
        for slot in (0..10).chain((0..10).rev()) {
            lights.active ^= 1 << slot;
            actions.present(lights);
            let mut current = profile.colors(0, 0);
            actions.illuminate(&profile, &mut current);
            for lamp in 0..LAMP_COUNT {
                assert_eq!(
                    previous[lamp] != current[lamp],
                    lamp == actions.controls[slot]
                );
            }
            previous = current;
        }
    }

    #[test]
    fn tines_panel_changes_the_effect_row_without_touching_bell_or_transport() {
        let profile = Profile::parse(include_str!("../../surface.txt")).unwrap();
        let mut actions = Actions {
            controls: (28..36).chain([8, 9]).collect(),
            ..setup()
        };
        let mut lights = ActionLights {
            enabled: 0x3ff,
            active: (1 << 1) | (1 << 6),
            ..Default::default()
        };
        lights.colors[..4].fill(ActionColor::Cyan);
        lights.colors[4..9].fill(ActionColor::Amber);
        lights.colors[9] = ActionColor::Green;
        let mut colors = profile.colors(0, 0);
        actions.present(lights);
        actions.illuminate(&profile, &mut colors);
        assert_eq!(colors[29], [0, 52, 63]);
        assert_eq!(colors[34], [63, 25, 0]);
        let passive = colors;
        lights.colors[4..10].fill(ActionColor::Violet);
        lights.active = (1 << 1) | (1 << 5) | (1 << 8) | (1 << 9);
        actions.present(lights);
        actions.illuminate(&profile, &mut colors);
        assert_eq!(colors[..8], passive[..8]);
        assert_eq!(colors[10..32], passive[10..32]);
        assert_eq!(colors[8..10], [[46, 6, 63]; 2]);
        assert_eq!(colors[33], [46, 6, 63]);
        assert_eq!(colors[34], [5, 0, 7]);
        actions.switch(&profile, 8);
        actions.switch(&profile, 8 | RELEASE);
        lights.colors[..4].fill(ActionColor::Amber);
        lights.colors[4..8].fill(ActionColor::Green);
        lights.colors[9] = ActionColor::Green;
        actions.present(lights);
        actions.illuminate(&profile, &mut colors);
        assert_eq!(colors[PART], [48, 12, 63]);
        assert_eq!(colors[29], [63, 25, 0]);
        assert_eq!(colors[33], [0, 63, 24]);
        assert_eq!(colors[20..28], [INHERIT; 8]);
    }

    #[test]
    fn electric_piano_part_changes_pad_families_but_keeps_tremolo_and_cabinet_switches() {
        let profile = Profile::parse(include_str!("../../surface.txt")).unwrap();
        let mut actions = Actions {
            controls: (28..36).chain([8, 9]).collect(),
            ..setup()
        };
        // 200A Original has tremolo at 50%, direct output and volume at 80%.
        let mut lights = ActionLights {
            enabled: 0x3ff,
            active: (1 << 2) | (1 << 4) | (1 << 8),
            ..Default::default()
        };
        lights.colors[..4].fill(ActionColor::Cyan);
        lights.colors[4..8].fill(ActionColor::Amber);
        lights.colors[8..10].copy_from_slice(&[ActionColor::Cyan, ActionColor::Amber]);
        actions.present(lights);
        let mut colors = profile.colors(0, 0);
        actions.illuminate(&profile, &mut colors);
        assert_eq!(colors[30], [0, 52, 63]);
        assert_eq!(colors[32], [63, 25, 0]);
        assert_eq!(colors[8..10], [[0, 52, 63], [7, 3, 0]]);
        let before = colors;
        actions.switch(&profile, 8);
        actions.switch(&profile, 8 | RELEASE);
        lights.colors[..4].fill(ActionColor::Green);
        lights.colors[4..8].fill(ActionColor::Cyan);
        lights.active = (1 << 2) | (1 << 8);
        actions.present(lights);
        actions.illuminate(&profile, &mut colors);
        assert_eq!(colors[PART], [48, 12, 63]);
        assert_eq!(colors[8..28], before[8..28]);
        assert_eq!(colors[30], [0, 63, 24]);
        assert_eq!(colors[32..36], [[0, 6, 7]; 4]);
    }

    #[test]
    fn piano_families_share_one_bright_selection_each_and_part_is_independent() {
        let profile = Profile::parse(include_str!("../../surface.txt")).unwrap();
        let mut actions = Actions {
            controls: (28..36).chain([8, 9]).collect(),
            ..setup()
        };
        let mut lights = ActionLights {
            enabled: 0x3ff,
            active: (1 << 1) | (1 << 6) | (1 << 8),
            ..Default::default()
        };
        lights.colors[..4].fill(ActionColor::Amber);
        lights.colors[4..8].fill(ActionColor::Cyan);
        lights.colors[8..10].fill(ActionColor::Violet);
        actions.present(lights);
        let mut colors = profile.colors(0, 0);
        actions.illuminate(&profile, &mut colors);
        assert_eq!(colors[29], [63, 25, 0]);
        assert_eq!(colors[34], [0, 52, 63]);
        assert_eq!(colors[8], [46, 6, 63]);
        assert_eq!(colors[9], [5, 0, 7]);
        assert_eq!(colors[PART], [0, 9, 15]);
        assert_eq!(colors[20..28], [INHERIT; 8]);
        let previous = colors;
        actions.switch(&profile, 8);
        actions.switch(&profile, 8 | RELEASE);
        actions.illuminate(&profile, &mut colors);
        assert_eq!(colors[PART], [48, 12, 63]);
        assert_eq!(colors[8..], previous[8..]);
    }

    #[test]
    fn repeated_percussion_changes_only_update_pad_five() {
        let profile = Profile::parse(include_str!("../../surface.txt")).unwrap();
        let mut actions = Actions {
            controls: (28..36).chain([8, 9]).collect(),
            ..setup()
        };
        let mut lights = ActionLights {
            enabled: 0x3ff,
            active: 0xe5,
            focus: 5,
            ..Default::default()
        };
        lights.colors[..4].copy_from_slice(&[
            ActionColor::White,
            ActionColor::Red,
            ActionColor::Blue,
            ActionColor::Violet,
        ]);
        lights.colors[4..8].fill(ActionColor::Amber);
        lights.colors[8..10].fill(ActionColor::Violet);
        let mut previous = None;
        for tick in 0..64 {
            actions.present(lights);
            let mut colors = profile.colors(tick, 0);
            actions.illuminate(&profile, &mut colors);
            assert_eq!(colors[28], [63; 3]);
            assert_eq!(colors[30], [5, 13, 63]);
            // The transport stays dark and the LCD buttons inherit SMALL.
            assert_eq!(colors[20..28], [INHERIT; 8]);
            if let Some(before) = previous {
                let changed: Vec<_> = colors
                    .iter()
                    .zip(before)
                    .enumerate()
                    .filter_map(|(i, (now, old))| (*now != old).then_some(i))
                    .collect();
                assert_eq!(changed, [32]);
            }
            previous = Some(colors);
            lights.active ^= 1 << 4;
        }
    }

    #[test]
    fn switch_edges_are_distinct_and_personal_chords_win() {
        let mut actions = setup();
        let profile = Profile::parse("tap bank+play = previous").unwrap();
        for edge in [2, 8, 8 | RELEASE, 9] {
            actions.switch(&profile, edge);
        }
        let mut cc = vec![];
        assert!(actions.finish(&mut cc).is_empty());
        assert_eq!(cc, [[176, 115, 127]]);
        actions.present(ActionLights {
            enabled: 3,
            active: 1,
            ..Default::default()
        });
        let mut colors = [INHERIT; LAMP_COUNT];
        actions.illuminate(&profile, &mut colors);
        assert_eq!(colors[28], [0, 63, 24]);
        assert_eq!(colors[8], [0, 7, 3]);
        assert_eq!(colors[7], [48, 12, 63]);
        let profile = Profile::default();
        for edge in [9, 9 | RELEASE, 2, 2 | RELEASE, 8, 8 | RELEASE] {
            actions.switch(&profile, edge);
        }
        assert_eq!(actions.finish(&mut cc), [2, 0]);
        assert_eq!(cc[0], [176, 115, 0]);
    }
}
