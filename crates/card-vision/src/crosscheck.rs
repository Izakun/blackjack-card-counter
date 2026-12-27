//! Croisement de deux lectures : l'index du coin (lecteur de coins) et les symboles du centre (carte entière).
//!
//! L'index est très sûr quand il est net ; les symboles, plus grands, se lisent encore quand l'index est petit,
//! flou ou caché, et ne confondent pas un 3 avec un 5. Quand les deux sont d'accord, la carte est plus sûre ;
//! quand ils s'opposent nettement sur une carte de l'as au 10, les symboles l'emportent.

use image::RgbImage;

use crate::geometry::Card;
use crate::label::{CardLabel, Rank};
use crate::outline::{Quad, find_card_outlines, rectify};
use crate::pips::{PipKind, PipReading, read_pips};

/// Confiance minimale de la lecture par les symboles pour corriger un index.
const CORRECT_FROM: f32 = 0.6;
/// Confiance minimale pour ajouter une carte que l'index n'a pas donnée.
const ADD_FROM: f32 = 0.7;
/// Au-delà, l'index est jugé trop sûr pour être corrigé par des symboles moyennement sûrs.
const INDEX_SURE: f32 = 0.97;

/// Seuils d'une lecture par les symboles.
#[derive(Debug, Clone, Copy)]
struct Thresholds {
    /// Confiance minimale des symboles pour corriger l'index.
    correct_from: f32,
    /// Une figure lue d'un côté et des chiffres de l'autre fait baisser la confiance.
    doubt_on_conflict: bool,
    /// Confiance de l'index au-delà de laquelle il n'est plus corrigé.
    index_sure: f32,
}

/// Contour trouvé dans le papier : la carte est entière et isolée.
const OUTLINE: Thresholds = Thresholds {
    correct_from: CORRECT_FROM,
    doubt_on_conflict: true,
    index_sure: INDEX_SURE,
};
/// Contour déduit des deux index : la carte peut être en partie couverte par une autre, et la perspective n'est
/// qu'approchée. On ne corrige qu'un index douteux, sur une lecture des symboles très nette.
const FRAMED: Thresholds = Thresholds {
    correct_from: 0.85,
    doubt_on_conflict: false,
    index_sure: 0.9,
};

fn is_face(rank: Rank) -> bool {
    matches!(rank, Rank::Jack | Rank::Queen | Rank::King)
}

/// Complète et corrige `cards` d'après les symboles des cartes entières visibles dans `img`.
pub(crate) fn apply(img: &RgbImage, cards: &mut Vec<Card>) {
    let quads = find_card_outlines(img);
    // Taille de référence, et tolérance : serrée si elle vient d'autres contours, large si elle vient des index
    // (le rapport entre index et carte change d'un jeu à l'autre).
    let (reference, tolerance) = reference_diagonal(&quads, cards);
    for quad in quads {
        // Nettement plus petit qu'une carte : l'intérieur du cadre d'une figure, ou la partie visible d'une
        // carte en partie cachée. Leurs symboles tromperaient.
        if reference.is_some_and(|r| quad.diagonal() < tolerance * r) {
            continue;
        }
        let Some(reading) = read_both_ways(img, &quad) else {
            continue;
        };
        let zone = quad.scaled(1.08);
        let inside = cards
            .iter_mut()
            .filter(|c| c.corners.iter().any(|k| zone.contains(k.center)) || zone.contains(c.center))
            .max_by(|a, b| a.confidence.total_cmp(&b.confidence));
        match inside {
            Some(card) => cross(card, quad, reading, OUTLINE),
            None => {
                if let Some(card) = from_pips(quad, reading) {
                    cards.push(card);
                }
            }
        }
    }
    // Cartes collées à d'autres (éventails) : contour déduit de leurs deux index.
    for (i, quad) in crate::framing::frames(img, cards) {
        if let Some(reading) = rectify(img, &quad).as_ref().and_then(read_pips) {
            cross(&mut cards[i], quad, reading, FRAMED);
        }
    }
}

/// Lit la carte dans les deux sens (côté court en haut, puis tourné d'un quart de tour) et garde la lecture la
/// plus sûre : la perspective peut faire paraître une carte plus large que haute.
fn read_both_ways(img: &RgbImage, quad: &Quad) -> Option<PipReading> {
    [*quad, quad.quarter_turn()]
        .iter()
        .filter_map(|q| rectify(img, q).as_ref().and_then(read_pips))
        .max_by(|a, b| a.confidence.total_cmp(&b.confidence))
}

/// Diagonale d'une carte entière dans cette image : le troisième quart des contours trouvés (les plus petits
/// sont des cadres de figures ou des cartes en partie cachées), sinon d'après les index (un coin fait environ un
/// cinquième de la diagonale).
fn reference_diagonal(quads: &[Quad], cards: &[Card]) -> (Option<f32>, f32) {
    if quads.len() >= 3 {
        let mut d: Vec<f32> = quads.iter().map(Quad::diagonal).collect();
        d.sort_by(f32::total_cmp);
        return (Some(d[d.len() * 3 / 4]), 0.88);
    }
    let from_index = crate::geometry::median(
        cards
            .iter()
            .flat_map(|c| c.corners.iter().map(|k| 5.0 * k.diagonal())),
    );
    (from_index, 0.55)
}

