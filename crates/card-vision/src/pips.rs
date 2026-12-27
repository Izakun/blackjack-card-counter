//! Lecture d'une carte par les symboles du centre (carte redressée par [`crate::outline`]).
//!
//! La disposition des symboles est la même dans tous les jeux standard : un seul au centre pour l'as, deux
//! colonnes et une colonne centrale pour les autres, un grand dessin pour les figures. Elle se lit encore quand
//! l'index du coin est trop petit, flou, taché ou caché, car les symboles sont deux à trois fois plus grands.

use image::RgbImage;

use crate::label::{Rank, Suit};
use crate::outline::{CARD_H, CARD_W};

/// Ce que montre le centre de la carte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipKind {
    /// Une carte de l'as au 10.
    Number(Rank),
    /// Une figure (valet, dame ou roi : le centre ne dit pas laquelle).
    Face,
}

/// Lecture par les symboles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PipReading {
    /// Hauteur, ou figure.
    pub kind: PipKind,
    /// Couleur d'après la teinte et la forme des symboles, avec sa confiance (pas pour les figures).
    pub suit: Option<(Suit, f32)>,
    /// Confiance dans `kind`, entre 0 et 1.
    pub confidence: f32,
    /// Nombre de symboles comptés.
    pub pips: usize,
}

/// Colonnes et rangées des symboles, en fraction de la carte.
const L: f32 = 0.30;
const C: f32 = 0.50;
const R: f32 = 0.70;

/// Disposition standard des symboles, de l'as au 10.
fn layout(rank: Rank) -> &'static [(f32, f32)] {
    match rank {
        Rank::Ace => &[(C, 0.5)],
        Rank::Two => &[(C, 0.2), (C, 0.8)],
        Rank::Three => &[(C, 0.2), (C, 0.5), (C, 0.8)],
        Rank::Four => &[(L, 0.2), (R, 0.2), (L, 0.8), (R, 0.8)],
        Rank::Five => &[(L, 0.2), (R, 0.2), (C, 0.5), (L, 0.8), (R, 0.8)],
        Rank::Six => &[(L, 0.2), (R, 0.2), (L, 0.5), (R, 0.5), (L, 0.8), (R, 0.8)],
        Rank::Seven => &[
            (L, 0.2),
            (R, 0.2),
            (C, 0.35),
            (L, 0.5),
            (R, 0.5),
            (L, 0.8),
            (R, 0.8),
        ],
        Rank::Eight => &[
            (L, 0.2),
            (R, 0.2),
            (C, 0.35),
            (L, 0.5),
            (R, 0.5),
            (C, 0.65),
            (L, 0.8),
            (R, 0.8),
        ],
        Rank::Nine => &[
            (L, 0.2),
            (R, 0.2),
            (L, 0.4),
            (R, 0.4),
            (C, 0.5),
            (L, 0.6),
            (R, 0.6),
            (L, 0.8),
            (R, 0.8),
        ],
        Rank::Ten => &[
            (L, 0.2),
            (R, 0.2),
            (C, 0.3),
            (L, 0.4),
            (R, 0.4),
            (L, 0.6),
            (R, 0.6),
            (C, 0.7),
            (L, 0.8),
            (R, 0.8),
        ],
        Rank::Jack | Rank::Queen | Rank::King => &[],
    }
}

const NUMBERS: [Rank; 10] = [
    Rank::Ace,
    Rank::Two,
    Rank::Three,
    Rank::Four,
    Rank::Five,
    Rank::Six,
    Rank::Seven,
    Rank::Eight,
    Rank::Nine,
    Rank::Ten,
];

/// Une tache d'encre au centre de la carte.
#[derive(Debug, Clone)]
struct Blob {
    pixels: Vec<(u32, u32)>,
    /// Centre, en fraction de la carte.
    cx: f32,
    cy: f32,
    /// Boîte englobante, en pixels.
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    /// Rougeur moyenne (rouge moins la moyenne vert-bleu).
    redness: f32,
}

impl Blob {
    fn width(&self) -> u32 {
        self.x1 - self.x0 + 1
    }

