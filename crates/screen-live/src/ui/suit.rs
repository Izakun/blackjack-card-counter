//! Couleurs (♠ ♥ ♦ ♣) dessinées en formes vectorielles, et petites cartes de l'interface.
//!
//! Les symboles de texte viennent de la police emoji du système, en couleurs imposées (piques et trèfles
//! violets sous Windows) : on les dessine nous-mêmes.

use card_vision::{Card, CardLabel, Suit};
use eframe::egui::{self, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

use crate::lang::{card_name, fill, tr};
use crate::ui::preview::SURE_FROM;
use crate::ui::theme::{BLACK_SUIT, PAPER, RED_SUIT, SURE, UNSURE, bold};

/// Couleur d'encre d'une couleur de carte, sur fond clair.
pub(crate) fn ink(suit: Suit) -> Color32 {
    if suit.is_red() { RED_SUIT } else { BLACK_SUIT }
}

/// Couleur d'une couleur de carte sur fond sombre (les piques et trèfles passent en blanc).
pub(crate) fn ink_on_dark(suit: Suit) -> Color32 {
    if suit.is_red() {
        Color32::from_rgb(255, 92, 92)
    } else {
        Color32::WHITE
    }
}

/// Dessine la couleur `suit`, centrée en `center`, d'une hauteur `size`.
pub(crate) fn paint_suit(painter: &Painter, center: Pos2, size: f32, suit: Suit, color: Color32) {
    let s = size;
    let at = |x: f32, y: f32| center + Vec2::new(x * s, y * s);
    let polygon = |points: Vec<Pos2>| Shape::convex_polygon(points, color, Stroke::NONE);
    match suit {
        Suit::Diamonds => {
            painter.add(polygon(vec![
                at(0.0, -0.5),
                at(0.36, 0.0),
                at(0.0, 0.5),
                at(-0.36, 0.0),
            ]));
        }
        Suit::Hearts => {
            painter.circle_filled(at(-0.22, -0.17), 0.25 * s, color);
            painter.circle_filled(at(0.22, -0.17), 0.25 * s, color);
            painter.add(polygon(vec![at(-0.46, -0.08), at(0.46, -0.08), at(0.0, 0.48)]));
        }
        Suit::Spades => {
            painter.circle_filled(at(-0.21, 0.08), 0.23 * s, color);
            painter.circle_filled(at(0.21, 0.08), 0.23 * s, color);
            painter.add(polygon(vec![at(-0.43, 0.0), at(0.0, -0.5), at(0.43, 0.0)]));
            painter.add(polygon(vec![at(0.0, 0.1), at(0.15, 0.5), at(-0.15, 0.5)]));
        }
        Suit::Clubs => {
            painter.circle_filled(at(0.0, -0.24), 0.21 * s, color);
            painter.circle_filled(at(-0.23, 0.08), 0.21 * s, color);
            painter.circle_filled(at(0.23, 0.08), 0.21 * s, color);
            painter.circle_filled(at(0.0, 0.0), 0.12 * s, color);
            painter.add(polygon(vec![at(0.0, 0.02), at(0.15, 0.5), at(-0.15, 0.5)]));
        }
    }
}

/// Largeur occupée par `label` écrit en `font` (hauteur puis couleur).
pub(crate) fn label_width(painter: &Painter, label: CardLabel, font: &FontId) -> f32 {
    let rank = painter.layout_no_wrap(label.rank.symbol().to_owned(), font.clone(), Color32::WHITE);
    rank.size().x + 2.0 + font.size * 0.8
}

/// Écrit `label` (hauteur en texte, couleur dessinée), à partir du coin haut gauche `pos`.
pub(crate) fn paint_label(painter: &Painter, pos: Pos2, label: CardLabel, font: &FontId, color: Color32) {
    let rank = painter.layout_no_wrap(label.rank.symbol().to_owned(), font.clone(), color);
    let (w, h) = (rank.size().x, rank.size().y);
    painter.galley(pos, rank, color);
    paint_suit(
        painter,
        pos + Vec2::new(w + 2.0 + font.size * 0.4, h * 0.52),
        font.size * 0.78,
        label.suit,
        color,
    );
}

/// Couleur selon la confiance : verte si sûre, jaune sinon.
pub(crate) fn confidence_color(confidence: f32) -> Color32 {
    if confidence >= SURE_FROM { SURE } else { UNSURE }
}

/// Place `cards` sur une rangée de `width` au plus, chacune de taille `size` : elles se recouvrent si la place manque.
/// `paint` dessine une carte dans son rectangle.
fn row(
    ui: &mut egui::Ui,
    cards: &[&Card],
    width: f32,
    size: Vec2,
    gap: f32,
    paint: impl Fn(&Painter, Rect, &Card),
) {
    let between = cards.len().saturating_sub(1).max(1) as f32;
    let step = (size.x + gap).min((width - size.x) / between).max(4.0);
    let taken = size.x + step * cards.len().saturating_sub(1) as f32;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(taken, size.y), egui::Sense::hover());
    for (i, card) in cards.iter().enumerate() {
        let place = Rect::from_min_size(rect.min + Vec2::new(step * i as f32, 0.0), size);
        paint(ui.painter(), place, card);
        ui.interact(place, response.id.with(i), egui::Sense::hover())
            .on_hover_text(fill(
                tr().sure_at,
                &[&card_name(card.label), &(card.confidence * 100.0).round()],
            ));
    }
}

