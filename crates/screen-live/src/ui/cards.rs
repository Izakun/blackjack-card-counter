//! Panneau des cartes reconnues : l'état de la table reste en haut, les mains défilent dessous.

use std::time::Instant;

use card_vision::{Card, Hand, Holder};
use eframe::egui::{self, Align, Color32, FontId, Layout, RichText, Sense, Stroke, TextStyle};

use crate::advice::{Advice, advise, bet, hand_name, slot_of};
use crate::app::ScreenLiveApp;
use crate::blackjack::{Count, Heat, Total};
use crate::detection::{Detection, DetectionState};
use crate::lang::{card_name, decimal, fill, tr};
use crate::ui::preview::upload;
use crate::ui::suit::{card_row, card_tags, confidence_color, paint_chip};
use crate::ui::theme::{ACCENT, COLD, ERROR, HOT, LINE, MUTED, RAISED, STAGE, SURE, TEXT, UNSURE, bold};

/// Hauteur d'une carte en affichage normal.
const CARD: f32 = 64.0;
/// Affichage compact : largeurs réservées au nom et au total, de part et d'autre des cartes ; plus si la langue l'exige.
const NAME: f32 = 68.0;
const TOTAL: f32 = 70.0;

impl ScreenLiveApp {
    pub(crate) fn cards_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        let detection = self.detection_or_state(ui);
        if let Some(detection) = &detection {
            if !detection.hands.is_empty() || self.counter.lock().count().seen > 0 {
                self.count_view(ui);
            }
            self.advice_view(ui, detection);
            self.cards_header(ui, detection);
        }
        egui::ScrollArea::vertical()
            .id_salt("mains")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.dealer_view(ui);
                let Some(detection) = &detection else { return };
                self.hands_view(ui, detection);
                ui.add_space(8.0);
                egui::CollapsingHeader::new(RichText::new(tr().details).color(MUTED))
                    .id_salt("detail")
                    .show(ui, |ui| {
                        cards_details(ui, detection);
                        self.cards_footer(ui, detection);
                    });
                ui.add_space(8.0);
            });
    }

    /// Vignette de la zone du croupier, avec de quoi la retirer.
    fn dealer_view(&mut self, ui: &mut egui::Ui) {
        if self.settings.dealer_zone.is_none() {
            return;
        }
        split(
            ui,
            |ui| {
                ui.label(RichText::new(tr().dealer_zone).color(MUTED));
            },
            |ui| {
                if ui
                    .small_button(tr().remove)
                    .on_hover_text(tr().remove_tip)
                    .clicked()
                {
                    self.remove_dealer_zone();
                }
            },
        );
        if let Some(frame) = self.dealer_capture.latest() {
            let texture = upload(&mut self.dealer_texture, "croupier", ui.ctx(), &frame);
            let size = egui::vec2(frame.image.width() as f32, frame.image.height() as f32);
            let scale = (ui.available_width() / size.x).min(90.0 / size.y);
            ui.add(egui::Image::new((texture, size * scale)).corner_radius(6.0));
        }
        if let DetectionState::Failed(reason) = self.dealer_detection.state() {
            ui.label(RichText::new(reason).small().color(ERROR));
        } else if let Some(error) = self.dealer_capture.stats().error {
            ui.label(RichText::new(error).small().color(ERROR));
        }
        ui.add_space(8.0);
    }

    /// Table chaude, froide ou neutre, d'après les cartes déjà sorties du sabot.
    fn count_view(&mut self, ui: &mut egui::Ui) {
        let count = self.counter.lock().count();
        let decks = self.settings.decks;
        let per_deck = count.per_deck(decks);
        let (color, text) = match count.heat(decks) {
            Heat::Hot => (HOT, tr().hot),
            Heat::Neutral => (TEXT, tr().neutral),
            Heat::Cold => (COLD, tr().cold),
        };
        let cut = self.settings.cut.cards(decks);
        let left = (decks * 52).saturating_sub(count.seen);
        let help = fill(tr().count_help, &[&Count::THRESHOLD, &left, &decks]);
        split(
            ui,
            |ui| {
                ui.label(RichText::new(text).font(bold(22.0)).color(color));
            },
            |ui| {
                let value = decimal(&format!("{per_deck:+.1}"));
                ui.label(RichText::new(value).font(bold(22.0)).color(color))
                    .on_hover_text(&help);
            },
        );
        gauge(ui, per_deck, color).on_hover_text(&help);
        split(
            ui,
            |ui| {
                let text = fill(
                    tr().count_line,
                    &[&format_args!("{:+}", count.running), &count.seen, &cut],
                );
                ui.label(RichText::new(text).small().color(MUTED))
                    .on_hover_text(tr().count_tip);
            },
            |ui| {
                if ui
                    .small_button(tr().new_shoe)
                    .on_hover_text(tr().new_shoe_tip)
                    .clicked()
                {
                    self.detection.forget_cards();
                    self.dealer_detection.forget_cards();
                    self.counter.lock().reset();
                    self.notify(tr().new_shoe_done.to_owned());
                }
            },
        );
        let bet = bet(count, decks, self.settings.bet_base, self.settings.bet_max);
        split(
            ui,
            |ui| {
                ui.label(tr().next_bet);
            },
            |ui| {
                ui.label(RichText::new(format!("{bet} €")).font(bold(18.0)))
                    .on_hover_text(tr().next_bet_tip);
            },
        );
        if !self.paused && self.counter.lock().seems_over(cut, Instant::now()) {
            self.end_of_shoe(ui);
        }
        ui.separator();
    }

    /// Le choix de sa place, et le coup à jouer pour chacune de ses mains.
    fn advice_view(&mut self, ui: &mut egui::Ui, detection: &Detection) {
        if self.settings.slots.is_empty() {
            if !detection.hands.is_empty() {
                ui.label(RichText::new(tr().need_slots).small().color(MUTED));
                ui.separator();
            }
            return;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(tr().my_slot);
            for n in 1..=self.settings.slots.len() {
                let mine = self.settings.my_slot == Some(n);
                // Un deuxième clic : on ne joue plus.
                if ui.selectable_label(mine, n.to_string()).clicked() {
                    self.settings.my_slot = (!mine).then_some(n);
                }
            }
        });
        if let Some(mine) = self.settings.my_slot {
            let hands = advise(detection, &self.settings.slots, mine);
            egui::Frame::new()
                .fill(RAISED)
                .stroke(Stroke::new(1.5, ACCENT))
                .corner_radius(10.0)
                .inner_margin(10.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if hands.is_empty() {
                        ui.label(RichText::new(fill(tr().no_card_at, &[&mine])).color(MUTED));
                    }
                    for (hand, advice) in hands {
                        advice_line(ui, detection, hand, advice);
                    }
                });
        }
        ui.separator();
    }

    /// Le sabot paraît fini : on demande, car un compte effacé à tort est perdu.
    fn end_of_shoe(&mut self, ui: &mut egui::Ui) {
        egui::Frame::new()
            .fill(RAISED)
            .corner_radius(10.0)
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(tr().shoe_over).heading());
                ui.label(RichText::new(tr().shoe_over_hint).small().color(MUTED));
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(tr().shoe_yes).selected(true)).clicked() {
                        self.counter.lock().accept_end();
                    }
                    if ui.button(tr().shoe_no).clicked() {
                        self.counter.lock().dismiss_end();
                    }
                });
            });
    }

    /// Le dernier résultat ; sinon, affiche où en est la reconnaissance.
    fn detection_or_state(&self, ui: &mut egui::Ui) -> Option<Detection> {
        let waiting = |ui: &mut egui::Ui, text: &str| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(text);
            });
        };
        match self.detection.state() {
            DetectionState::Off | DetectionState::Loading => waiting(ui, tr().loading),
            DetectionState::Failed(reason) => {
                ui.label(RichText::new(tr().unavailable).heading().color(ERROR));
                ui.label(RichText::new(reason).color(MUTED));
            }
            DetectionState::Ready(_) => match self.cards() {
                Some(detection) => return Some(detection),
                None => waiting(ui, tr().analysing),
            },
        }
        None
    }

    /// Ce qui est vu, et le choix de l'affichage.
    fn cards_header(&mut self, ui: &mut egui::Ui, detection: &Detection) {
        let players = detection
            .hands
            .iter()
            .filter(|h| h.holder != Holder::Dealer && h.split.is_none_or(|k| k == 1))
            .count();
        let (n, one, more) = if detection.hands.is_empty() {
            (detection.cards.len(), tr().one_card, tr().n_cards)
        } else {
            (players, tr().one_player, tr().n_players)
        };
        let text = fill(if n > 1 { more } else { one }, &[&n]);
        split(
            ui,
            |ui| {
                ui.heading(text);
            },
            |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (compact, text, tip) in [
                    (true, tr().compact, tr().compact_tip),
                    (false, tr().normal, tr().normal_tip),
                ] {
                    ui.selectable_value(&mut self.settings.compact_hands, compact, text)
                        .on_hover_text(tip);
                }
            },
        );
        ui.add_space(4.0);
    }

    /// Les cartes, main par main sur une table de casino, sinon dans l'ordre de lecture.
    fn hands_view(&self, ui: &mut egui::Ui, detection: &Detection) {
        let compact = self.settings.compact_hands;
        if detection.cards.is_empty() {
            ui.label(RichText::new(tr().no_card).color(MUTED));
            return;
        }
        if detection.hands.is_empty() {
            // Une rangée tient dans la largeur ; les suivantes passent dessous.
            let (width, step) = (
                ui.available_width(),
                if compact { 38.0 } else { CARD * 0.72 + 6.0 },
            );
            let cards: Vec<&Card> = detection.cards.iter().collect();
            for row in cards.chunks(((width / step) as usize).max(1)) {
                if compact {
                    card_tags(ui, row, width);
                } else {
                    card_row(ui, row, CARD);
                }
            }
            return;
        }
        ui.spacing_mut().item_spacing.y = if compact { 2.0 } else { 6.0 };
        for (i, hand) in detection.hands.iter().enumerate() {
            let dealer = hand.holder == Holder::Dealer;
            let margin = if compact {
                egui::Margin::symmetric(8, 3)
            } else {
                egui::Margin::symmetric(10, 8)
            };
            egui::Frame::new()
                .fill(if dealer { RAISED } else { Color32::TRANSPARENT })
                .corner_radius(10.0)
                .inner_margin(margin)
                .show(ui, |ui| {
                    let cards: Vec<&Card> = hand
                        .cards
                        .iter()
                        .filter_map(|&i| detection.cards.get(i))
                        .collect();
                    let slot = slot_of(detection, hand, &self.settings.slots);
                    if compact {
                        compact_hand(ui, hand, slot, &cards);
                    } else {
                        full_hand(ui, hand, slot, &cards);
                    }
                });
            // Un trait entre deux joueurs, pas entre les mains d'un même joueur ; le croupier a déjà son fond.
            let next = detection.hands.get(i + 1);
            if !dealer && next.is_some_and(|n| n.holder != hand.holder) {
                let y = ui.cursor().top() - ui.spacing().item_spacing.y / 2.0;
                ui.painter()
                    .hline(ui.max_rect().x_range().shrink(8.0), y, Stroke::new(1.0, LINE));
            }
        }
    }

    fn cards_footer(&self, ui: &mut egui::Ui, detection: &Detection) {
        let on = match self.detection.state() {
            DetectionState::Ready(card_vision::Accelerator::Gpu) => tr().on_gpu,
            _ => "",
        };
        let mode = if self.settings.precise {
            tr().in_precise
        } else {
            ""
        };
        let timing = fill(
            tr().timing,
            &[
                &decimal(&format!("{:.1}", detection.elapsed.as_secs_f32())),
                &detection.image_size.0,
                &detection.image_size.1,
            ],
        );
        ui.add_space(4.0);
        ui.label(RichText::new(format!("{timing}{mode}{on}")).small().color(MUTED));
        ui.label(RichText::new(tr().check_yellow).small().color(MUTED));
    }
}

