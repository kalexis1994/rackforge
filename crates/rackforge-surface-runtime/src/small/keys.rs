use super::{Boundary, Rgb, Role, rackforge_color};

#[derive(Clone, Copy)]
pub(super) enum ListNavigation {
    Circular,
    Bounded,
}

impl ListNavigation {
    /// The same neighbors drive the button legends and cursor movement.
    pub(super) fn neighbors(self, selected: usize, total: usize) -> [Option<usize>; 2] {
        if total < 2 || selected >= total {
            return [None, None];
        }
        match self {
            Self::Circular => [
                Some(if selected == 0 {
                    total - 1
                } else {
                    selected - 1
                }),
                Some((selected + 1) % total),
            ],
            Self::Bounded => [
                selected.checked_sub(1),
                (selected + 1 < total).then_some(selected + 1),
            ],
        }
    }
}

/// Intent and availability survive projection to a shorter legend or another palette.
/// Physical input still goes through the host's normal Menu::apply_input path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SoftKey {
    Menu,
    Confirm,
    Apply,
    AddNote,
    RemoveNote,
    Tools,
    View,
    Point,
    Play,
    Pause,
    Launch,
    Stop,
    Quantize(Boundary),
    Tempo,
    Slots,
    Mute(bool),
    Solo(bool),
    Pan,
    Power(bool),
    Freeze(bool),
    Mode,
    Band,
    Dry,
    ClearPeaks,
    Save,
    Discard,
    Delete,
    Cancel,
    Install,
    Retry,
    Previous,
    Next,
    Up,
    Down,
    Back,
    Edit,
    Trigger,
    Done,
    Decrease,
    Increase,
    Undo,
    Reset,
    DisabledUp,
    DisabledDown,
    DisabledPrevious,
    DisabledNext,
    DisabledDecrease,
    DisabledIncrease,
    Unavailable,
}

impl SoftKey {
    pub const BROWSE: [Self; 4] = [Self::Confirm, Self::Previous, Self::Next, Self::Back];
    pub const BROWSE_LIST: [Self; 4] = [Self::Confirm, Self::Up, Self::Down, Self::Back];
    pub const EDIT: [Self; 4] = [Self::Done, Self::Decrease, Self::Increase, Self::Undo];

    pub fn light(self) -> Rgb {
        if self.enabled() {
            rackforge_color(self.accent())
        } else {
            [0; 3]
        }
    }

    pub fn enabled(self) -> bool {
        !matches!(
            self,
            Self::Unavailable
                | Self::DisabledUp
                | Self::DisabledDown
                | Self::DisabledPrevious
                | Self::DisabledNext
                | Self::DisabledDecrease
                | Self::DisabledIncrease
        )
    }

    /// Apply the same bounds as the editor, keeping its original legends.
    pub(super) fn edit_limits(decrease: bool, increase: bool) -> [Self; 4] {
        let mut keys = Self::EDIT;
        if !decrease {
            keys[1] = Self::DisabledDecrease;
        }
        if !increase {
            keys[2] = Self::DisabledIncrease;
        }
        keys
    }

    pub(super) fn browse(total: usize) -> [Self; 4] {
        if total > 1 {
            return Self::BROWSE;
        }
        [
            Self::Confirm,
            Self::DisabledPrevious,
            Self::DisabledNext,
            Self::Back,
        ]
    }

