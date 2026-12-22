//! Ordered musical events are distinct from parameter snapshots and display gestures.
use super::FrameReply;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum DriverMessage {
    Frame(FrameReply),
    Performance(PerformanceBatch),
}

#[derive(Debug, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PerformanceBatch {
    pub performance: Vec<[u8; 3]>,
    #[serde(default)]
    pub discontinuity: bool,
}

impl PerformanceBatch {
    pub fn validate(&self) -> Result<(), String> {
        if self.performance.len() > 128 || (self.performance.is_empty() && !self.discontinuity) {
            return Err("Invalid performance batch size".into());
        }
        for &[status, first, second] in &self.performance {
            let allowed = match status & 0xf0 {
                0x80 | 0x90 | 0xe0 => true,
                0xb0 => matches!(first, 1 | 64),
                _ => false,
            };
            if !allowed || first > 127 || second > 127 {
                return Err("Unexpected performance MIDI message".into());
            }
        }
        Ok(())
    }
}

#[test]
fn preserves_repeated_notes_and_rejects_unrelated_commands() {
    let mut batch = PerformanceBatch::default();
    assert!(batch.validate().is_err());
    batch.discontinuity = true;
    assert!(batch.validate().is_ok());
    batch.performance = vec![
        [0x90, 60, 32],
        [0x80, 60, 0],
        [0x90, 60, 98],
        [0x99, 36, 76],
        [0xb0, 64, 127],
        [0xe0, 0, 64],
    ];
    assert!(batch.validate().is_ok());
    for data in [
        [0xf0, 1, 2],
        [0xb0, 123, 0],
        [0xb0, 105, 32],
        [0x90, 128, 10],
        [0x99, 36, 128],
    ] {
        batch.performance.push(data);
        assert!(batch.validate().is_err());
        batch.performance.pop();
    }
    batch.performance = vec![[0x90, 60, 1]; 129];
    assert!(batch.validate().is_err());
}