/// Une ligne : `left` à gauche, `right` contre le bord droit.
fn split(ui: &mut egui::Ui, left: impl FnOnce(&mut egui::Ui), right: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        left(ui);
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
}

/// Jauge du froid au chaud ; les zones colorées commencent aux seuils.
fn gauge(ui: &mut egui::Ui, value: f32, color: Color32) -> egui::Response {
    /// Compte par jeu aux deux bouts de la jauge.
    const END: f32 = 5.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 18.0), Sense::hover());
    let track = rect.shrink2(egui::vec2(8.0, 6.0));
    let at = |v: f32| egui::lerp(track.x_range(), (v.clamp(-END, END) + END) / (2.0 * END));
    let painter = ui.painter();
    for (from, to, fill) in [
        (-END, -Count::THRESHOLD, COLD.linear_multiply(0.55)),
        (-Count::THRESHOLD, Count::THRESHOLD, LINE),
        (Count::THRESHOLD, END, HOT.linear_multiply(0.55)),
    ] {
        let part = egui::Rect::from_x_y_ranges(at(from)..=at(to), track.y_range());
        painter.rect_filled(part.shrink2(egui::vec2(1.0, 0.0)), 3.0, fill);
    }
    let marker = egui::pos2(at(value), track.center().y);
    painter.circle(marker, 7.0, color, Stroke::new(2.5, STAGE));
    response
}

