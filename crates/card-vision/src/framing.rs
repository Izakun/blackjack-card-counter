//! Contour d'une carte déduit de ses deux index, pour les cartes dont le papier se confond avec celui des
//! cartes voisines (éventails, mains serrées).
//!
//! Sur une carte, les deux index sont toujours aux coins opposés (haut gauche et bas droit), à la même distance
//! des bords. Leur écart donne la taille et l'orientation de la carte, leur milieu son centre.

use image::RgbImage;

use crate::geometry::{Card, Point};
use crate::outline::{Quad, to_card_coords};

/// Hauteur d'une carte sur sa largeur (format poker, 63 × 88 mm).
pub(crate) const ASPECT: f32 = 1.4;

/// Position du centre de l'index du coin haut gauche, en fraction de la carte (largeur, hauteur).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct IndexPlacement {
    pub(crate) x: f32,
    pub(crate) y: f32,
}

impl Default for IndexPlacement {
    /// Valeurs des jeux standard : index dans une colonne étroite, près du coin.
    fn default() -> Self {
        Self { x: 0.09, y: 0.11 }
    }
}

impl IndexPlacement {
    /// Position mesurée sur les cartes dont on a à la fois le contour (trouvé dans le papier) et les deux index ;
    /// les valeurs standard s'il n'y en a pas.
    pub(crate) fn measured(cards: &[Card]) -> Self {
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        for card in cards {
            let Some(quad) = card.outline.filter(|_| card.corners.len() >= 2) else {
                continue;
            };
            for corner in &card.corners {
                if let Some(p) = to_card_coords(&quad, corner.center) {
                    // Le coin peut être celui du haut ou du bas : on ramène au coin haut gauche.
                    let (x, y) = (p.x.min(1.0 - p.x), p.y.min(1.0 - p.y));
                    if (0.0..0.3).contains(&x) && (0.0..0.3).contains(&y) {
                        xs.push(x);
                        ys.push(y);
                    }
                }
            }
        }
        if xs.len() < 4 {
            return Self::default();
        }
        match (crate::geometry::median(xs), crate::geometry::median(ys)) {
            (Some(x), Some(y)) if (0.04..0.16).contains(&x) && (0.05..0.2).contains(&y) => Self { x, y },
            _ => Self::default(),
        }
    }
}

/// Les deux index les plus éloignés d'une carte, s'ils sont assez loin l'un de l'autre pour être aux coins
/// opposés (et non deux lectures du même coin).
fn opposite_indices(card: &Card) -> Option<(Point, Point)> {
    let size = card.corner_size();
    let mut best: Option<(Point, Point, f32)> = None;
    for (i, a) in card.corners.iter().enumerate() {
        for b in &card.corners[i + 1..] {
            let d = a.center.distance(b.center);
            if best.is_none_or(|(_, _, m)| d > m) {
                best = Some((a.center, b.center, d));
            }
        }
    }
    let (a, b, d) = best?;
    // Entre les deux index d'une carte, environ quatre diagonales de coin.
    (d > 2.5 * size && d < 7.0 * size).then_some((a, b))
}

/// Écrasement vertical de la table par la perspective (1 : vue de dessus ; 0,8 : la table paraît 20 % moins
/// profonde), estimé sur les contours de cartes trouvés dans le papier : une fois l'écrasement retiré, leurs
/// côtés doivent être perpendiculaires et dans les proportions d'une carte.
pub(crate) fn estimate_tilt(quads: &[Quad]) -> f32 {
    if quads.is_empty() {
        return 1.0;
    }
    let mut best = (1.0_f32, f32::INFINITY);
    for step in 0..=25 {
        let tilt = 0.5 + step as f32 * 0.02;
        let error: f32 = quads
            .iter()
            .map(|q| {
                let side = |a: Point, b: Point| ((b.x - a.x), (b.y - a.y) / tilt);
                let (u, v) = (side(q.0[0], q.0[1]), side(q.0[1], q.0[2]));
                let (lu, lv) = (u.0.hypot(u.1), v.0.hypot(v.1));
                let (short, long) = (lu.min(lv), lu.max(lv));
                let cos = ((u.0 * v.0 + u.1 * v.1) / (lu * lv).max(1e-6)).abs();
                cos + ((long / short.max(1e-6)) / ASPECT - 1.0).abs()
            })
            .sum();
        if error < best.1 {
            best = (tilt, error);
        }
    }
    best.0
}

