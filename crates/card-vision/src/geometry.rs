//! Résultats de la reconnaissance (coins et cartes), et petits calculs de géométrie communs aux étages.

use crate::label::CardLabel;
use crate::outline::Quad;
use crate::pips::PipReading;

/// Point dans l'image, en pixels.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Point {
    /// Abscisse.
    pub x: f32,
    /// Ordonnée.
    pub y: f32,
}

impl Point {
    /// Crée un point.
    #[must_use]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// Distance à un autre point.
    #[must_use]
    pub fn distance(self, other: Self) -> f32 {
        (self.x - other.x).hypot(self.y - other.y)
    }

    /// Milieu de deux points.
    #[must_use]
    pub fn midpoint(self, other: Self) -> Self {
        Self::new(f32::midpoint(self.x, other.x), f32::midpoint(self.y, other.y))
    }
}

/// Un coin de carte lu : l'index (hauteur et couleur) dans un cadre centré sur `center`.
#[derive(Clone, Debug, PartialEq)]
pub struct Corner {
    /// Centre du cadre.
    pub center: Point,
    /// Largeur du cadre.
    pub width: f32,
    /// Hauteur du cadre.
    pub height: f32,
    /// Confiance du lecteur dans ce nom, entre 0 et 1.
    pub confidence: f32,
    /// Carte lue.
    pub label: CardLabel,
}

impl Corner {
    /// Diagonale du cadre : elle change peu quand la carte tourne, et sert d'unité de mesure.
    #[must_use]
    pub fn diagonal(&self) -> f32 {
        self.width.hypot(self.height)
    }

    /// Bord gauche, haut, droit et bas du cadre.
    #[must_use]
    pub fn bounds(&self) -> [f32; 4] {
        let (hw, hh) = (self.width / 2.0, self.height / 2.0);
        [
            self.center.x - hw,
            self.center.y - hh,
            self.center.x + hw,
            self.center.y + hh,
        ]
    }
}

/// Une carte : un à quatre coins de même nom.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    /// Carte lue.
    pub label: CardLabel,
    /// Coins qui la composent.
    pub corners: Vec<Corner>,
    /// Confiance : plusieurs coins lus pareil rendent la carte plus sûre que chacun d'eux.
    pub confidence: f32,
    /// Centre des coins (ou du contour, pour une carte lue par ses seuls symboles).
    pub center: Point,
    /// Contour de la carte, s'il a été trouvé (carte entière et isolée).
    pub outline: Option<Quad>,
    /// Lecture par les symboles du centre, s'il y en a eu une.
    pub pips: Option<PipReading>,
    /// En direct sur une table de casino, numéro de la carte suivie : le même d'une image à l'autre, jamais redonné à
    /// une autre carte. `None` tant qu'elle n'a pas été vue assez souvent.
    pub track: Option<u64>,
}

impl Card {
    /// Taille moyenne d'un coin (diagonale), en pixels.
    #[must_use]
    pub fn corner_size(&self) -> f32 {
        if self.corners.is_empty() {
            // Carte lue par ses symboles : un coin fait à peu près un cinquième de la diagonale de la carte.
            return self.outline.map_or(0.0, |q| q.diagonal() / 5.0);
        }
        self.corners.iter().map(Corner::diagonal).sum::<f32>() / self.corners.len() as f32
    }
}

/// Taille d'un rectangle `w` × `h` une fois tourné de `turn` radians.
#[must_use]
pub(crate) fn turned(w: f32, h: f32, turn: f32) -> (f32, f32) {
    let (c, s) = (turn.cos().abs(), turn.sin().abs());
    (w * c + h * s, w * s + h * c)
}

/// Médiane (valeur haute pour un nombre pair d'éléments, comme la version d'origine) ; `None` si vide.
#[must_use]
pub(crate) fn median(values: impl IntoIterator<Item = f32>) -> Option<f32> {
    let mut v: Vec<f32> = values.into_iter().collect();
    if v.is_empty() {
        return None;
    }
    v.sort_by(f32::total_cmp);
    Some(v[v.len() / 2])
}

/// Softmax d'un vecteur de scores bruts, en place.
pub(crate) fn softmax_in_place(values: &mut [f32]) {
    let top = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut sum = 0.0;
    for v in values.iter_mut() {
        *v = (*v - top).exp();
        sum += *v;
    }
    if sum > 0.0 {
        for v in values.iter_mut() {
            *v /= sum;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turned_rectangle() {
        let (w, h) = turned(4.0, 2.0, std::f32::consts::FRAC_PI_2);
        assert!((w - 2.0).abs() < 1e-5 && (h - 4.0).abs() < 1e-5);
        let (w, h) = turned(4.0, 2.0, 0.0);
        assert!((w - 4.0).abs() < 1e-6 && (h - 2.0).abs() < 1e-6);
    }

    #[test]
    fn median_takes_upper_middle() {
        assert_eq!(median([3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median([4.0, 1.0, 2.0, 3.0]), Some(3.0));
        assert_eq!(median(std::iter::empty()), None);
    }

    #[test]
    fn softmax_sums_to_one() {
        let mut v = [1.0, 2.0, 3.0];
        softmax_in_place(&mut v);
        assert!((v.iter().sum::<f32>() - 1.0).abs() < 1e-6);
        assert!(v[2] > v[1] && v[1] > v[0]);
    }
}
