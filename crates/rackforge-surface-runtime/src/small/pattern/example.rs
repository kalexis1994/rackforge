use super::*;
use rackforge_performance_api::{FollowAction, ParameterLockSpec, PatternId, PatternView};

pub(super) fn empty(id: PatternId, name: String) -> PatternDefinition {
    PatternDefinition {
        id,
        name,
        length_ticks: STEP * 16,
        root_key: 60,
        swing_percent: 50,
        view: PatternView::Melodic,
        follow_after: 0,
        follow_action: FollowAction::None,
        notes: vec![],
    }
}

impl PatternEditor {
    pub(in crate::small) fn example() -> Self {
        let mut pattern = empty(
            PatternId::new("pattern.gallery").unwrap(),
            "Afterglow".into(),
        );
        let phrase = [
            (0, 60, 2, 115),
            (2, 67, 1, 74),
            (3, 63, 1, 85),
            (4, 70, 2, 104),
            (6, 67, 1, 62),
            (7, 65, 1, 86),
            (8, 63, 3, 121),
            (11, 60, 1, 55),
            (12, 65, 2, 99),
            (14, 67, 1, 76),
            (15, 63, 1, 91),
        ];
        for (step, key, length, velocity) in phrase {
            let value = match step {
                0 => Some(0.22),
                4 => Some(12.0),
                7 => Some(0.85),
                12 => Some(6.5),
                15 => Some(0.35),
                _ => None,
            };
            pattern.notes.push(PatternNoteSpec {
                tick: step * STEP,
                key,
                duration_ticks: STEP * length,
                velocity,
                probability: 100,
                condition: Default::default(),
                channel: 0,
                locks: value
                    .map(|value| ParameterLockSpec {
                        parameter: 0,
                        value,
                    })
                    .into_iter()
                    .collect(),
            });
        }
        let schema: ParameterSchema =
            serde_json::from_str(include_str!("../gallery.json")).unwrap();
        let mut editor = Self::new(pattern, Some(&schema)).unwrap();
        editor.draft.step = 4;
        editor
    }
}