/// Contour de la carte, d'après ses deux index opposés ; `tilt` : écrasement vertical de la table.
#[cfg(test)]
fn frame(card: &Card, placement: IndexPlacement, tilt: f32) -> Option<Quad> {
    let (a, b) = opposite_indices(card)?;
    Some(frame_between(a, b, placement, tilt, 1.0, 0.0))
}

/// Contour d'une carte dont les index opposés sont en `a` et `b` ; `scale_factor` et `extra_turn` ajustent la
/// taille et l'angle autour de la valeur déduite.
fn frame_between(
    a: Point,
    b: Point,
    placement: IndexPlacement,
    tilt: f32,
    scale_factor: f32,
    extra_turn: f32,
) -> Quad {
    // On raisonne sur la table vue de dessus (écrasement retiré), puis on le remet sur le contour.
    let flat = |p: Point| Point::new(p.x, p.y / tilt);
    let (a, b) = (flat(a), flat(b));
    // Écart entre les deux index, dans le repère de la carte (largeur 1, hauteur ASPECT).
    let (dx, dy) = (1.0 - 2.0 * placement.x, ASPECT * (1.0 - 2.0 * placement.y));
    let span = dx.hypot(dy);
    let scale = a.distance(b) / span * scale_factor;
    // Angle de la carte : celui de l'écart mesuré, moins celui de l'écart dans le repère de la carte. Peu importe
    // quel index est en haut : la carte retournée de 180° a le même contour.
    let turn = (b.y - a.y).atan2(b.x - a.x) - dy.atan2(dx) + extra_turn;
    let (c, s) = (turn.cos(), turn.sin());
    let center = a.midpoint(b);
    let corner = |u: f32, v: f32| {
        let (x, y) = (u * scale, v * scale);
        Point::new(center.x + c * x - s * y, (center.y + s * x + c * y) * tilt)
    };
    let (hw, hh) = (0.5, ASPECT / 2.0);
    Quad([corner(-hw, -hh), corner(hw, -hh), corner(hw, hh), corner(-hw, hh)])
}

/// Intensité des contours de l'image (différences de luminosité entre voisins).
pub(crate) struct Edges {
    width: usize,
    height: usize,
    values: Vec<f32>,
}

impl Edges {
    pub(crate) fn new(img: &RgbImage) -> Self {
        let (w, h) = (img.width() as usize, img.height() as usize);
        let light: Vec<f32> = img
            .as_raw()
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| f32::from(p[0]) + f32::from(p[1]) + f32::from(p[2]))
            .collect();
        let mut values = vec![0.0; w * h];
        for y in 1..h.saturating_sub(1) {
            for x in 1..w.saturating_sub(1) {
                let gx = light[y * w + x + 1] - light[y * w + x - 1];
                let gy = light[(y + 1) * w + x] - light[(y - 1) * w + x];
                values[y * w + x] = gx.hypot(gy);
            }
        }
        Self {
            width: w,
            height: h,
            values,
        }
    }

    fn at(&self, p: Point) -> f32 {
        if p.x < 0.0 || p.y < 0.0 || p.x as usize >= self.width || p.y as usize >= self.height {
            return 0.0;
        }
        self.values[p.y as usize * self.width + p.x as usize]
    }

    /// Contraste moyen le long des quatre bords (hors des coins arrondis), en gardant le meilleur de trois lignes
    /// voisines (le bord réel tombe entre deux pixels).
    fn along(&self, q: &Quad) -> f32 {
        let c = q.center();
        let mut sum = 0.0;
        let mut n = 0;
        for k in 0..4 {
            let (a, b) = (q.0[k], q.0[(k + 1) % 4]);
            for i in 2..=18 {
                let t = i as f32 / 20.0;
                let p = Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
                let (dx, dy) = (p.x - c.x, p.y - c.y);
                let len = dx.hypot(dy).max(1.0);
                let best = [-1.0_f32, 0.0, 1.0]
                    .iter()
                    .map(|&o| self.at(Point::new(p.x + dx / len * o, p.y + dy / len * o)))
                    .fold(0.0, f32::max);
                sum += best;
                n += 1;
            }
        }
        sum / n.max(1) as f32
    }

    /// Contraste typique de l'intérieur de la carte (médiane de quelques points entre le centre et les coins).
    fn inside(&self, q: &Quad) -> f32 {
        let c = q.center();
        let mut v: Vec<f32> = (0..12)
            .map(|i| {
                let p = q.0[i % 4];
                let t = 0.25 + 0.1 * (i / 4) as f32;
                self.at(Point::new(c.x + (p.x - c.x) * t, c.y + (p.y - c.y) * t))
            })
            .collect();
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    }
}