/// Total d'une de ses mains, et le coup à jouer.
fn advice_line(ui: &mut egui::Ui, detection: &Detection, hand: &Hand, advice: Advice) {
    let cards = hand.cards.iter().filter_map(|&i| detection.cards.get(i));
    let total = Total::of_hand(hand, cards).text();
    let name = hand
        .split
        .map_or_else(|| total.clone(), |k| fill(tr().hand_total, &[&k, &total]));
    match advice {
        Advice::Play { play, doubtful } => {
            split(
                ui,
                |ui| {
                    ui.label(RichText::new(play.best.name()).font(bold(28.0)).color(SURE));
                },
                |ui| {
                    ui.label(RichText::new(name).size(16.0));
                },
            );
            if let Some(other) = play.otherwise {
                let text = fill(tr().no_double, &[&other.name().to_lowercase()]);
                ui.label(RichText::new(text).small().color(MUTED));
            }
            if doubtful {
                ui.label(RichText::new(tr().doubtful).small().color(UNSURE));
            }
        }
        Advice::Nothing(why) => split(
            ui,
            |ui| {
                ui.label(RichText::new(why).color(MUTED));
            },
            |ui| {
                ui.label(RichText::new(name).size(16.0));
            },
        ),
    }
}

/// Couleur d'un total : 21 en vert, au-delà en rouge.
fn total_color(total: Total) -> Color32 {
    if total.bust() {
        ERROR
    } else if total.points == 21 {
        SURE
    } else {
        TEXT
    }
}

