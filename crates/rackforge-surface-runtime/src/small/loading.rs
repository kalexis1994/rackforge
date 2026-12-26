//! Animation is sampled by the display host. Painting and polling the menu
//! never advance a task or mutate the shared LITTLE spinner.
use super::{Body, SmallScreen, SoftKey, Viewport};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loading {
    pub label: String,
    pub detail: String,
    pub(super) phase: usize,
}

impl Loading {
    pub(super) const STEPS: usize = 12;
    pub(super) fn screen(
        viewport: Viewport,
        title: &str,
        label: &str,
        detail: &str,
        can_leave: bool,
    ) -> SmallScreen {
        let mut keys = [SoftKey::Unavailable; 4];
        if can_leave {
            keys[3] = SoftKey::Back;
        }
        SmallScreen {
            viewport,
            title: title.into(),
            section: Default::default(),
            stage: None,
            feedback: None,
            keys,
            body: Body::Loading(Self {
                label: label.into(),
                detail: detail.into(),
                phase: 0,
            }),
        }
    }
}

impl SmallScreen {
    pub fn set_animation_time(&mut self, elapsed: Duration) {
        if let Body::Mixer(bank) = &mut self.body {
            bank.sample_demo(elapsed);
        }
        if let Body::Loading(loading) = &mut self.body {
            loading.phase = ((elapsed.as_millis() / 80) % Loading::STEPS as u128) as usize;
        }
    }
    pub fn is_animated(&self) -> bool {
        matches!(self.body, Body::Loading(_) | Body::Mixer(_))
            || matches!(&self.body, Body::Effects(frame) if frame.page == super::EffectPage::Compressor || (frame.page == super::EffectPage::Spectrum && !frame.spectrum.frozen))
            || matches!(&self.body, Body::Clips(frame) if frame.session.transport.running)
    }
}
