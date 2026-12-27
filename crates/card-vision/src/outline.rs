//! Contours de cartes : zones de papier en forme de quadrilatère (une carte vue en perspective), et redressement.
//!
//! On repère le papier (clair et peu coloré, quel que soit l'éclairage), on regroupe ses pixels en zones, et on
//! garde celles qui ont la forme d'une carte entière. Les cartes en éventail, dont les papiers se touchent,
//! forment une seule zone qui n'a pas cette forme : elles restent lues par leurs coins.

use image::{Rgb, RgbImage};

use crate::geometry::Point;
use crate::imaging::Bilinear;

/// Taille d'une carte redressée.
pub(crate) const CARD_W: u32 = 120;
pub(crate) const CARD_H: u32 = 168;

/// Plus petite carte cherchée, en pixels de surface.
const MIN_AREA: usize = 600;

/// Quadrilatère d'une carte, coins dans l'ordre : haut gauche, haut droit, bas droit, bas gauche (côté court en
/// haut ; une carte retournée de 180° donne le même ordre à l'envers, sans conséquence pour la lecture).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quad(pub [Point; 4]);

impl Quad {
    /// Centre (moyenne des coins).
    #[must_use]
    pub fn center(&self) -> Point {
        let p = &self.0;
        Point::new(
            (p[0].x + p[1].x + p[2].x + p[3].x) / 4.0,
            (p[0].y + p[1].y + p[2].y + p[3].y) / 4.0,
        )
    }

    /// Diagonale moyenne.
    #[must_use]
    pub fn diagonal(&self) -> f32 {
        f32::midpoint(self.0[0].distance(self.0[2]), self.0[1].distance(self.0[3]))
    }

    /// Surface (formule du lacet).
    #[must_use]
    pub fn area(&self) -> f32 {
        polygon_area(&self.0)
    }

    /// Le point est-il dans le quadrilatère (supposé convexe) ?
    #[must_use]
    pub fn contains(&self, p: Point) -> bool {
        let sign = |a: Point, b: Point| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
        let s: Vec<f32> = (0..4).map(|i| sign(self.0[i], self.0[(i + 1) % 4])).collect();
        s.iter().all(|&v| v >= 0.0) || s.iter().all(|&v| v <= 0.0)
    }

    /// Le même quadrilatère, tourné d'un quart de tour (le côté qui était à droite passe en haut). Vue de face sur
    /// une table, une carte posée en hauteur peut paraître plus large que haute : on lit alors les deux sens.
    #[must_use]
    pub fn quarter_turn(&self) -> Self {
        Self([self.0[1], self.0[2], self.0[3], self.0[0]])
    }

    /// Le même quadrilatère, agrandi de `factor` autour de son centre.
    #[must_use]
    pub fn scaled(&self, factor: f32) -> Self {
        let c = self.center();
        Self(
            self.0
                .map(|p| Point::new(c.x + (p.x - c.x) * factor, c.y + (p.y - c.y) * factor)),
        )
    }
}

fn polygon_area(points: &[Point]) -> f32 {
    let n = points.len();
    (0..n)
        .map(|i| points[i].x * points[(i + 1) % n].y - points[(i + 1) % n].x * points[i].y)
        .sum::<f32>()
        .abs()
        / 2.0
}

/// Pixels de papier : clairs (par rapport aux plus clairs de l'image, pour suivre l'éclairage) et peu colorés.
pub(crate) fn paper(img: &RgbImage) -> Vec<bool> {
    let light = |p: &[u8]| (u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2])) as f32 / 3.0;
    let mut levels: Vec<u8> = img
        .as_raw()
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| light(p) as u8)
        .collect();
    let k = (levels.len() * 99 / 100).min(levels.len().saturating_sub(1));
    let reference = f32::from(*levels.select_nth_unstable(k).1).max(60.0);
    img.as_raw()
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| {
            let (lo, hi) = (
                p.iter().min().copied().unwrap_or(0),
                p.iter().max().copied().unwrap_or(0),
            );
            light(p) > 0.68 * reference && f32::from(hi - lo) < 0.25 * f32::from(hi).max(1.0)
        })
        .collect()
}

