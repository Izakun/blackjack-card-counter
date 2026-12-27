//! Menu « Tables » : enregistrer les zones et les places d'une table sous un nom, et les rappeler.

use eframe::egui::containers::menu::{MenuButton, MenuConfig};
use eframe::egui::{self, RichText};

use crate::app::ScreenLiveApp;
use crate::lang::{fill, tr};
use crate::settings::SavedTable;
use crate::ui::theme::MUTED;

/// Ce qui est demandé dans le menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Action {
    /// Rappeler la table de ce rang.
    Use(usize),
    /// L'oublier.
    Delete(usize),
    /// Enregistrer la configuration en cours sous le nom saisi.
    Save,
}

impl ScreenLiveApp {
    pub(crate) fn tables_menu(&mut self, ui: &mut egui::Ui) {
        let config = MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let mut action = None;
        let current = self.settings.current_table();
        let (button, _) = MenuButton::new(tr().tables).config(config).ui(ui, |ui| {
            action = tables_content(ui, &self.settings.tables, current, &mut self.table_name);
            if matches!(action, Some(Action::Use(_))) {
                ui.close();
            }
        });
        button.on_hover_text(tr().tables_tip);
        match action {
            Some(Action::Use(i)) => self.use_table(i),
            Some(Action::Delete(i)) => {
                let gone = self.settings.tables.remove(i);
                self.notify(fill(tr().table_deleted, &[&gone.name]));
            }
            Some(Action::Save) => self.save_table(),
            None => {}
        }
    }
}

/// La liste des tables, puis de quoi enregistrer la configuration en cours.
pub(crate) fn tables_content(
    ui: &mut egui::Ui,
    tables: &[SavedTable],
    current: Option<usize>,
    name: &mut String,
) -> Option<Action> {
    let mut action = None;
    ui.set_width(300.0);
    if tables.is_empty() {
        ui.label(RichText::new(tr().no_table).color(MUTED));
    }
    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
        for (i, table) in tables.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(tr().delete).clicked() {
                        action = Some(Action::Delete(i));
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let label = egui::Button::selectable(current == Some(i), &table.name).truncate();
                        if ui.add(label).on_hover_text(summary(table)).clicked() {
                            action = Some(Action::Use(i));
                        }
                    });
                });
            });
        }
    });
    ui.separator();
    ui.label(tr().save_current);
    ui.horizontal(|ui| {
        let known = tables.iter().any(|t| t.is_named(name));
        let label = if known { tr().replace } else { tr().save };
        let field = ui.add(
            egui::TextEdit::singleline(name)
                .hint_text(tr().table_hint)
                .char_limit(40)
                .desired_width(185.0),
        );
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let ready = !name.trim().is_empty();
        if ui.add_enabled(ready, egui::Button::new(label)).clicked() || entered && ready {
            action = Some(Action::Save);
        }
    });
    ui.label(RichText::new(tr().table_contents).small().color(MUTED));
    action
}

/// « Zone 1232×286, croupier, 7 slots, 8 jeux ».
fn summary(table: &SavedTable) -> String {
    let mut parts = vec![table.zone.map_or_else(
        || tr().whole_screen.to_owned(),
        |z| fill(tr().zone_size, &[&z.width, &z.height]),
    )];
    if table.dealer_zone.is_some() {
        parts.push(tr().dealer.to_lowercase());
    }
    if !table.slots.is_empty() {
        parts.push(fill(tr().n_slots, &[&table.slots.len()]));
    }
    parts.push(fill(tr().n_decks, &[&table.decks]));
    parts.join(", ")
}
