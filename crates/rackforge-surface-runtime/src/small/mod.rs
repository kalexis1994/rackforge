//! SMALL is a graphical projection of the host's current menu. It never
//! advances navigation, triggers commands or calls a plugin while painting.
mod clips;
#[cfg(test)]
mod component_tests;
mod components;
mod controls;
mod editor;
mod effects;
mod font;
mod gallery;
mod header;
mod home;
#[cfg(test)]
mod instrument_tests;
#[cfg(test)]
mod interaction_tests;
mod keys;
mod layer_guide;
pub use layer_guide::{LayerCursor, LayerTarget};
mod live;
pub use live::LivePads;
mod loading;
mod mixer;
mod modal;
mod output;
mod pattern;
mod pickup_example;
mod pixels;
mod play;
mod plugin_actions;
pub use plugin_actions::{ActionEdit, ActionGuide};
mod instrument_panel;
mod plugin_interface;
mod plugin_navigation;
mod program_card;
pub use plugin_navigation::PluginHome;
pub(crate) use plugin_navigation::PluginNavigation;
pub use program_card::ProgramCard;
mod program;
mod projection;
mod rack;
mod retained;
mod stage;
mod status;
#[cfg(test)]
mod status_tests;
mod symbols;
mod synthesis;
#[cfg(test)]
mod synthesis_tests;
#[cfg(test)]
mod tests;
mod velocity;
mod viewport;

pub use clips::{
    Boundary, ClipAction, ClipFrame, ClipLane, ClipLauncher, ClipSession, Transport, VARIATIONS,
};
pub use components::{Control, ControlPanel, Position, Widget};
pub use editor::TextField;
pub use effects::{EffectPage, EffectsFrame, EffectsPanel};
pub use gallery::ComponentGallery;
pub use header::{ControlFeedback, Section};
pub use home::HomeItem;
pub use keys::SoftKey;
pub use loading::Loading;
pub use mixer::{Mixer, MixerBank, MixerChannel};
pub use modal::{Modal, Severity};
pub use output::{Artwork, PixelFormat, Rgb, Role, rackforge_color};
pub use pattern::composer::CompositionFrame;
pub use pattern::{PatternEditor, PatternFrame, PatternLens, PatternWorkspace};
pub use play::{PlayCarousel, PlaySymbol};
pub use plugin_interface::{MAX_INTERFACE_BYTES, PluginInterface};
pub use retained::{Change, RetainedSurface};
pub use stage::{StageHeader, StageStrip};
pub use synthesis::{Envelope, Stage, Waveform};
pub use velocity::VelocityHandle;
pub use viewport::Viewport;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmallScreen {
    pub viewport: Viewport,
    pub title: String,
    pub section: Section,
    pub stage: Option<StageStrip>,
    pub feedback: Option<ControlFeedback>,
    pub body: Body,
    pub keys: [SoftKey; 4],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    Home(HomeItem),
    LiveHome {
        selected: usize,
    },
    Play(Box<PlayCarousel>),
    PluginHome(Box<PluginHome>),
    Program(Box<ProgramCard>),
    List {
        rows: Vec<Row>,
        first: usize,
        selected: usize,
        total: usize,
    },
    Controls(ControlPanel),
    Text(TextField),
    Clips(Box<ClipFrame>),
    Composition(CompositionFrame),
    Pattern(PatternFrame),
    Effects(Box<EffectsFrame>),
    Mixer(MixerBank),
    Modal(Modal),
    Loading(Loading),
    Message {
        first: String,
        second: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub illustration: Option<PlaySymbol>,
    pub label: String,
    pub value: String,
    pub active: bool,
}

impl Row {
    fn new(label: impl Into<String>) -> Self {
        Self {
            illustration: None,
            label: label.into(),
            value: String::new(),
            active: false,
        }
    }
    fn value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }
    fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }
}

impl Viewport {
    /// Only materialize rows in the scroll window, even for large program banks.
    fn list(
        self,
        title: impl Into<String>,
        selected: usize,
        total: usize,
        row: impl Fn(usize) -> Row,
    ) -> Option<SmallScreen> {
        if selected >= total {
            return None;
        }
        let capacity = self.visible_rows();
        let first = selected
            .saturating_sub(capacity / 2)
            .min(total.saturating_sub(capacity));
        let rows = (first..total.min(first + capacity)).map(row).collect();
        Some(SmallScreen {
            section: Default::default(),
            stage: None,
            feedback: None,
            viewport: self,
            title: title.into(),
            body: Body::List {
                rows,
                first,
                selected,
                total,
            },
            keys: SoftKey::list(keys::ListNavigation::Circular.neighbors(selected, total)),
        })
    }

    fn menu_with_details<const N: usize>(
        self,
        title: &str,
        selected: usize,
        labels: &[&str; N],
        details: &[&str; N],
    ) -> Option<SmallScreen> {
        if self.layout().width < 192 {
            return self.labels(title, selected, labels);
        }
        self.list(title, selected, N, |index| {
            Row::new(labels[index]).value(details[index])
        })
    }

    fn labels(self, title: &str, selected: usize, labels: &[&str]) -> Option<SmallScreen> {
        self.list(title, selected, labels.len(), |index| {
            Row::new(labels[index])
        })
    }
}

impl SmallScreen {
    pub fn description(&self) -> String {
        let content = self.page_description();
        match &self.stage {
            Some(stage) => format!("{}  {content}", stage.source.description()),
            None => content,
        }
    }

    fn page_description(&self) -> String {
        let body = match &self.body {
            Body::Play(carousel) => carousel.description(),
            Body::PluginHome(home) => home.description(),
            Body::Program(card) => card.description(),
            Body::LiveHome { selected } => {
                format!("{} of 3  {}", selected + 1, crate::LIVE_ITEMS[*selected])
            }
            Body::Home(item) => format!(
                "{} of {}  {}",
                *item as usize + 1,
                HomeItem::ALL.len(),
                item.label()
            ),
            Body::List {
                rows,
                first,
                selected,
                total,
            } => {
                let row = &rows[selected - first];
                format!(
                    "{} of {}  {}  {} {}",
                    selected + 1,
                    total,
                    row.label,
                    row.value,
                    if row.active { "active" } else { "" }
                )
            }
            Body::Controls(panel) => panel.description(),
            Body::Text(field) => field.description(),
            Body::Clips(frame) => frame.description(),
            Body::Composition(frame) => frame.description(),
            Body::Pattern(frame) => frame.description(),
            Body::Effects(frame) => frame.description(),
            Body::Mixer(bank) => bank.description(),
            Body::Modal(modal) => modal.description(),
            Body::Loading(loading) => format!("{}  {}", loading.label, loading.detail),
            Body::Message { first, second } => format!("{first}  {second}"),
        };
        if matches!(self.body, Body::Modal(_) | Body::Loading(_)) {
            return format!("{}  {}", self.title, body.trim());
        }
        let context = self
            .feedback
            .as_ref()
            .map(|feedback| format!("  {}", feedback.description()))
            .unwrap_or_default();
        format!("{}  {}{context}", self.title, body.trim())
    }
}