/// Rognage du papier : un pixel reste du papier si tous ses voisins à moins de `radius` (en carré) le sont.
/// Deux cartes qui se touchent ne sont souvent reliées que par un liseré ou une ombre de quelques pixels.
fn erode(mask: &[bool], width: usize, height: usize, radius: usize) -> Vec<bool> {
    // Deux passes (lignes puis colonnes) : un carré de côté 2 × radius + 1.
    let pass = |m: &[bool], horizontal: bool| -> Vec<bool> {
        let mut out = vec![false; m.len()];
        for y in 0..height {
            for x in 0..width {
                let ok = (0..=2 * radius).all(|k| {
                    let (nx, ny) = if horizontal {
                        ((x + k).wrapping_sub(radius), y)
                    } else {
                        (x, (y + k).wrapping_sub(radius))
                    };
                    nx < width && ny < height && m[ny * width + nx]
                });
                out[y * width + x] = ok;
            }
        }
        out
    };
    pass(&pass(mask, true), false)
}

/// Zones de papier d'un seul tenant (voisinage à 4), avec leur nombre de pixels.
fn components(mask: &[bool], width: usize, height: usize) -> Vec<(Vec<(u32, u32)>, usize)> {
    let mut seen = vec![false; mask.len()];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..mask.len() {
        if !mask[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let mut boundary = Vec::new();
        let mut count = 0;
        while let Some(i) = stack.pop() {
            count += 1;
            let (x, y) = (i % width, i / width);
            let mut edge = false;
            for (nx, ny) in [
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x, y.wrapping_sub(1)),
                (x, y + 1),
            ] {
                if nx >= width || ny >= height {
                    edge = true;
                    continue;
                }
                let j = ny * width + nx;
                if !mask[j] {
                    edge = true;
                } else if !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            }
            if edge {
                boundary.push((x as u32, y as u32));
            }
        }
        if count >= MIN_AREA {
            out.push((boundary, count));
        }
    }
    out
}

