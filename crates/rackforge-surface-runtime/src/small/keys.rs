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
    Reset,
    Unavailable,
}

impl SoftKey {
    pub const BROWSE: [Self; 4] = [Self::Confirm, Self::Previous, Self::Next, Self::Back];
    pub const EDIT: [Self; 4] = [Self::Done, Self::Decrease, Self::Increase, Self::Undo];

    pub fn enabled(self) -> bool {
        self != Self::Unavailable
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Confirm => "OK",
            Self::Previous => "PREV",
            Self::Next => "NEXT",
            Self::Back => "BACK",
            Self::Edit => "EDIT",
            Self::Trigger => "FIRE",
            Self::Done => "DONE",
            Self::Decrease => "-",
            Self::Increase => "+",
            Self::Reset => "RESET",
            Self::Undo => "UNDO",
            Self::Unavailable => "--",
        }
    }

    pub fn accent(self) -> Role {
        match self {
            Self::Confirm | Self::Done => Role::Active,
            Self::Edit => Role::Edit,
            Self::Trigger => Role::Peak,
            Self::Previous | Self::Next => Role::Brand,
            Self::Decrease | Self::Increase => Role::Value,
            Self::Back | Self::Undo | Self::Reset => Role::Cancel,
            Self::Unavailable => Role::Rule,
        }
    }

    /// Seven columns per row, with the most significant used bit at the left.
    pub(super) fn icon(self) -> [u8; 7] {
        match self {
            Self::Done | Self::Confirm => [0, 1, 3, 70, 108, 56, 16],
            Self::Previous => [4, 12, 24, 48, 24, 12, 4],
            Self::Next => [16, 24, 12, 6, 12, 24, 16],
            Self::Back => [0, 16, 49, 127, 48, 16, 0],
            Self::Edit => [3, 7, 14, 28, 56, 112, 96],
            Self::Trigger => [12, 24, 48, 126, 12, 24, 48],
            Self::Decrease => [0, 0, 0, 127, 0, 0, 0],
            Self::Increase => [8, 8, 8, 127, 8, 8, 8],
            Self::Undo => [16, 48, 126, 49, 17, 1, 30],
            Self::Reset => [28, 98, 65, 113, 1, 34, 28],
            Self::Unavailable => [28, 34, 34, 127, 119, 119, 127],
        }
    }
}
