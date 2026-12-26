/// Native clock readings. Integer phase avoids invalidating identical frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transport {
    pub running: bool,
    pub tenths: u16,
    pub beats: u8,
    pub unit: u8,
    pub bar: u64,
    pub beat: u8,
    pub phase: u16,
}

impl Default for Transport {
    fn default() -> Self {
        Self {
            running: false,
            tenths: 1200,
            beats: 4,
            unit: 4,
            bar: 1,
            beat: 1,
            phase: 0,
        }
    }
}

impl Transport {
    pub(crate) fn tempo_label(tenths: u16) -> String {
        format!("{}.{}", tenths / 10, tenths % 10)
    }
}
