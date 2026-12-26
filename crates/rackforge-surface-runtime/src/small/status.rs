//! All decisions and busy states originate in the shared menu. Keep this
//! projection independent from the wording and width of LITTLE's lines.
use super::{Loading, Modal, Severity, SmallScreen, SoftKey, Viewport};
use crate::{Menu, Page, PerformanceDraft, UpdatePhase};

impl Menu {
    pub(super) fn small_status(&self, viewport: Viewport) -> Option<SmallScreen> {
        if self.is_plugin_loading() {
            let name = self
                .play_plugins
                .iter()
                .find(|p| Some(&p.instance_id) == self.pending_plugin_instance_id.as_ref())
                .map_or("PLUGIN", |p| p.full_name.as_str());
            return Some(Loading::screen(
                viewport,
                "PLUGINS",
                "LOADING PLUGIN",
                name,
                false,
            ));
        }

        let notice = |title: &str, result: &Option<(bool, String)>| {
            let (success, detail) = result
                .as_ref()
                .map_or((false, "UNKNOWN RESULT"), |(success, text)| {
                    (*success, text.as_str())
                });
            let (severity, heading) = if success {
                (Severity::Success, "SUCCESS")
            } else {
                (Severity::Error, "ERROR")
            };
            Modal::notice(severity, heading, detail, SoftKey::Confirm).screen(viewport, title)
        };
        let save_choices = [SoftKey::Save, SoftKey::Discard];
        Some(match self.page {
            Page::PluginUnsavedChanges => {
                let name = self
                    .program_draft
                    .as_ref()
                    .map_or("", |draft| draft.name.as_str());
                Modal::decision(
                    "SAVE CHANGES?",
                    name,
                    save_choices,
                    self.unsaved_changes.selected(),
                )
                .screen(viewport, "PROGRAM")
            }
            Page::PerformanceUnsaved | Page::PerformanceDelete => {
                let title = match self.performance_draft.as_ref() {
                    Some(PerformanceDraft::Rack(_)) => "RACK",
                    Some(PerformanceDraft::Song(_)) => "SONG",
                    Some(PerformanceDraft::Setlist(_)) => "SETLIST",
                    None => "PERFORMANCE",
                };
                let name = self
                    .performance_draft
                    .as_ref()
                    .map_or("", PerformanceDraft::name);
                let (prompt, actions) = if self.page == Page::PerformanceDelete {
                    ("DELETE ITEM?", [SoftKey::Delete, SoftKey::Cancel])
                } else {
                    ("SAVE CHANGES?", save_choices)
                };
                Modal::decision(prompt, name, actions, self.performance_confirm.selected())
                    .screen(viewport, title)
            }
            Page::SystemUpdateConfirm => {
                let version = self
                    .software
                    .available
                    .as_ref()
                    .map_or("", |offer| offer.version.as_str());
                if self.software.can_install
                    && !version.is_empty()
                    && matches!(
                        self.software.phase,
                        UpdatePhase::Available | UpdatePhase::Ready
                    )
                {
                    Modal::decision(
                        "RESTART AUDIO?",
                        version,
                        [SoftKey::Cancel, SoftKey::Install],
                        self.update_confirm_index,
                    )
                    .screen(viewport, "INSTALL UPDATE")
                } else {
                    Modal::notice(
                        Severity::Warning,
                        "OFFER CHANGED",
                        "CHECK AGAIN",
                        SoftKey::Confirm,
                    )
                    .screen(viewport, "UPDATES")
                }
            }
            Page::PluginPresetResult => notice("PRESETS", &self.plugin_preset_result),
            Page::PerformanceResult => notice("PERFORMANCE", &self.performance_result),
            Page::AudioResult => notice("AUDIO", &self.audio_result),
            Page::SystemWifiResult => notice("WI-FI", &self.wifi_result),
            Page::AudioBusy
            | Page::SystemWifiBusy
            | Page::PluginPresetBusy
            | Page::PerformanceBusy => {
                let (title, spinner) = match self.page {
                    Page::AudioBusy => ("AUDIO", &self.audio_spinner),
                    Page::SystemWifiBusy => ("WI-FI", &self.wifi_spinner),
                    Page::PluginPresetBusy => ("PRESETS", &self.plugin_spinner),
                    _ => ("PERFORMANCE", &self.performance_spinner),
                };
                Loading::screen(viewport, title, spinner.label(), spinner.detail(), false)
            }
            Page::SystemUpdate => self.small_update_status(viewport)?,
            _ => return None,
        })
    }

    fn small_update_status(&self, viewport: Viewport) -> Option<SmallScreen> {
        let (label, detail) = match self.software.phase {
            UpdatePhase::Checking => ("CHECKING", "PLEASE WAIT"),
            UpdatePhase::Downloading => ("DOWNLOADING", "PLEASE WAIT"),
            UpdatePhase::Installing => ("INSTALLING", "AUDIO RESTARTING"),
            UpdatePhase::Recovering => ("RESTORING BACKUP", "PLEASE WAIT"),
            UpdatePhase::Failed | UpdatePhase::RecoveryFailed => {
                let heading = if self.software.phase == UpdatePhase::Failed {
                    "CHECK FAILED"
                } else {
                    "RECOVERY FAILED"
                };
                return Some(
                    Modal::notice(Severity::Error, heading, "PRESS TO RETRY", SoftKey::Retry)
                        .screen(viewport, "UPDATES"),
                );
            }
            _ => return None,
        };
        Some(Loading::screen(viewport, "UPDATES", label, detail, true))
    }
}