/// Une carte lue par son index et par ses symboles.
fn cross(card: &mut Card, quad: Quad, reading: PipReading, limits: Thresholds) {
    card.outline = Some(quad);
    card.pips = Some(reading);
    let index_rank = card.label.rank;
    match reading.kind {
        PipKind::Number(rank) if rank == index_rank => {
            // D'accord : la carte est plus sûre que chacune des deux lectures.
            card.confidence = 1.0 - (1.0 - card.confidence) * (1.0 - 0.8 * reading.confidence);
        }
        PipKind::Number(rank)
            if !is_face(index_rank)
                && reading.confidence >= limits.correct_from
                && card.confidence < limits.index_sure =>
        {
            card.label = CardLabel::new(rank, card.label.suit);
            card.confidence = 0.95 * reading.confidence;
        }
        PipKind::Number(_) | PipKind::Face
            if is_face(index_rank) != (reading.kind == PipKind::Face)
                && limits.doubt_on_conflict
                && card.confidence < limits.index_sure =>
        {
            // Figure d'un côté, chiffres de l'autre : on ne sait pas qui a raison.
            card.confidence *= 0.5;
        }
        _ => {}
    }
    // La teinte des symboles (rouge ou noir) est fiable : elle corrige un index lu dans la mauvaise teinte.
    // Seulement si les symboles ont lu la même hauteur que l'index : sinon la lecture du centre est douteuse
    // (symboles flous), et sa teinte aussi.
    if let Some((suit, sure)) = reading.suit
        && reading.kind == PipKind::Number(card.label.rank)
        && suit.is_red() != card.label.suit.is_red()
        && sure >= 0.7
        && card.confidence < limits.index_sure
    {
        card.label = CardLabel::new(card.label.rank, suit);
        card.confidence *= 0.8;
    }
}

/// Une carte que l'index n'a pas donnée (index caché ou illisible), lue par ses seuls symboles. Une figure ne
/// dit pas si c'est un valet, une dame ou un roi : elle n'est pas rendue.
fn from_pips(quad: Quad, reading: PipReading) -> Option<Card> {
    let PipKind::Number(rank) = reading.kind else {
        return None;
    };
    let (suit, suit_sure) = reading.suit?;
    let confidence = reading.confidence.min(suit_sure);
    (confidence >= ADD_FROM).then(|| Card {
        label: CardLabel::new(rank, suit),
        corners: Vec::new(),
        confidence,
        center: quad.center(),
        outline: Some(quad),
        pips: Some(reading),
        track: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Corner, Point};
    use crate::label::Suit;

    fn quad() -> Quad {
        Quad([
            Point::new(0.0, 0.0),
            Point::new(100.0, 0.0),
            Point::new(100.0, 140.0),
            Point::new(0.0, 140.0),
        ])
    }

    fn card(label: &str, confidence: f32) -> Card {
        let label: CardLabel = label.parse().unwrap();
        Card {
            label,
            corners: vec![Corner {
                center: Point::new(12.0, 18.0),
                width: 12.0,
                height: 18.0,
                confidence,
                label,
            }],
            confidence,
            center: Point::new(12.0, 18.0),
            outline: None,
            pips: None,
            track: None,
        }
    }

    fn reading(kind: PipKind, suit: Suit, confidence: f32) -> PipReading {
        PipReading {
            kind,
            suit: Some((suit, 0.9)),
            confidence,
            pips: 0,
        }
    }

    #[test]
    fn pips_correct_a_misread_index() {
        let mut c = card("5S", 0.89);
        cross(
            &mut c,
            quad(),
            reading(PipKind::Number(Rank::Three), Suit::Spades, 0.8),
            OUTLINE,
        );
        assert_eq!(c.label.code(), "3S");
        assert!(c.outline.is_some());
    }

    #[test]
    fn agreement_raises_confidence() {
        let mut c = card("9H", 0.7);
        cross(
            &mut c,
            quad(),
            reading(PipKind::Number(Rank::Nine), Suit::Hearts, 0.8),
            OUTLINE,
        );
        assert!(c.confidence > 0.85);
    }

    #[test]
    fn a_very_sure_index_resists_a_doubtful_count() {
        let mut c = card("8H", 0.99);
        cross(
            &mut c,
            quad(),
            reading(PipKind::Number(Rank::Seven), Suit::Hearts, 0.65),
            OUTLINE,
        );
        assert_eq!(c.label.code(), "8H");
    }

    #[test]
    fn face_against_number_lowers_confidence_without_guessing() {
        let mut c = card("KH", 0.9);
        cross(
            &mut c,
            quad(),
            reading(PipKind::Number(Rank::Four), Suit::Hearts, 0.9),
            OUTLINE,
        );
        assert_eq!(c.label.code(), "KH");
        assert!(c.confidence < 0.5);
    }

    #[test]
    fn red_pips_fix_a_black_index() {
        let mut c = card("8D", 0.75);
        cross(
            &mut c,
            quad(),
            PipReading {
                kind: PipKind::Number(Rank::Eight),
                suit: Some((Suit::Spades, 0.8)),
                confidence: 0.8,
                pips: 8,
            },
            OUTLINE,
        );
        assert_eq!(c.label.suit, Suit::Spades);
    }

    #[test]
    fn hidden_index_cards_come_from_pips_but_faces_do_not() {
        let added = from_pips(quad(), reading(PipKind::Number(Rank::Ace), Suit::Diamonds, 0.9)).unwrap();
        assert_eq!(added.label.code(), "AD");
        assert!(added.corner_size() > 0.0);
        assert!(from_pips(quad(), reading(PipKind::Face, Suit::Diamonds, 0.9)).is_none());
        assert!(from_pips(quad(), reading(PipKind::Number(Rank::Two), Suit::Clubs, 0.5)).is_none());
    }
}