/// Enveloppe convexe (chaîne monotone), sens trigonométrique.
fn convex_hull(mut points: Vec<Point>) -> Vec<Point> {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let cross = |o: Point, a: Point, b: Point| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
    let mut hull: Vec<Point> = Vec::with_capacity(points.len() * 2);
    for pass in 0..2 {
        let start = hull.len();
        let iter: Box<dyn Iterator<Item = &Point>> = if pass == 0 {
            Box::new(points.iter())
        } else {
            Box::new(points.iter().rev())
        };
        for &p in iter {
            while hull.len() >= start + 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    hull
}

/// Quadrilatère de plus grande surface dont les coins sont des sommets de l'enveloppe : indices des sommets.
fn largest_quad(hull: &[Point]) -> Option<[usize; 4]> {
    // Au-delà de 48 sommets, on en garde un sur deux (ou trois) : le résultat change à peine.
    let step = hull.len().div_ceil(48).max(1);
    let idx: Vec<usize> = (0..hull.len()).step_by(step).collect();
    let n = idx.len();
    if n < 4 {
        return None;
    }
    let mut best: Option<([usize; 4], f32)> = None;
    for a in 0..n {
        for b in a + 1..n {
            for c in b + 1..n {
                for d in c + 1..n {
                    let q = [idx[a], idx[b], idx[c], idx[d]];
                    let area = polygon_area(&q.map(|i| hull[i]));
                    if best.is_none_or(|(_, s)| area > s) {
                        best = Some((q, area));
                    }
                }
            }
        }
    }
    best.map(|(q, _)| q)
}

/// Intersection des droites (a, b) et (c, d).
fn intersect(a: Point, b: Point, c: Point, d: Point) -> Option<Point> {
    let (r, s) = ((b.x - a.x, b.y - a.y), (d.x - c.x, d.y - c.y));
    let denom = r.0 * s.1 - r.1 * s.0;
    if denom.abs() < 1e-6 {
        return None;
    }
    let t = ((c.x - a.x) * s.1 - (c.y - a.y) * s.0) / denom;
    Some(Point::new(a.x + t * r.0, a.y + t * r.1))
}

/// Vrais coins d'une carte aux coins arrondis : entre deux sommets choisis, le bord droit est le plus long
/// segment de l'enveloppe ; les coins sont à l'intersection de deux bords voisins.
fn sharpen(hull: &[Point], chosen: [usize; 4]) -> [Point; 4] {
    let n = hull.len();
    let edge = |from: usize, to: usize| {
        let mut best = (from, (from + 1) % n);
        let mut k = from;
        while k != to {
            let next = (k + 1) % n;
            if hull[k].distance(hull[next]) > hull[best.0].distance(hull[best.1]) {
                best = (k, next);
            }
            k = next;
        }
        (hull[best.0], hull[best.1])
    };
    let edges: Vec<(Point, Point)> = (0..4).map(|i| edge(chosen[i], chosen[(i + 1) % 4])).collect();
    let rough = chosen.map(|i| hull[i]);
    let diag = rough[0].distance(rough[2]).max(1.0);
    let mut sharp = rough;
    for i in 0..4 {
        // Le coin i est entre le bord (i - 1) et le bord i.
        let (a, b) = edges[(i + 3) % 4];
        let (c, d) = edges[i];
        if let Some(p) = intersect(a, b, c, d).filter(|p| p.distance(rough[i]) < 0.25 * diag) {
            sharp[i] = p;
        }
    }
    sharp
}

/// Ordonne les coins pour que le côté court soit en haut.
fn portrait(q: [Point; 4]) -> Quad {
    let side = |i: usize| q[i].distance(q[(i + 1) % 4]);
    if f32::midpoint(side(0), side(2)) <= f32::midpoint(side(1), side(3)) {
        Quad(q)
    } else {
        Quad([q[1], q[2], q[3], q[0]])
    }
}

/// Contours de cartes entières vues dans l'image.
#[must_use]
pub fn find_card_outlines(img: &RgbImage) -> Vec<Quad> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let paper = paper(img);
    let mut quads: Vec<Quad> = Vec::new();
    // Rognage de plus en plus fort : des cartes qui se touchent à peine se séparent dès le premier, celles qui se
    // chevauchent un peu seulement aux suivants. Une carte déjà trouvée n'est pas reprise.
    for radius in ERODE_STEPS {
        let mask = erode(&paper, w, h, radius);
        for quad in card_shapes(&mask, w, h, radius) {
            let duplicate = quads
                .iter()
                .any(|q| q.center().distance(quad.center()) < 0.2 * q.diagonal());
            if !duplicate {
                quads.push(quad);
            }
        }
    }
    quads
}

/// Épaisseurs de rognage essayées, en pixels.
const ERODE_STEPS: [usize; 4] = [2, 4, 7, 11];

/// Zones de papier en forme de carte entière dans `mask` (rogné de `radius` pixels, rendus au contour).
fn card_shapes(mask: &[bool], w: usize, h: usize, radius: usize) -> Vec<Quad> {
    let mut quads = Vec::new();
    for (boundary, count) in components(mask, w, h) {
        // Une zone qui touche le bord de l'image est peut-être une carte coupée : on ne s'y fie pas.
        if boundary
            .iter()
            .any(|&(x, y)| x == 0 || y == 0 || x as usize == w - 1 || y as usize == h - 1)
        {
            continue;
        }
        let hull = convex_hull(
            boundary
                .iter()
                .map(|&(x, y)| Point::new(x as f32 + 0.5, y as f32 + 0.5))
                .collect(),
        );
        let Some(chosen) = largest_quad(&hull) else {
            continue;
        };
        let quad = portrait(sharpen(&hull, chosen));
        let (hull_area, quad_area) = (polygon_area(&hull), quad.area());
        let side = |i: usize| quad.0[i].distance(quad.0[(i + 1) % 4]);
        let aspect = f32::midpoint(side(0), side(2)) / f32::midpoint(side(1), side(3)).max(1.0);
        // Forme d'une carte : l'enveloppe est presque le quadrilatère, le papier la remplit en grande partie
        // (les symboles font des trous), et les côtés sont dans les proportions d'une carte, perspective comprise.
        let card_like = quad_area > 0.0
            && (0.9..1.04).contains(&(hull_area / quad_area))
            && count as f32 / hull_area.max(1.0) > 0.55
            && (0.45..0.95).contains(&aspect);
        if card_like && !surrounded_by_paper(mask, w, h, &quad) {
            // Le rognage a retiré `radius` pixels tout autour : on les rend au contour.
            let grow = 1.0 + 2.0 * radius as f32 * std::f32::consts::SQRT_2 / quad.diagonal().max(1.0);
            quads.push(quad.scaled(grow));
        }
    }
    quads
}

/// L'anneau juste à l'extérieur du contour est-il surtout du papier ? C'est le cas du cadre d'une figure, vu à
/// l'intérieur d'une carte, et pas d'une carte posée sur le tapis.
fn surrounded_by_paper(mask: &[bool], width: usize, height: usize, quad: &Quad) -> bool {
    let ring = quad.scaled(1.12);
    let (mut paper, mut total) = (0, 0);
    for k in 0..4 {
        let (a, b) = (ring.0[k], ring.0[(k + 1) % 4]);
        for i in 0..40 {
            let t = i as f32 / 40.0;
            let (x, y) = (a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
            if x >= 0.0 && y >= 0.0 && (x as usize) < width && (y as usize) < height {
                total += 1;
                paper += usize::from(mask[y as usize * width + x as usize]);
            }
        }
    }
    total > 0 && paper * 10 > total * 6
}

/// Homographie (3 × 3, h33 = 1) qui envoie `from[i]` sur `to[i]`.
fn homography(from: [Point; 4], to: [Point; 4]) -> Option<[f32; 9]> {
    let mut a = [[0.0_f64; 9]; 8];
    for i in 0..4 {
        let (x, y, u, v) = (
            f64::from(from[i].x),
            f64::from(from[i].y),
            f64::from(to[i].x),
            f64::from(to[i].y),
        );
        a[2 * i] = [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, u];
        a[2 * i + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y, v];
    }
    // Élimination de Gauss avec pivot partiel.
    for col in 0..8 {
        let pivot = (col..8).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-9 {
            return None;
        }
        a.swap(col, pivot);
        for row in 0..8 {
            if row != col {
                let f = a[row][col] / a[col][col];
                for k in col..9 {
                    a[row][k] -= f * a[col][k];
                }
            }
        }
    }
    let h: Vec<f32> = (0..8).map(|i| (a[i][8] / a[i][i]) as f32).collect();
    Some([h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], 1.0])
}

/// Position d'un point de l'image dans le repère de la carte (0 à 1 en largeur et en hauteur).
pub(crate) fn to_card_coords(quad: &Quad, p: Point) -> Option<Point> {
    let unit = [
        Point::new(0.0, 0.0),
        Point::new(1.0, 0.0),
        Point::new(1.0, 1.0),
        Point::new(0.0, 1.0),
    ];
    let m = homography(quad.0, unit)?;
    let z = m[6] * p.x + m[7] * p.y + m[8];
    Some(Point::new(
        (m[0] * p.x + m[1] * p.y + m[2]) / z,
        (m[3] * p.x + m[4] * p.y + m[5]) / z,
    ))
}

/// Carte redressée : `CARD_W` × `CARD_H` pixels, côté court en haut.
#[must_use]
pub fn rectify(img: &RgbImage, quad: &Quad) -> Option<RgbImage> {
    let (w, h) = (CARD_W as f32, CARD_H as f32);
    let target = [
        Point::new(0.0, 0.0),
        Point::new(w, 0.0),
        Point::new(w, h),
        Point::new(0.0, h),
    ];
    // Homographie de la carte redressée vers l'image : chaque pixel redressé va chercher sa valeur.
    let m = homography(target, quad.0)?;
    let sampler = Bilinear::new(img);
    Some(RgbImage::from_fn(CARD_W, CARD_H, |x, y| {
        let (u, v) = (x as f32 + 0.5, y as f32 + 0.5);
        let z = m[6] * u + m[7] * v + m[8];
        let (sx, sy) = ((m[0] * u + m[1] * v + m[2]) / z, (m[3] * u + m[4] * v + m[5]) / z);
        Rgb(sampler
            .at(sx - 0.5, sy - 0.5)
            .map(|c| c.round().clamp(0.0, 255.0) as u8))
    }))
}

/// Mise au point : pourquoi chaque zone de papier est gardée ou écartée.
#[doc(hidden)]
#[must_use]
pub fn debug_components(img: &RgbImage) -> Vec<String> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let mask = erode(&paper(img), w, h, ERODE_STEPS[0]);
    let share = mask.iter().filter(|&&m| m).count() as f32 / mask.len() as f32;
    let mut lines = vec![format!("papier : {:.1} % de l'image", share * 100.0)];
    for (boundary, count) in components(&mask, w, h) {
        let hull = convex_hull(
            boundary
                .iter()
                .map(|&(x, y)| Point::new(x as f32 + 0.5, y as f32 + 0.5))
                .collect(),
        );
        let Some(chosen) = largest_quad(&hull) else {
            continue;
        };
        let quad = portrait(sharpen(&hull, chosen));
        let side = |i: usize| quad.0[i].distance(quad.0[(i + 1) % 4]);
        let c = quad.center();
        lines.push(format!(
            "zone ({:.0}, {:.0}) pixels {count} enveloppe/quad {:.2} remplissage {:.2} proportions {:.2}",
            c.x,
            c.y,
            polygon_area(&hull) / quad.area(),
            count as f32 / polygon_area(&hull),
            f32::midpoint(side(0), side(2)) / f32::midpoint(side(1), side(3))
        ));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tapis vert avec une carte blanche tournée de `angle` (degrés), percée de quelques symboles.
    fn scene(angle: f32) -> RgbImage {
        let (cx, cy, hw, hh) = (200.0_f32, 150.0_f32, 50.0_f32, 70.0_f32);
        let (c, s) = (angle.to_radians().cos(), angle.to_radians().sin());
        RgbImage::from_fn(400, 300, |x, y| {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            let (u, v) = (c * dx + s * dy, -s * dx + c * dy);
            let inside = u.abs() < hw && v.abs() < hh;
            let pip = (u.abs() - 20.0).hypot(v.abs() - 35.0) < 7.0;
            Rgb(match (inside, pip) {
                (true, true) => [20, 20, 20],
                (true, false) => [245, 245, 240],
                _ => [25, 105, 55],
            })
        })
    }

    #[test]
    fn finds_a_turned_card_and_its_proportions() {
        for angle in [0.0, 20.0, -35.0] {
            let quads = find_card_outlines(&scene(angle));
            assert_eq!(quads.len(), 1, "angle {angle}");
            let q = quads[0];
            assert!(
                q.center().distance(Point::new(200.0, 150.0)) < 2.0,
                "angle {angle} : centre {:?}, coins {:?}",
                q.center(),
                q.0
            );
            assert!(
                (q.0[0].distance(q.0[1]) - 100.0).abs() < 4.0,
                "côté court en haut"
            );
            assert!(q.contains(Point::new(200.0, 150.0)) && !q.contains(Point::new(10.0, 10.0)));
        }
    }

    #[test]
    fn rectified_card_is_paper_with_dark_pips() {
        let img = scene(25.0);
        let quad = find_card_outlines(&img)[0];
        let card = rectify(&img, &quad).unwrap();
        assert_eq!(card.dimensions(), (CARD_W, CARD_H));
        let centre = card.get_pixel(CARD_W / 2, CARD_H / 2).0;
        assert!(centre[0] > 200, "centre de la carte : papier");
        // Les symboles sont en (±20, ±35) autour du centre, sur une carte de 100 × 140 : soit (0,3 ; 0,25).
        let pip = card
            .get_pixel((CARD_W as f32 * 0.3) as u32, (CARD_H as f32 * 0.25) as u32)
            .0;
        assert!(pip[0] < 100, "symbole sombre attendu, trouvé {pip:?}");
    }

    #[test]
    fn homography_maps_corners() {
        let from = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(10.0, 10.0),
            Point::new(0.0, 10.0),
        ];
        let to = [
            Point::new(5.0, 5.0),
            Point::new(25.0, 7.0),
            Point::new(22.0, 30.0),
            Point::new(4.0, 26.0),
        ];
        let m = homography(from, to).unwrap();
        for (f, t) in from.iter().zip(&to) {
            let z = m[6] * f.x + m[7] * f.y + m[8];
            let (u, v) = (
                (m[0] * f.x + m[1] * f.y + m[2]) / z,
                (m[3] * f.x + m[4] * f.y + m[5]) / z,
            );
            assert!((u - t.x).abs() < 1e-3 && (v - t.y).abs() < 1e-3);
        }
    }
}