/// Affichage normal : nom et total, puis de grandes cartes.
fn full_hand(ui: &mut egui::Ui, hand: &Hand, slot: Option<usize>, cards: &[&Card]) {
    let total = Total::of_hand(hand, cards.iter().copied());
    split(
        ui,
        |ui| {
            ui.label(RichText::new(hand_name(hand, slot)).size(16.0));
        },
        |ui| {
            ui.label(
                RichText::new(total.text())
                    .font(bold(24.0))
                    .color(total_color(total)),
            );
        },
    );
    card_row(ui, cards, CARD);
}

/// Affichage compact : nom, cartes et total sur une ligne.
fn compact_hand(ui: &mut egui::Ui, hand: &Hand, slot: Option<usize>, cards: &[&Card]) {
    let total = Total::of_hand(hand, cards.iter().copied());
    // Les noms et les totaux les plus longs de la langue, pour que les cartes de toutes les mains restent alignées.
    let t = tr();
    let wide =
        |text: String, font: FontId| ui.painter().layout_no_wrap(text, font, TEXT).size().x.ceil() + 6.0;
    let body = || TextStyle::Body.resolve(ui.style());
    let name_width = [
        t.dealer.to_owned(),
        fill(t.player, &[&7]),
        fill(t.slot, &[&7]),
        fill(t.player_hand_short, &[&7, &2]),
        fill(t.slot_hand_short, &[&7, &2]),
    ]
    .map(|text| wide(text, body()))
    .into_iter()
    .fold(NAME, f32::max);
    let total_width = [t.blackjack.to_owned(), fill(t.bust, &[&26])]
        .map(|text| wide(text, bold(17.0)))
        .into_iter()
        .fold(TOTAL, f32::max);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let width = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(name_width, 26.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_min_width(name_width);
                ui.label(match (hand.holder, hand.split) {
                    // Deux mains : le nom complet ne tient pas dans la colonne.
                    (Holder::Player(n), Some(k)) => match slot {
                        Some(slot) => fill(tr().slot_hand_short, &[&slot, &k]),
                        None => fill(tr().player_hand_short, &[&n, &k]),
                    },
                    _ => hand_name(hand, slot),
                });
            },
        );
        card_tags(ui, cards, width - name_width - total_width);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(total.text())
                    .font(bold(17.0))
                    .color(total_color(total)),
            );
        });
    });
}

/// Une ligne par carte : nom complet et confiance.
fn cards_details(ui: &mut egui::Ui, detection: &Detection) {
    egui::Grid::new("detail-cartes")
        .num_columns(3)
        .spacing([10.0, 6.0])
        .show(ui, |ui| {
            for card in &detection.cards {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0, 25.0), Sense::hover());
                    paint_chip(ui.painter(), rect, card.label, None);
                    ui.label(card_name(card.label));
                    if card.pips.is_some() {
                        let (tag, tip) = if card.corners.is_empty() {
                            (tr().by_pips, tr().by_pips_tip)
                        } else {
                            ("✓", tr().confirmed_tip)
                        };
                        ui.label(RichText::new(tag).small().color(MUTED))
                            .on_hover_text(tip);
                    }
                });
                let color = confidence_color(card.confidence);
                ui.add(
                    egui::ProgressBar::new(card.confidence)
                        .desired_width(40.0)
                        .desired_height(5.0)
                        .fill(color),
                );
                ui.label(RichText::new(format!("{:.0} %", card.confidence * 100.0)).color(color));
                ui.end_row();
            }
        });
}
