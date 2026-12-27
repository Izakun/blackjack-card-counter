//! Barre d'outils : quoi regarder, tracé de zone, reconnaissance ; les réglages secondaires sont dans un menu.

use eframe::egui::containers::menu::{MenuButton, MenuConfig};
use eframe::egui::{self, Color32, RichText};
use screen_capture::{Monitor, Region};

use crate::app::ScreenLiveApp;
use crate::lang::{Lang, fill, tr};
use crate::settings::{BET_RANGE, Cut, DECKS_RANGE, FPS_RANGE, Source};
use crate::sound;
use crate::ui::theme::{ACCENT, MUTED};

impl ScreenLiveApp {
    pub(crate) fn toolbar(&mut self, ui: &mut egui::Ui) {
        // Fenêtre étroite : libellés courts, et les actions rares passent dans le menu Réglages.
        let compact = ui.available_width() < 1620.0;
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if !compact {
                ui.label(RichText::new(tr().watch).color(MUTED));
            }
            let picker = match ui.available_width() {
                ..700.0 => 90.0,
                _ if compact => 190.0,
                _ => 250.0,
            };
            self.source_picker(ui, picker);
            self.monitor_map(ui);
            self.trace_buttons(ui, compact);
            self.tables_menu(ui);
            ui.separator();
            let label = if compact {
                tr().cards_short
            } else {
                tr().cards_long
            };
            let detect = ui
                .selectable_label(self.settings.detect_cards, label)
                .on_hover_text(tr().cards_tip);
            if detect.clicked() {
                self.settings.detect_cards = !self.settings.detect_cards;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.settings_menu(ui, compact);
                if !compact {
                    if ui
                        .button(tr().fullscreen)
                        .on_hover_text(tr().fullscreen_tip)
                        .clicked()
                    {
                        self.toggle_fullscreen(ui.ctx());
                    }
                    let snapshot = ui.button(tr().snapshot).on_hover_text(tr().snapshot_tip);
                    if snapshot.clicked() {
                        self.save_snapshot();
                    }
                    ui.toggle_value(&mut self.trainer.open, tr().training)
                        .on_hover_text(tr().training_tip);
                }
                let label = if self.paused { tr().resume } else { tr().pause };
                if ui
                    .add(egui::Button::new(label).selected(self.paused))
                    .on_hover_text(tr().space)
                    .clicked()
                {
                    self.paused = !self.paused;
                }
            });
        });
        ui.add_space(6.0);
    }

    fn trace_buttons(&mut self, ui: &mut egui::Ui, compact: bool) {
        for (dealer, long, short, tip) in [
            (false, tr().zone_long, tr().zone_short, tr().zone_tip),
            (true, tr().dealer_zone, tr().dealer, tr().dealer_zone_tip),
        ] {
            let active = self.tracing.is_some_and(|t| t.dealer == dealer);
            let button = ui
                .selectable_label(active, if compact { short } else { long })
                .on_hover_text(tip);
            if button.clicked() {
                if active {
                    self.tracing = None;
                } else {
                    self.start_tracing(dealer);
                }
            }
        }
        let placing = self.placing.is_some();
        let label = match (placing, compact) {
            (true, _) => tr().done,
            (false, true) => tr().slots_short,
            (false, false) => tr().slots_long,
        };
        if ui
            .selectable_label(placing, label)
            .on_hover_text(tr().slots_tip)
            .clicked()
        {
            if placing {
                self.finish_placing();
            } else {
                self.start_placing();
            }
        }
    }

    /// Réglages secondaires, rangés dans un menu.
    fn settings_menu(&mut self, ui: &mut egui::Ui, compact: bool) {
        // Il reste ouvert pendant qu'on règle ; un clic ailleurs le ferme.
        let config = MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let height = ui.ctx().content_rect().height() - 90.0;
        MenuButton::new(tr().settings).config(config).ui(ui, |ui| {
            ui.set_min_width(310.0);
            egui::ScrollArea::vertical()
                .max_height(height)
                .min_scrolled_height(height)
                .show(ui, |ui| self.settings_content(ui, compact));
        });
    }

    fn settings_content(&mut self, ui: &mut egui::Ui, compact: bool) {
        if compact {
            if ui.button(tr().training).clicked() {
                self.trainer.open = true;
                ui.close();
            }
            if ui.button(tr().snapshot).clicked() {
                self.save_snapshot();
                ui.close();
            }
            if ui.button(format!("{} (F11)", tr().fullscreen)).clicked() {
                self.toggle_fullscreen(ui.ctx());
                ui.close();
            }
            ui.separator();
        }
        self.language_picker(ui);
        ui.separator();
        ui.label(RichText::new(tr().capture).heading());
        ui.horizontal(|ui| {
            ui.label(tr().fps);
            ui.add(egui::Slider::new(&mut self.settings.fps, FPS_RANGE));
        });
        ui.checkbox(&mut self.settings.show_cursor, tr().show_cursor);
        ui.checkbox(&mut self.settings.show_zone_frame, tr().zone_frame);
        ui.separator();
        ui.label(RichText::new(tr().blackjack).heading());
        self.blackjack_settings(ui);
        ui.separator();
        ui.label(RichText::new(tr().recognition).heading());
        ui.checkbox(&mut self.settings.precise, tr().precise)
            .on_hover_text(tr().precise_tip);
        ui.checkbox(&mut self.settings.gpu, tr().gpu)
            .on_hover_text(tr().gpu_tip);
        ui.separator();
        ui.label(RichText::new(tr().window).heading());
        ui.checkbox(&mut self.settings.always_on_top, tr().on_top);
        ui.checkbox(
            &mut self.settings.hide_from_capture,
            if cfg!(windows) {
                tr().hide_windows
            } else {
                tr().hide_linux
            },
        )
        .on_hover_text(if cfg!(windows) {
            tr().hide_windows_tip
        } else {
            tr().hide_linux_tip
        });
        ui.separator();
        if ui.button(tr().reload_screens).clicked() {
            self.refresh_monitors();
            ui.close();
        }
    }

    /// Langue de l'interface, chacune sous son propre nom.
    fn language_picker(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new(tr().language).heading());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for lang in Lang::ALL {
                if ui
                    .selectable_label(Lang::current() == lang, lang.name())
                    .clicked()
                {
                    self.settings.language = Some(lang);
                    lang.select();
                }
            }
        });
    }

    /// Sabot, signal et mises.
    fn blackjack_settings(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(tr().decks);
            ui.add(egui::Slider::new(&mut self.settings.decks, DECKS_RANGE));
        });
        ui.horizontal(|ui| {
            ui.label(tr().cut_card);
            for (cut, text) in [
                (Cut::Half, tr().cut_half),
                (Cut::ThreeQuarters, tr().cut_three_quarters),
            ] {
                ui.selectable_value(&mut self.settings.cut, cut, text);
            }
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.settings.hot_sound, tr().hot_sound)
                .on_hover_text(tr().hot_sound_tip);
            if ui.small_button(tr().listen).clicked() {
                sound::play_hot();
            }
        });
        ui.horizontal(|ui| {
            ui.label(tr().bet_base);
            ui.add(
                egui::DragValue::new(&mut self.settings.bet_base)
                    .range(BET_RANGE)
                    .suffix(" €"),
            );
            ui.label(tr().bet_max);
            let range = self.settings.bet_base..=*BET_RANGE.end();
            ui.add(
                egui::DragValue::new(&mut self.settings.bet_max)
                    .range(range)
                    .suffix(" €"),
            );
        });
    }

    /// Liste des sources : chaque écran, puis la zone tracée.
    fn source_picker(&mut self, ui: &mut egui::Ui, width: f32) {
        let current = self.settings.source;
        let selected = match current {
            Some(Source::Zone) => self
                .settings
                .zone
                .map_or_else(|| tr().zone_short.to_owned(), |z| zone_label(&z)),
            Some(Source::Monitor { id }) => self
                .monitors
                .iter()
                .enumerate()
                .find(|(_, m)| m.id == id)
                .map_or_else(|| tr().screen_unplugged.to_owned(), |(i, m)| monitor_label(i, m)),
            None => tr().choose.to_owned(),
        };
        // Fenêtre très étroite : « Écran 1 » suffit.
        let selected = match selected.split_once([',', '(']) {
            Some((short, _)) if width < 100.0 => short.trim().to_owned(),
            _ => selected,
        };
        let mut choice = None;
        egui::ComboBox::from_id_salt("source")
            .width(width)
            .selected_text(selected)
            .show_ui(ui, |ui| {
                for (i, m) in self.monitors.iter().enumerate() {
                    let source = Source::Monitor { id: m.id };
                    if ui
                        .selectable_label(current == Some(source), monitor_label(i, m))
                        .clicked()
                    {
                        choice = Some(source);
                    }
                }
                if let Some(zone) = self.settings.zone {
                    ui.separator();
                    if ui
                        .selectable_label(current == Some(Source::Zone), zone_label(&zone))
                        .clicked()
                    {
                        choice = Some(Source::Zone);
                    }
                }
            });
        if let Some(source) = choice {
            self.set_source(source);
        }
    }

    /// Petite carte des écrans, numérotés comme dans la liste ; un clic choisit l'écran.
    fn monitor_map(&mut self, ui: &mut egui::Ui) {
        if self.monitors.len() < 2 {
            return;
        }
        let Some(bounds) = self.monitors.iter().map(|m| m.area).reduce(|a, b| {
            Region::from_corners(
                a.x.min(b.x),
                a.y.min(b.y),
                a.right().max(b.right()),
                a.bottom().max(b.bottom()),
            )
        }) else {
            return;
        };
        let height = 28.0;
        let scale = (height / bounds.height.max(1) as f32).min(110.0 / bounds.width.max(1) as f32);
        let size = egui::vec2(bounds.width as f32 * scale, bounds.height as f32 * scale);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        let painter = ui.painter_at(rect.expand(1.0));
        let current = self.source_region();
        let hover = response.hover_pos();
        let mut clicked = None;
        for (i, m) in self.monitors.iter().enumerate() {
            let r = egui::Rect::from_min_size(
                rect.min
                    + egui::vec2(
                        (m.area.x - bounds.x) as f32 * scale,
                        (m.area.y - bounds.y) as f32 * scale,
                    ),
                egui::vec2(m.area.width as f32 * scale, m.area.height as f32 * scale),
            )
            .shrink(1.0);
            let active = current.is_some_and(|c| c.best_monitor(std::slice::from_ref(m)).is_some());
            let hovered = hover.is_some_and(|p| r.contains(p));
            let fill = match (active, hovered) {
                (true, _) => ACCENT.linear_multiply(0.7),
                (false, true) => Color32::from_rgb(70, 98, 89),
                (false, false) => Color32::from_rgb(47, 68, 61),
            };
            painter.rect_filled(r, 3.0, fill);
            painter.text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                (i + 1).to_string(),
                egui::FontId::proportional(11.0),
                Color32::WHITE,
            );
            if response.clicked() && response.interact_pointer_pos().is_some_and(|p| r.contains(p)) {
                clicked = Some(m.id);
            }
        }
        response.on_hover_text(tr().screens_tip);
        if let Some(id) = clicked {
            self.set_source(Source::Monitor { id });
        }
    }
}

/// « Écran 2 (principal), 1920×1080 ».
fn monitor_label(index: usize, m: &Monitor) -> String {
    let primary = if m.primary { tr().primary } else { "" };
    let name = fill(tr().screen, &[&(index + 1)]);
    format!("{name}{primary}, {}×{}", m.area.width, m.area.height)
}

/// « Zone 960×620 ».
fn zone_label(zone: &Region) -> String {
    fill(tr().zone_size, &[&zone.width, &zone.height])
}
