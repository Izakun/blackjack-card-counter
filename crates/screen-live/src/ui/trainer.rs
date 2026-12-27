//! Fenêtre d'entraînement à la stratégie de base.

use card_vision::CardLabel;
use eframe::egui::{self, RichText};

use crate::lang::{card_name, fill, tr};
use crate::strategy::{Move, Trainer};
use crate::ui::suit::paint_chip;
use crate::ui::theme::{ERROR, MUTED, SURE, bold};

/// Hauteur des cartes.
const CARD: f32 = 96.0;

impl Trainer {
    pub(crate) fn show(&mut self, ctx: &egui::Context) {
        let mut open = self.open;
        egui::Window::new(tr().training)
            .id(egui::Id::unique("entrainement"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                ui.set_width(350.0);
                self.content(ui);
            });
        self.open = open;
    }

    fn content(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            cards(ui, tr().dealer_shows, &[self.question.dealer]);
            ui.add_space(24.0);
            cards(ui, tr().your_hand, &self.question.hand);
        });
        ui.add_space(8.0);
        let answer = self.question.answer();
        ui.horizontal(|ui| {
            for choice in Move::ALL {
                // Après la réponse, le bon coup reste allumé.
                let button = egui::Button::new(choice.name())
                    .min_size(egui::vec2(81.0, 34.0))
                    .selected(self.chosen.is_some() && choice == answer);
                let possible = choice != Move::Split || self.question.is_pair();
                if ui
                    .add_enabled(possible && self.chosen.is_none(), button)
                    .clicked()
                {
                    self.play(choice);
                }
            }
        });
        ui.add_space(4.0);
        if let Some(chosen) = self.chosen {
            let (color, verdict) = if chosen == answer {
                (SURE, tr().well_done)
            } else {
                (ERROR, tr().missed)
            };
            ui.label(RichText::new(verdict).font(bold(20.0)).color(color));
            ui.label(fill(
                tr().answer,
                &[&self.question.text(), &answer.name().to_lowercase()],
            ));
            if ui.button(tr().next_hand).clicked() {
                self.next();
            }
        } else {
            ui.label(RichText::new(tr().what_do).font(bold(20.0)));
            ui.label(RichText::new(tr().comes_back).color(MUTED));
            // Même hauteur qu'avec le bouton : la fenêtre ne saute pas.
            ui.add_space(ui.spacing().interact_size.y);
        }
        ui.separator();
        ui.label(
            RichText::new(match self.played {
                0 => tr().rules.to_owned(),
                n => fill(tr().score, &[&self.good, &n, &(self.good * 100 / n)]),
            })
            .small()
            .color(MUTED),
        );
    }
}

/// Un titre et des cartes dessous.
fn cards(ui: &mut egui::Ui, title: &str, cards: &[CardLabel]) {
    ui.vertical(|ui| {
        ui.label(RichText::new(title).color(MUTED));
        ui.horizontal(|ui| {
            for &label in cards {
                let size = egui::vec2(CARD * 0.72, CARD);
                let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
                paint_chip(ui.painter(), rect, label, None);
                response.on_hover_text(card_name(label));
            }
        });
    });
}