/// Ajuste le contour d'une carte sur les bords visibles de l'image : taille, écrasement vertical et angle autour
/// des valeurs déduites des index. `None` si aucun contour ne suit franchement des bords.
pub(crate) fn fit(card: &Card, placement: IndexPlacement, tilt: f32, edges: &Edges) -> Option<Quad> {
    let (a, b) = opposite_indices(card)?;
    let mut best: Option<(Quad, f32)> = None;
    for s in 0..=10 {
        let scale = 0.85 + s as f32 * 0.03;
        for t in 0..=8 {
            let squash = (tilt - 0.12 + t as f32 * 0.03).clamp(0.5, 1.05);
            for r in [-0.06_f32, -0.03, 0.0, 0.03, 0.06] {
                let q = frame_between(a, b, placement, squash, scale, r);
                let score = edges.along(&q);
                if best.is_none_or(|(_, s)| score > s) {
                    best = Some((q, score));
                }
            }
        }
    }
    let (quad, score) = best?;
    // Un vrai bord de carte contraste nettement plus que l'intérieur du papier.
    (score > 40.0 && score > 3.0 * edges.inside(&quad)).then_some(quad)
}

/// Part du contour couverte de papier (échantillonnage régulier) : une carte posée là est claire presque
/// partout, les symboles mis à part.
pub(crate) fn paper_share(paper: &[bool], width: usize, height: usize, quad: &Quad) -> f32 {
    let [p0, p1, p2, p3] = quad.0;
    let (mut inside, mut total) = (0, 0);
    for j in 1..12 {
        for i in 1..9 {
            let (u, v) = (i as f32 / 9.0, j as f32 / 12.0);
            let top = Point::new(p0.x + (p1.x - p0.x) * u, p0.y + (p1.y - p0.y) * u);
            let bottom = Point::new(p3.x + (p2.x - p3.x) * u, p3.y + (p2.y - p3.y) * u);
            let (x, y) = (top.x + (bottom.x - top.x) * v, top.y + (bottom.y - top.y) * v);
            total += 1;
            if x >= 0.0 && y >= 0.0 && (x as usize) < width && (y as usize) < height {
                inside += usize::from(paper[y as usize * width + x as usize]);
            }
        }
    }
    inside as f32 / total as f32
}

