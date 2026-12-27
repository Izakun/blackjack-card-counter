//! Barre d'état : état de la capture à gauche, cadence à droite.

use eframe::egui::{self, Color32, RichText};

use crate::app::ScreenLiveApp;
use crate::detection::DetectionState;
use crate::lang::{self, fill, tr};
use crate::ui::theme::{ACCENT, ERROR, MUTED, UNSURE};

impl ScreenLiveApp {
    pub(crate) fn status_bar(&self, ui: &mut egui::Ui) {
        let stats = self.capture.stats();
        let detection_error = match (self.settings.detect_cards, self.detection.state()) {
            (true, DetectionState::Failed(reason)) => Some(reason),
            _ => None,
        };
        let (dot, text): (Color32, String) = if let Some(error) = &stats.error {
            (ERROR, fill(tr().capture_failed, &[error]))
        } else if let Some(reason) = detection_error {
            (ERROR, fill(tr().recognition_failed, &[&reason]))
        } else if self.paused {
            (UNSURE, tr().paused_hint.to_owned())
        } else if self.tracing.is_some() {
            (UNSURE, tr().trace_hint.to_owned())
        } else if let Some(slots) = &self.placing {
            (UNSURE, fill(tr().place_hint, &[&(slots.len() + 1)]))
        } else if let Some(region) = self.source_region() {
            (ACCENT, fill(tr().live, &[&lang::region(&region)]))
        } else {
            (MUTED, tr().no_source.to_owned())
        };
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), 4.0, dot);
            ui.label(RichText::new(text).color(MUTED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(tr().shortcuts).small().color(MUTED));
                ui.separator();
                ui.label(RichText::new(fill(tr().rate, &[&stats.fps.round()])).color(MUTED));
            });
        });
        ui.add_space(3.0);
    }
}
