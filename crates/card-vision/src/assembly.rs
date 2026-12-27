//! Troisième étage : des coins aux cartes, puis la stabilité d'une image à l'autre en direct.

use std::collections::VecDeque;

use crate::geometry::{Card, Corner, Point};

/// Diagonale d'une carte, en diagonales de coin.
const CARD_DIAGONAL: f32 = 5.0;
/// Images précédentes gardées par le filtre du direct.
const HISTORY: usize = 3;

/// Réunit les coins d'une même carte : même nom, pas plus éloignés que la diagonale d'une carte, de tailles
/// voisines.
#[must_use]
pub fn assemble(mut corners: Vec<Corner>) -> Vec<Card> {
    corners.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));
    let mut cards: Vec<Card> = Vec::new();
    for c in corners {
        let home = cards.iter_mut().find(|k| {
            k.label == c.label
                && k.corners.len() < 4
                && k.corners.iter().all(|o| {
                    let ratio = o.diagonal() / c.diagonal();
                    o.center.distance(c.center) < CARD_DIAGONAL * (o.diagonal() + c.diagonal()) / 2.0
                        && ratio > 0.5
                        && ratio < 2.0
                })
        });
        match home {
            Some(card) => card.corners.push(c),
            None => cards.push(Card {
                label: c.label,
                corners: vec![c],
                confidence: 0.0,
                center: Point::default(),
                outline: None,
                pips: None,
                track: None,
            }),
        }
    }
    for card in &mut cards {
        let n = card.corners.len() as f32;
        card.center = Point::new(
            card.corners.iter().map(|c| c.center.x).sum::<f32>() / n,
            card.corners.iter().map(|c| c.center.y).sum::<f32>() / n,
        );
        // Plusieurs coins lus pareil : la carte est plus sûre que chacun d'eux.
        card.confidence = 1.0 - card.corners.iter().map(|c| 1.0 - c.confidence).product::<f32>();
    }
    cards
}

/// Trie les cartes par rangées, de haut en bas, puis de gauche à droite.
pub fn sort_reading_order(cards: &mut [Card]) {
    if cards.is_empty() {
        return;
    }
    let row = 1.4 * 2.7 * cards.iter().map(Card::corner_size).sum::<f32>() / cards.len() as f32;
    let row = if row > 0.0 { row } else { 1.0 };
    cards.sort_by(|a, b| {
        let (ra, rb) = ((a.center.y / row).round(), (b.center.y / row).round());
        ra.total_cmp(&rb).then(a.center.x.total_cmp(&b.center.x))
    });
}

/// Filtre du direct : ne garde que les cartes sûres, ou vues au même endroit dans une des images précédentes.
/// Une lecture qui change d'une image à l'autre est ainsi écartée.
#[derive(Debug, Default, Clone)]
pub struct Stabilizer {
    history: VecDeque<Vec<Card>>,
}

impl Stabilizer {
    /// Filtre les cartes de l'image courante, et la retient pour les suivantes.
    #[must_use]
    pub fn filter(&mut self, now: Vec<Card>) -> Vec<Card> {
        let kept =
            now.iter()
                .filter(|c| {
                    (c.confidence > 0.9 && c.corners.len() > 1)
                        || self.history.iter().flatten().any(|o| {
                            o.label == c.label && o.center.distance(c.center) < 4.0 * c.corner_size()
                        })
                })
                .cloned()
                .collect();
        self.history.push_front(now);
        self.history.truncate(HISTORY);
        kept
    }

    /// Oublie les images précédentes (changement de zone, de source…).
    pub fn reset(&mut self) {
        self.history.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corner(x: f32, y: f32, label: &str, confidence: f32) -> Corner {
        Corner {
            center: Point::new(x, y),
            width: 10.0,
            height: 14.0,
            confidence,
            label: label.parse().unwrap(),
        }
    }

    #[test]
    fn corners_of_the_same_card_are_joined() {
        let cards = assemble(vec![
            corner(0.0, 0.0, "KH", 0.8),
            corner(40.0, 60.0, "KH", 0.6),
            corner(400.0, 0.0, "KH", 0.7),
            corner(10.0, 0.0, "5C", 0.9),
        ]);
        assert_eq!(cards.len(), 3);
        let king = cards
            .iter()
            .find(|c| c.label.code() == "KH" && c.corners.len() == 2)
            .unwrap();
        assert!((king.confidence - 0.92).abs() < 1e-6);
        assert!((king.center.x - 20.0).abs() < 1e-6);
    }

    #[test]
    fn corners_of_very_different_sizes_stay_apart() {
        let mut big = corner(20.0, 0.0, "QS", 0.9);
        big.width = 40.0;
        big.height = 56.0;
        assert_eq!(assemble(vec![corner(0.0, 0.0, "QS", 0.9), big]).len(), 2);
    }

    #[test]
    fn reading_order_is_by_rows() {
        let mut cards = assemble(vec![
            corner(300.0, 5.0, "2C", 0.9),
            corner(0.0, 200.0, "3C", 0.9),
            corner(100.0, 0.0, "4C", 0.9),
        ]);
        sort_reading_order(&mut cards);
        let order: Vec<String> = cards.iter().map(|c| c.label.code()).collect();
        assert_eq!(order, ["4C", "2C", "3C"]);
    }

    #[test]
    fn stabilizer_needs_a_second_sighting_for_uncertain_cards() {
        let mut s = Stabilizer::default();
        let frame = || assemble(vec![corner(50.0, 50.0, "8H", 0.7)]);
        assert!(s.filter(frame()).is_empty());
        assert_eq!(s.filter(frame()).len(), 1);
        s.reset();
        assert!(s.filter(frame()).is_empty());
    }

    #[test]
    fn stabilizer_trusts_sure_cards_with_two_corners() {
        let mut s = Stabilizer::default();
        let cards = assemble(vec![corner(0.0, 0.0, "AS", 0.95), corner(40.0, 60.0, "AS", 0.95)]);
        assert_eq!(s.filter(cards).len(), 1);
    }
}