    pub(super) fn list([previous, next]: [Option<usize>; 2]) -> [Self; 4] {
        let mut keys = Self::BROWSE_LIST;
        if previous.is_none() {
            keys[1] = Self::DisabledUp;
        }
        if next.is_none() {
            keys[2] = Self::DisabledDown;
        }
        keys
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Menu => "MENU",
            Self::Confirm => "OK",
            Self::Apply => "APPLY",
            Self::AddNote => "ADD",
            Self::RemoveNote => "CUT",
            Self::Tools => "TOOLS",
            Self::View => "VIEW",
            Self::Point => "POINT",
            Self::Play => "PLAY",
            Self::Pause => "PAUSE",
            Self::Launch => "LAUNCH",
            Self::Stop => "STOP",
            Self::Quantize(Boundary::Now) => "NOW",
            Self::Quantize(Boundary::Beat) => "BEAT",
            Self::Quantize(Boundary::Bar) => "BAR",
            Self::Tempo => "TEMPO",
            Self::Slots => "SLOTS",
            Self::Mute(false) => "MUTE",
            Self::Mute(true) => "UNMUTE",
            Self::Solo(false) => "SOLO",
            Self::Solo(true) => "UNSOLO",
            Self::Pan => "PAN",
            Self::Power(true) => "ON",
            Self::Power(false) => "OFF",
            Self::Freeze(false) => "HOLD",
            Self::Freeze(true) => "LIVE",
            Self::Mode => "MODE",
            Self::Band => "BAND",
            Self::Dry => "DRY",
            Self::ClearPeaks => "CLEAR",
            Self::Save => "SAVE",
            Self::Discard => "DISCARD",
            Self::Delete => "DELETE",
            Self::Cancel => "CANCEL",
            Self::Install => "INSTALL",
            Self::Retry => "RETRY",
            Self::Previous | Self::DisabledPrevious => "PREV",
            Self::Next | Self::DisabledNext => "NEXT",
            Self::Up | Self::DisabledUp => "UP",
            Self::Down | Self::DisabledDown => "DOWN",
            Self::Back => "BACK",
            Self::Edit => "EDIT",
            Self::Trigger => "FIRE",
            Self::Done => "DONE",
            Self::Decrease | Self::DisabledDecrease => "-",
            Self::Increase | Self::DisabledIncrease => "+",
            Self::Reset => "RESET",
            Self::Undo => "UNDO",
            Self::Unavailable => "--",
        }
    }

    pub fn accent(self) -> Role {
        match self {
            Self::AddNote | Self::Play | Self::Launch => Role::Active,
            Self::RemoveNote => Role::Cancel,
            Self::Tools => Role::Secondary,
            Self::Menu | Self::View => Role::Brand,
            Self::Point => Role::Edit,
            Self::Pause | Self::Quantize(_) => Role::Value,
            Self::Stop => Role::Cancel,
            Self::Tempo => Role::Edit,
            Self::Slots => Role::Brand,
            Self::Mute(true) => Role::Peak,
            Self::Solo(true) => Role::Value,
            Self::Mute(false) | Self::Solo(false) => Role::Secondary,
            Self::Pan => Role::Edit,
            Self::Power(true) | Self::Freeze(true) => Role::Active,
            Self::Power(false) => Role::Secondary,
            Self::Freeze(false) | Self::Band | Self::Mode => Role::Value,
            Self::Dry => Role::Cancel,
            Self::ClearPeaks => Role::Brand,
            Self::Apply | Self::Confirm | Self::Done | Self::Save => Role::Active,
            Self::Delete | Self::Discard => Role::Peak,
            Self::Retry | Self::Install => Role::Value,
            Self::Cancel => Role::Brand,
            Self::Edit => Role::Edit,
            Self::Trigger => Role::Peak,
            Self::Previous | Self::Next | Self::Up | Self::Down => Role::Brand,
            Self::Decrease | Self::Increase => Role::Value,
            Self::Back | Self::Undo | Self::Reset => Role::Cancel,
            Self::Unavailable => Role::Rule,
            Self::DisabledUp
            | Self::DisabledDown
            | Self::DisabledPrevious
            | Self::DisabledNext
            | Self::DisabledDecrease
            | Self::DisabledIncrease => Role::Disabled,
        }
    }

    /// Seven columns per row, with the most significant used bit at the left.
    pub(super) fn icon(self) -> [u8; 7] {
        match self {
            Self::Menu => [0, 127, 0, 127, 0, 127, 0],
            Self::Tools => [18, 127, 18, 0, 36, 127, 36],
            Self::View => [0, 119, 85, 119, 85, 119, 0],
            Self::Point => [0, 1, 2, 28, 28, 60, 64],
            Self::AddNote => [12, 10, 8, 8, 56, 120, 48],
            Self::RemoveNote => [34, 85, 34, 12, 18, 33, 0],
            Self::Play | Self::Launch => [32, 48, 60, 63, 60, 48, 32],
            Self::Pause => [0, 54, 54, 54, 54, 54, 0],
            Self::Stop => [0, 62, 62, 62, 62, 62, 0],
            Self::Slots => [0, 119, 119, 0, 119, 119, 0],
            Self::Quantize(_) => [0, 42, 127, 42, 127, 42, 0],
            Self::Tempo => [12, 10, 18, 21, 37, 34, 127],
            Self::Mute(_) => [0, 8, 26, 121, 26, 8, 0],
            Self::Solo(_) => [28, 34, 65, 65, 99, 99, 34],
            Self::Pan => [0, 8, 42, 127, 42, 8, 0],
            Self::Power(_) => [8, 42, 73, 73, 65, 34, 28],
            Self::Freeze(true) => [32, 48, 60, 63, 60, 48, 32],
            Self::Freeze(false) => [0, 54, 54, 54, 54, 54, 0],
            Self::Mode => [0, 96, 16, 8, 4, 3, 0],
            Self::Band => [8, 20, 20, 34, 65, 0, 127],
            Self::Dry => [0, 0, 0, 127, 0, 0, 0],
            Self::ClearPeaks => [28, 98, 65, 113, 1, 34, 28],
            Self::Apply | Self::Done | Self::Confirm => [0, 1, 3, 70, 108, 56, 16],
            Self::Save => [126, 82, 82, 127, 65, 93, 127],
            Self::Delete => [28, 127, 34, 42, 42, 34, 62],
            Self::Discard | Self::Cancel => [65, 34, 20, 8, 20, 34, 65],
            Self::Install => [8, 8, 42, 28, 8, 65, 127],
            Self::Previous | Self::DisabledPrevious => [4, 12, 24, 48, 24, 12, 4],
            Self::Next | Self::DisabledNext => [16, 24, 12, 6, 12, 24, 16],
            Self::Up | Self::DisabledUp => [0, 8, 28, 54, 99, 65, 0],
            Self::Down | Self::DisabledDown => [0, 65, 99, 54, 28, 8, 0],
            Self::Back => [0, 16, 49, 127, 48, 16, 0],
            Self::Edit => [3, 7, 14, 28, 56, 112, 96],
            Self::Trigger => [12, 24, 48, 126, 12, 24, 48],
            Self::Decrease | Self::DisabledDecrease => [0, 0, 0, 127, 0, 0, 0],
            Self::Increase | Self::DisabledIncrease => [8, 8, 8, 127, 8, 8, 8],
            Self::Undo => [16, 48, 126, 49, 17, 1, 30],
            Self::Reset | Self::Retry => [28, 98, 65, 113, 1, 34, 28],
            Self::Unavailable => [28, 34, 34, 127, 119, 119, 127],
        }
    }
}
