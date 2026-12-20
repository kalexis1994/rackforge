use super::Role;

/// Intent and availability survive projection to a shorter legend or another palette.
/// Physical input still goes through the host's normal Menu::apply_input path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SoftKey {
    Confirm,
    Previous,
    Next,
    Back,
    Edit,
    Trigger,
    Done,
    Decrease,
    Increase,
    Undo,
    Unavailable,
}

impl SoftKey {
    pub const BROWSE: [Self; 4] = [Self::Confirm, Self::Previous, Self::Next, Self::Back];
    pub const EDIT: [Self; 4] = [Self::Done, Self::Decrease, Self::Increase, Self::Undo];

    pub fn enabled(self) -> bool {
        self != Self::Unavailable
    }

    fn legends(self) -> (&'static str, &'static str, Role) {
        match self {
            Self::Confirm => ("OK", "OK", Role::Active),
            Self::Previous => ("PREV", "<", Role::Secondary),
            Self::Next => ("NEXT", ">", Role::Secondary),
            Self::Back => ("BACK", "X", Role::Cancel),
            Self::Edit => ("EDIT", "ED", Role::Edit),
            Self::Trigger => ("FIRE", "GO", Role::Edit),
            Self::Done => ("DONE", "OK", Role::Active),
            Self::Decrease => ("-", "-", Role::Secondary),
            Self::Increase => ("+", "+", Role::Secondary),
            Self::Undo => ("UNDO", "X", Role::Cancel),
            Self::Unavailable => ("--", "--", Role::Rule),
        }
    }

    pub fn label(self) -> &'static str {
        self.legends().0
    }
    pub(super) fn fit(self, width: usize) -> (&'static str, Role) {
        let (label, compact, role) = self.legends();
        (
            if label.len() * 6 + 2 <= width {
                label
            } else {
                compact
            },
            role,
        )
    }
}