/// Contours des cartes à deux index qui n'en ont pas encore, avec la part de papier qu'ils couvrent.
pub(crate) fn frames(img: &RgbImage, cards: &[Card]) -> Vec<(usize, Quad)> {
    let placement = IndexPlacement::measured(cards);
    let outlines: Vec<Quad> = cards.iter().filter_map(|c| c.outline).collect();
    // Pas assez de contours pour juger de la perspective : on part d'une vue légèrement plongeante.
    let tilt = if outlines.len() >= 3 {
        estimate_tilt(&outlines)
    } else {
        0.9
    };
    let edges = Edges::new(img);
    let paper = crate::outline::paper(img);
    let (w, h) = (img.width() as usize, img.height() as usize);
    cards
        .iter()
        .enumerate()
        .filter(|(_, c)| c.outline.is_none())
        .filter_map(|(i, c)| fit(c, placement, tilt, &edges).map(|q| (i, q)))
        // Une carte posée là est claire presque partout : sinon, les deux index ne sont pas ceux d'une même carte.
        .filter(|(_, q)| paper_share(&paper, w, h, q) > 0.6)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Corner;

    fn card_with_corners(a: Point, b: Point, size: f32) -> Card {
        let label = "7H".parse().unwrap();
        let corner = |center| Corner {
            center,
            width: size * 0.6,
            height: size * 0.8,
            confidence: 0.9,
            label,
        };
        Card {
            label,
            corners: vec![corner(a), corner(b)],
            confidence: 0.9,
            center: a.midpoint(b),
            outline: None,
            pips: None,
            track: None,
        }
    }

    /// Les deux index d'une carte de largeur `w`, centrée en `center`, tournée de `turn` radians.
    fn indices(center: Point, w: f32, turn: f32, placement: IndexPlacement) -> (Point, Point) {
        let (c, s) = (turn.cos(), turn.sin());
        let at =
            |u: f32, v: f32| Point::new(center.x + c * u * w - s * v * w, center.y + s * u * w + c * v * w);
        let (x, y) = (0.5 - placement.x, ASPECT * (0.5 - placement.y));
        (at(-x, -y), at(x, y))
    }

    #[test]
    fn frame_recovers_a_turned_card() {
        let placement = IndexPlacement::default();
        for turn in [0.0_f32, 0.4, -1.1, 2.5] {
            let (a, b) = indices(Point::new(300.0, 200.0), 100.0, turn, placement);
            let quad = frame(&card_with_corners(a, b, 34.0), placement, 1.0).unwrap();
            assert!(
                quad.center().distance(Point::new(300.0, 200.0)) < 0.5,
                "sens {turn}"
            );
            let short = quad.0[0].distance(quad.0[1]);
            let long = quad.0[1].distance(quad.0[2]);
            assert!(
                (short - 100.0).abs() < 0.5 && (long - 140.0).abs() < 0.5,
                "sens {turn} : {short} × {long}"
            );
            // L'index haut gauche est bien dans le coin de la carte.
            let p = to_card_coords(&quad, a).unwrap();
            let (x, y) = (p.x.min(1.0 - p.x), p.y.min(1.0 - p.y));
            assert!(
                (x - placement.x).abs() < 0.01 && (y - placement.y).abs() < 0.01,
                "sens {turn} : {p:?}"
            );
        }
    }

    #[test]
    fn tilt_is_recovered_from_flattened_cards() {
        // Cartes de 100 × 140 tournées de différents angles, puis la table écrasée verticalement à 0,8.
        let tilt = 0.8_f32;
        let quads: Vec<Quad> = [0.0_f32, 0.5, 1.2, -0.7]
            .iter()
            .map(|&t| {
                let (c, s) = (t.cos(), t.sin());
                let at = |u: f32, v: f32| Point::new(300.0 + c * u - s * v, (200.0 + s * u + c * v) * tilt);
                Quad([at(-50.0, -70.0), at(50.0, -70.0), at(50.0, 70.0), at(-50.0, 70.0)])
            })
            .collect();
        assert!((estimate_tilt(&quads) - tilt).abs() < 0.03);
        assert!((estimate_tilt(&[]) - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn frame_follows_the_tilt() {
        let placement = IndexPlacement::default();
        let (a, b) = indices(Point::new(300.0, 250.0), 100.0, 0.3, placement);
        let squash = |p: Point| Point::new(p.x, p.y * 0.8);
        let quad = frame(&card_with_corners(squash(a), squash(b), 34.0), placement, 0.8).unwrap();
        assert!(quad.center().distance(Point::new(300.0, 200.0)) < 0.5);
        let p = to_card_coords(&quad, squash(a)).unwrap();
        assert!((p.x.min(1.0 - p.x) - placement.x).abs() < 0.01);
    }

    #[test]
    fn two_readings_of_the_same_corner_give_no_frame() {
        let card = card_with_corners(Point::new(100.0, 100.0), Point::new(104.0, 102.0), 14.0);
        assert!(frame(&card, IndexPlacement::default(), 1.0).is_none());
    }

    #[test]
    fn paper_share_counts_the_card() {
        let (w, h) = (200, 200);
        let paper: Vec<bool> = (0..w * h).map(|i| (i % w) < 100).collect();
        let left = Quad([
            Point::new(10.0, 10.0),
            Point::new(90.0, 10.0),
            Point::new(90.0, 190.0),
            Point::new(10.0, 190.0),
        ]);
        let right = Quad([
            Point::new(110.0, 10.0),
            Point::new(190.0, 10.0),
            Point::new(190.0, 190.0),
            Point::new(110.0, 190.0),
        ]);
        assert!(paper_share(&paper, w, h, &left) > 0.95);
        assert!(paper_share(&paper, w, h, &right) < 0.05);
    }
}