/// Une rangée de cartes dessinées, de hauteur `height`.
pub(crate) fn card_row(ui: &mut egui::Ui, cards: &[&Card], height: f32) {
    let width = ui.available_width();
    let size = Vec2::new(height * 0.72, height);
    row(ui, cards, width, size, 6.0, |painter, rect, card| {
        paint_chip(painter, rect, card.label, Some(card.confidence));
    });
}

/// Une rangée d'étiquettes, hauteur et couleur côte à côte, dans `width`.
pub(crate) fn card_tags(ui: &mut egui::Ui, cards: &[&Card], width: f32) {
    row(
        ui,
        cards,
        width,
        Vec2::new(35.0, 24.0),
        3.0,
        |painter, rect, card| {
            paint_paper(painter, rect, 5, Some(card.confidence));
            let font = bold(16.0);
            let color = ink(card.label.suit);
            let wide = label_width(painter, card.label, &font);
            // Serrées, les cartes ne montrent que leur bord gauche : la hauteur y reste.
            let left = ((rect.width() - wide) / 2.0).min(6.0);
            let tall = painter
                .layout_no_wrap("A".to_owned(), font.clone(), color)
                .size()
                .y;
            let corner = rect.min + Vec2::new(left, (rect.height() - tall) / 2.0);
            paint_label(painter, corner, card.label, &font, color);
        },
    );
}

/// Papier d'une carte ; avec `confidence`, un bord fin, ou jaune si la carte est à vérifier.
fn paint_paper(painter: &Painter, rect: Rect, radius: u8, confidence: Option<f32>) {
    painter.rect_filled(rect, radius, PAPER);
    let stroke = match confidence {
        Some(c) if c < SURE_FROM => Stroke::new(2.0, UNSURE),
        Some(_) => Stroke::new(1.0, Color32::from_black_alpha(90)),
        None => return,
    };
    painter.rect_stroke(rect, radius, stroke, StrokeKind::Inside);
}

/// Dessine une petite carte dans `rect` : hauteur en haut à gauche, couleur au centre.
pub(crate) fn paint_chip(painter: &Painter, rect: Rect, label: CardLabel, confidence: Option<f32>) {
    let h = rect.height();
    paint_paper(painter, rect, (h * 0.1).round() as u8, confidence);
    let color = ink(label.suit);
    let font = bold(h * 0.36);
    let rank = painter.layout_no_wrap(label.rank.symbol().to_owned(), font, color);
    painter.galley(rect.min + Vec2::new(h * 0.08, h * 0.02), rank, color);
    paint_suit(
        painter,
        rect.center() + Vec2::new(h * 0.06, h * 0.17),
        h * 0.4,
        label.suit,
        color,
    );
}
