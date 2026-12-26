//! The selected action is the one that the host will execute on key 1 or
//! encoder press. The two choice chips are never independent input targets.
use super::{Body, SmallScreen, SoftKey, Viewport};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Question,
    Warning,
    Success,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Modal {
    pub severity: Severity,
    pub heading: String,
    pub detail: String,
    pub(super) choices: Option<[SoftKey; 2]>,
    pub(super) primary: SoftKey,
}

impl Modal {
    pub(super) fn decision(
        heading: &str,
        detail: &str,
        choices: [SoftKey; 2],
        selected: usize,
    ) -> Self {
        let severity = if choices.contains(&SoftKey::Delete) || choices.contains(&SoftKey::Install)
        {
            Severity::Warning
        } else {
            Severity::Question
        };
        Self {
            severity,
            heading: heading.into(),
            detail: detail.into(),
            primary: choices[selected],
            choices: Some(choices),
        }
    }

    pub(super) fn notice(
        severity: Severity,
        heading: &str,
        detail: &str,
        primary: SoftKey,
    ) -> Self {
        Self {
            severity,
            heading: heading.into(),
            detail: detail.into(),
            choices: None,
            primary,
        }
    }

    pub(super) fn screen(self, viewport: Viewport, title: &str) -> SmallScreen {
        let mut keys = [
            self.primary,
            SoftKey::Unavailable,
            SoftKey::Unavailable,
            SoftKey::Back,
        ];
        if self.choices.is_some() {
            keys[1] = SoftKey::Previous;
            keys[2] = SoftKey::Next;
        }
        SmallScreen {
            viewport,
            title: title.to_owned(),
            section: Default::default(),
            stage: None,
            feedback: None,
            body: Body::Modal(self),
            keys,
        }
    }

    pub(super) fn description(&self) -> String {
        let action = match self.choices {
            Some([a, b]) => format!(
                "{} or {}  selected {}",
                a.label(),
                b.label(),
                self.primary.label()
            ),
            None => self.primary.label().into(),
        };
        format!("{}  {}  {action}", self.heading, self.detail)
    }
}