    fn height(&self) -> u32 {
        self.y1 - self.y0 + 1
    }

    fn fill(&self) -> f32 {
        self.pixels.len() as f32 / (self.width() * self.height()) as f32
    }
}

/// Encre : nettement plus sombre que le papier, ou franchement rouge.
fn ink_mask(card: &RgbImage) -> Vec<bool> {
    let light = |p: &[u8]| (f32::from(p[0]) + f32::from(p[1]) + f32::from(p[2])) / 3.0;
    let mut levels: Vec<u8> = card
        .as_raw()
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| light(p) as u8)
        .collect();
    let mid = levels.len() / 2;
    let paper = f32::from(*levels.select_nth_unstable(mid).1).max(40.0);
    card.as_raw()
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| {
            let redness = f32::from(p[0]) - f32::midpoint(f32::from(p[1]), f32::from(p[2]));
            light(p) < 0.72 * paper || redness > 0.2 * paper
        })
        .collect()
}

/// Taches d'encre (voisinage à 8), hors de la bordure de la carte.
fn blobs(card: &RgbImage) -> Vec<Blob> {
    let (w, h) = (CARD_W as usize, CARD_H as usize);
    let ink = ink_mask(card);
    let border = 3;
    let mut seen = vec![false; ink.len()];
    let mut out = Vec::new();
    for start in 0..ink.len() {
        let (sx, sy) = (start % w, start / w);
        if !ink[start] || seen[start] || sx < border || sy < border || sx >= w - border || sy >= h - border {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![start];
        let mut pixels = Vec::new();
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            pixels.push((x as u32, y as u32));
            for dy in -1_i64..=1 {
                for dx in -1_i64..=1 {
                    let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                    if nx < border as i64
                        || ny < border as i64
                        || nx >= (w - border) as i64
                        || ny >= (h - border) as i64
                    {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if ink[j] && !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        let n = pixels.len() as f32;
        let (x0, x1) = pixels
            .iter()
            .fold((u32::MAX, 0), |(a, b), &(x, _)| (a.min(x), b.max(x)));
        let (y0, y1) = pixels
            .iter()
            .fold((u32::MAX, 0), |(a, b), &(_, y)| (a.min(y), b.max(y)));
        let redness = pixels
            .iter()
            .map(|&(x, y)| {
                let p = card.get_pixel(x, y).0;
                f32::from(p[0]) - f32::midpoint(f32::from(p[1]), f32::from(p[2]))
            })
            .sum::<f32>()
            / n;
        out.push(Blob {
            cx: pixels.iter().map(|&(x, _)| x as f32 + 0.5).sum::<f32>() / n / CARD_W as f32,
            cy: pixels.iter().map(|&(_, y)| y as f32 + 0.5).sum::<f32>() / n / CARD_H as f32,
            pixels,
            x0,
            y0,
            x1,
            y1,
            redness,
        });
    }
    out
}

/// Écart moyen, dans les deux sens, entre les taches et une disposition (et la même retournée de 180°).
fn layout_cost(points: &[(f32, f32)], rank: Rank) -> f32 {
    let mut best = f32::INFINITY;
    for flipped in [false, true] {
        let target: Vec<(f32, f32)> = layout(rank)
            .iter()
            .map(|&(x, y)| if flipped { (1.0 - x, 1.0 - y) } else { (x, y) })
            .collect();
        let nearest = |p: (f32, f32), set: &[(f32, f32)]| {
            set.iter()
                .map(|q| (p.0 - q.0).hypot((p.1 - q.1) * 0.75))
                .fold(f32::INFINITY, f32::min)
        };
        let forward = target.iter().map(|&t| nearest(t, points)).sum::<f32>() / target.len() as f32;
        let backward = points.iter().map(|&p| nearest(p, &target)).sum::<f32>() / points.len() as f32;
        let count = points.len().abs_diff(target.len()) as f32 * 0.06;
        best = best.min(forward + backward + count);
    }
    best
}

/// Lit le centre d'une carte redressée ; `None` si on n'y voit rien d'exploitable.
#[must_use]
pub fn read_pips(card: &RgbImage) -> Option<PipReading> {
    if card.dimensions() != (CARD_W, CARD_H) {
        return None;
    }
    // Les index sont près des bords gauche et droit : on ne garde que le centre de la carte.
    let central: Vec<Blob> = blobs(card)
        .into_iter()
        .filter(|b| (0.19..0.81).contains(&b.cx))
        .collect();
    let largest = central.iter().map(|b| b.pixels.len()).max()?;
    let min_area = (largest as f32 * 0.3).max(CARD_W as f32 * CARD_H as f32 * 0.0015) as usize;
    let mut significant: Vec<Blob> = central
        .into_iter()
        .filter(|b| b.pixels.len() >= min_area)
        .collect();
    significant.sort_by_key(|b| std::cmp::Reverse(b.pixels.len()));

    // Une figure : un dessin qui occupe une bonne part du centre (plus grand que le symbole d'un as).
    let face = significant
        .iter()
        .any(|b| b.height() as f32 > 0.42 * CARD_H as f32 || b.width() as f32 > 0.5 * CARD_W as f32);
    if face {
        return Some(PipReading {
            kind: PipKind::Face,
            suit: None,
            confidence: 0.8,
            pips: 0,
        });
    }
    // L'as : une seule grande tache pleine, au centre.
    if let [only] = significant.as_slice()
        && (only.cx - 0.5).abs() < 0.1
        && (only.cy - 0.5).abs() < 0.12
        && only.fill() > 0.35
    {
        return Some(PipReading {
            kind: PipKind::Number(Rank::Ace),
            suit: suit_of(&significant),
            confidence: 0.9,
            pips: 1,
        });
    }
    if significant.len() < 2 || significant.len() > 12 {
        return None;
    }
    let points: Vec<(f32, f32)> = significant.iter().map(|b| (b.cx, b.cy)).collect();
    let mut costs: Vec<(Rank, f32)> = NUMBERS.iter().map(|&r| (r, layout_cost(&points, r))).collect();
    costs.sort_by(|a, b| a.1.total_cmp(&b.1));
    let (rank, best) = costs[0];
    let margin = costs[1].1 - best;
    let confidence = ((1.0 - best / 0.16).clamp(0.0, 1.0) * (margin / 0.05).clamp(0.3, 1.0)).clamp(0.0, 1.0);
    Some(PipReading {
        kind: PipKind::Number(rank),
        suit: suit_of(&significant),
        confidence,
        pips: points.len(),
    })
}

/// Couleur des symboles : rouge ou noir d'après la teinte, puis la forme départage carreau et cœur, pique et
/// trèfle.
fn suit_of(blobs: &[Blob]) -> Option<(Suit, f32)> {
    let sample: Vec<&Blob> = blobs.iter().take(4).collect();
    if sample.is_empty() {
        return None;
    }
    let redness = sample.iter().map(|b| b.redness).sum::<f32>() / sample.len() as f32;
    // Couleurs possibles d'après la teinte : (étroite aux deux bouts, large à un bout).
    let candidates = if redness > 35.0 {
        [Suit::Diamonds, Suit::Hearts]
    } else {
        [Suit::Spades, Suit::Clubs]
    };
    let score = |suit: Suit| {
        let template = template(suit);
        let flipped = flip(&template);
        sample
            .iter()
            .map(|b| {
                let shape = normalized(b);
                iou(&shape, &template).max(iou(&shape, &flipped))
            })
            .sum::<f32>()
            / sample.len() as f32
    };
    // Bout le plus large du symbole : le cœur (deux lobes) et le trèfle (un lobe) sont larges à un bout ; le
    // carreau et le pique sont étroits aux deux. Plus fiable que la forme entière sur de petits symboles.
    let ends = sample.iter().map(|b| widest_end(b)).sum::<f32>() / sample.len() as f32;
    let threshold = if redness > 35.0 { 0.45 } else { 0.38 };
    // Indice « large à un bout » : de −1 (étroit, carreau ou pique) à +1 (large, cœur ou trèfle).
    let mut lean = ((ends - threshold) / 0.12).clamp(-1.0, 1.0);
    if redness <= 35.0 {
        // Noirs : la compacité s'ajoute (pique plein vers 0,85, trèfle creux vers 0,78).
        let solid = sample.iter().map(|b| solidity(b)).sum::<f32>() / sample.len() as f32;
        lean = (0.5 * lean + 0.5 * ((0.815 - solid) / 0.035).clamp(-1.0, 1.0)).clamp(-1.0, 1.0);
    }
    let by_ends = if lean > 0.0 { candidates[1] } else { candidates[0] };
    let ends_sure = lean.abs();
    let (a, b) = (score(candidates[0]), score(candidates[1]));
    let by_shape = if a >= b { candidates[0] } else { candidates[1] };
    let shape_sure = ((a - b).abs() * 4.0).clamp(0.0, 1.0);
    // Les deux critères d'accord : sûr ; en désaccord, le bout le plus large l'emporte s'il est net.
    let (suit, sure) = if by_ends == by_shape {
        (by_ends, 0.6 + 0.39 * ends_sure.max(shape_sure))
    } else if ends_sure >= shape_sure {
        (by_ends, 0.5 + 0.3 * (ends_sure - shape_sure))
    } else {
        (by_shape, 0.5 + 0.3 * (shape_sure - ends_sure))
    };
    Some((suit, sure.clamp(0.5, 0.99)))
}

/// Compacité : part de l'enveloppe convexe de la tache réellement occupée. Le trèfle (trois lobes et une tige)
/// laisse plus de creux que le pique.
fn solidity(b: &Blob) -> f32 {
    let mut points: Vec<(f32, f32)> = b.pixels.iter().map(|&(x, y)| (x as f32, y as f32)).collect();
    // Enveloppe des carrés de pixels : on ajoute les quatre coins de chaque pixel de bord.
    let extra: Vec<(f32, f32)> = points
        .iter()
        .flat_map(|&(x, y)| [(x + 1.0, y), (x, y + 1.0), (x + 1.0, y + 1.0)])
        .collect();
    points.extend(extra);
    points.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    points.dedup();
    let cross =
        |o: (f32, f32), a: (f32, f32), c: (f32, f32)| (a.0 - o.0) * (c.1 - o.1) - (a.1 - o.1) * (c.0 - o.0);
    let mut hull: Vec<(f32, f32)> = Vec::new();
    for pass in 0..2 {
        let start = hull.len();
        let order: Vec<(f32, f32)> = if pass == 0 {
            points.clone()
        } else {
            points.iter().rev().copied().collect()
        };
        for p in order {
            while hull.len() >= start + 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    let n = hull.len();
    let area = (0..n)
        .map(|i| hull[i].0 * hull[(i + 1) % n].1 - hull[(i + 1) % n].0 * hull[i].1)
        .sum::<f32>()
        .abs()
        / 2.0;
    if area > 0.0 {
        b.pixels.len() as f32 / area
    } else {
        1.0
    }
}

/// Largeur relative de la tache à 15 % de sa hauteur depuis chaque bout ; la plus grande des deux.
fn widest_end(b: &Blob) -> f32 {
    let (h, w) = (b.height() as f32, b.width() as f32);
    let row_width = |y: u32| {
        let xs: Vec<u32> = b.pixels.iter().filter(|p| p.1 == y).map(|p| p.0).collect();
        match (xs.iter().min(), xs.iter().max()) {
            (Some(&lo), Some(&hi)) => (hi - lo + 1) as f32 / w,
            _ => 0.0,
        }
    };
    let top = b.y0 + (0.15 * h) as u32;
    let bottom = b.y1.saturating_sub((0.15 * h) as u32);
    row_width(top).max(row_width(bottom))
}

/// Côté des masques de forme.
const SHAPE: usize = 16;

/// Masque de la tache, recadré sur sa boîte englobante mise au carré.
fn normalized(b: &Blob) -> Vec<bool> {
    let (w, h) = (b.width() as f32, b.height() as f32);
    let side = w.max(h);
    let (ox, oy) = (b.x0 as f32 - (side - w) / 2.0, b.y0 as f32 - (side - h) / 2.0);
    let mut grid = vec![false; SHAPE * SHAPE];
    let set: std::collections::HashSet<(u32, u32)> = b.pixels.iter().copied().collect();
    for j in 0..SHAPE {
        for i in 0..SHAPE {
            let x = ox + (i as f32 + 0.5) / SHAPE as f32 * side;
            let y = oy + (j as f32 + 0.5) / SHAPE as f32 * side;
            grid[j * SHAPE + i] = x >= 0.0 && y >= 0.0 && set.contains(&(x as u32, y as u32));
        }
    }
    grid
}

fn flip(mask: &[bool]) -> Vec<bool> {
    (0..SHAPE * SHAPE)
        .map(|k| mask[(SHAPE - 1 - k / SHAPE) * SHAPE + k % SHAPE])
        .collect()
}

fn iou(a: &[bool], b: &[bool]) -> f32 {
    let (inter, union) = a.iter().zip(b).fold((0, 0), |(i, u), (&x, &y)| {
        (i + usize::from(x && y), u + usize::from(x || y))
    });
    if union == 0 {
        0.0
    } else {
        inter as f32 / union as f32
    }
}

/// Forme de référence d'une couleur (cercles et polygones, en coordonnées −0,5..0,5), recadrée comme les taches.
fn template(suit: Suit) -> Vec<bool> {
    type Circle = (f32, f32, f32);
    type Shapes = (&'static [Circle], &'static [&'static [(f32, f32)]]);
    let (circles, polygons): Shapes = match suit {
        Suit::Diamonds => (&[], &[&[(0.0, -0.5), (0.36, 0.0), (0.0, 0.5), (-0.36, 0.0)]]),
        Suit::Hearts => (
            &[(-0.22, -0.17, 0.25), (0.22, -0.17, 0.25)],
            &[&[(-0.46, -0.08), (0.46, -0.08), (0.0, 0.48)]],
        ),
        Suit::Spades => (
            &[(-0.21, 0.08, 0.23), (0.21, 0.08, 0.23)],
            &[
                &[(-0.43, 0.0), (0.0, -0.5), (0.43, 0.0)],
                &[(0.0, 0.1), (0.15, 0.5), (-0.15, 0.5)],
            ],
        ),
        Suit::Clubs => (
            &[
                (0.0, -0.24, 0.21),
                (-0.23, 0.08, 0.21),
                (0.23, 0.08, 0.21),
                (0.0, 0.0, 0.12),
            ],
            &[&[(0.0, 0.02), (0.15, 0.5), (-0.15, 0.5)]],
        ),
    };
    let inside_polygon = |p: (f32, f32), poly: &[(f32, f32)]| {
        let n = poly.len();
        let sign = |i: usize| {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
        };
        let s: Vec<f32> = (0..n).map(sign).collect();
        s.iter().all(|&v| v >= 0.0) || s.iter().all(|&v| v <= 0.0)
    };
    // Rendu fin, puis recadrage sur la boîte englobante, comme pour une tache.
    let fine = 64;
    let mut pixels = Vec::new();
    for j in 0..fine {
        for i in 0..fine {
            let p = (
                (i as f32 + 0.5) / fine as f32 - 0.5,
                (j as f32 + 0.5) / fine as f32 - 0.5,
            );
            let hit = circles.iter().any(|&(cx, cy, r)| (p.0 - cx).hypot(p.1 - cy) <= r)
                || polygons.iter().any(|poly| inside_polygon(p, poly));
            if hit {
                pixels.push((i as u32, j as u32));
            }
        }
    }
    let (x0, x1) = pixels
        .iter()
        .fold((u32::MAX, 0), |(a, b), &(x, _)| (a.min(x), b.max(x)));
    let (y0, y1) = pixels
        .iter()
        .fold((u32::MAX, 0), |(a, b), &(_, y)| (a.min(y), b.max(y)));
    normalized(&Blob {
        pixels,
        cx: 0.5,
        cy: 0.5,
        x0,
        y0,
        x1,
        y1,
        redness: 0.0,
    })
}

#[cfg(test)]
mod tests {
    use image::Rgb;

    use super::*;

    /// Carte redressée de test : papier, index à gauche et à droite, symboles d'une couleur disposés comme `rank`.
    fn card(rank: Rank, suit: Suit, size: f32) -> RgbImage {
        let ink = if suit.is_red() {
            [200, 30, 40]
        } else {
            [25, 25, 25]
        };
        let template = template(suit);
        let (w, h) = (CARD_W as f32, CARD_H as f32);
        let side = size * w;
        RgbImage::from_fn(CARD_W, CARD_H, |x, y| {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // Index : un trait épais en haut à gauche et en bas à droite.
            let index = (fx < 0.14 * w && fy > 0.04 * h && fy < 0.22 * h)
                || (fx > 0.86 * w && fy > 0.78 * h && fy < 0.96 * h);
            let pip = layout(rank).iter().any(|&(px, py)| {
                let (dx, dy) = (fx - px * w, fy - py * h);
                if dx.abs() >= side / 2.0 || dy.abs() >= side / 2.0 {
                    return false;
                }
                let flipped = py > 0.5;
                let i = (((dx / side) + 0.5) * SHAPE as f32) as usize;
                let mut j = (((dy / side) + 0.5) * SHAPE as f32) as usize;
                if flipped {
                    j = SHAPE - 1 - j.min(SHAPE - 1);
                }
                template[j.min(SHAPE - 1) * SHAPE + i.min(SHAPE - 1)]
            });
            Rgb(if index || pip { ink } else { [246, 245, 240] })
        })
    }

    #[test]
    fn every_number_card_is_counted() {
        for rank in NUMBERS {
            for suit in Suit::ALL {
                let size = if rank == Rank::Ace { 0.42 } else { 0.16 };
                let reading = read_pips(&card(rank, suit, size))
                    .unwrap_or_else(|| panic!("{rank:?} {suit:?} : rien lu"));
                assert_eq!(reading.kind, PipKind::Number(rank), "{rank:?} {suit:?}");
                assert!(
                    reading.confidence > 0.5,
                    "{rank:?} {suit:?} : confiance {}",
                    reading.confidence
                );
                let (found, _) = reading.suit.unwrap();
                assert_eq!(found, suit, "{rank:?} {suit:?}");
            }
        }
    }

    #[test]
    fn spades_and_clubs_differ_by_solidity() {
        let shape = |suit| {
            let b = blobs(&card(Rank::Ace, suit, 0.42));
            let pip = b
                .into_iter()
                .filter(|b| (0.19..0.81).contains(&b.cx))
                .max_by_key(|b| b.pixels.len())
                .unwrap();
            solidity(&pip)
        };
        let (spade, club) = (shape(Suit::Spades), shape(Suit::Clubs));
        assert!(
            spade > 0.815 && club < 0.815,
            "pique {spade:.2}, trèfle {club:.2}"
        );
    }

    #[test]
    fn three_and_five_are_not_confused() {
        // Le cas qui a motivé ce module : un 3 lu comme un 5 sur son index.
        let three = read_pips(&card(Rank::Three, Suit::Spades, 0.16)).unwrap();
        let five = read_pips(&card(Rank::Five, Suit::Spades, 0.16)).unwrap();
        assert_eq!(
            (three.kind, five.kind),
            (PipKind::Number(Rank::Three), PipKind::Number(Rank::Five))
        );
    }

    #[test]
    fn a_large_drawing_is_a_face_card() {
        let mut img = card(Rank::Ace, Suit::Hearts, 0.0);
        for y in 30..140 {
            for x in 30..90 {
                if x == 30 || x == 89 || y == 30 || y == 139 || (x + y) % 9 < 3 {
                    img.put_pixel(x, y, Rgb([40, 60, 160]));
                }
            }
        }
        assert_eq!(read_pips(&img).map(|r| r.kind), Some(PipKind::Face));
    }

    #[test]
    fn blank_card_reads_nothing() {
        assert!(read_pips(&RgbImage::from_pixel(CARD_W, CARD_H, Rgb([245, 245, 245]))).is_none());
    }
}
