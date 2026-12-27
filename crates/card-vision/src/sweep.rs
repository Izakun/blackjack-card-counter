//! Balayage du papier par le lecteur.
//!
//! Le détecteur, appris sur des photos, rate beaucoup de cartes dessinées à l'écran et de petites cartes, que le
//! lecteur de coins sait souvent lire. On lui fait balayer le papier : il dit lui-même où il y a un coin.

use image::RgbImage;

use crate::geometry::{Corner, Point};

/// Au plus ce nombre de points d'essai par taille.
const MOST: usize = 3000;
/// Écart entre deux tailles de coin balayées.
pub(crate) const STEP: f32 = 1.2;
/// Plus petite diagonale de coin balayée.
const SMALLEST: f32 = 14.0;

/// Pixels qui ont la teinte du papier des coins déjà lus ; sans coin connu, tout ce qui est blanc ou crème.
pub(crate) fn paper_mask(img: &RgbImage, corners: &[Corner], d: f32) -> Vec<bool> {
    let (w, h) = (i64::from(img.width()), i64::from(img.height()));
    let px = |x: i64, y: i64| img.get_pixel(x as u32, y as u32).0.map(f32::from);
    let mut seen: Vec<[f32; 3]> = Vec::new();
    for c in corners {
        // Troncature vers zéro, comme `int()` dans la version d'origine.
        let (x0, x1) = (
            ((c.center.x - d / 2.0) as i64).max(0),
            ((c.center.x + d / 2.0) as i64).min(w),
        );
        let (y0, y1) = (
            ((c.center.y - d / 2.0) as i64).max(0),
            ((c.center.y + d / 2.0) as i64).min(h),
        );
        for y in y0..y1 {
            seen.extend((x0..x1).map(|x| px(x, y)));
        }
    }
    let raw = img.as_raw();
    if seen.is_empty() {
        return raw
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| {
                let (lo, hi) = (
                    p.iter().min().copied().unwrap_or(0),
                    p.iter().max().copied().unwrap_or(0),
                );
                lo > 185 && hi - lo < 40
            })
            .collect();
    }
    // Couleur du papier : les pixels clairs des cadres, sans les plus clairs (reflets).
    seen.sort_by(|a, b| (b[0] + b[1] + b[2]).total_cmp(&(a[0] + a[1] + a[2])));
    let n = seen.len();
    let some = &seen[(n as f32 * 0.05) as usize..((n as f32 * 0.4).ceil() as usize).max(1)];
    let reference: [f32; 3] =
        std::array::from_fn(|k| some.iter().map(|p| p[k]).sum::<f32>() / some.len().max(1) as f32);
    let total = reference.iter().sum::<f32>();
    let total = if total == 0.0 { 1.0 } else { total };
    raw.as_chunks::<3>()
        .0
        .iter()
        .map(|p| {
            let p = [f32::from(p[0]), f32::from(p[1]), f32::from(p[2])];
            let light = p[0] + p[1] + p[2];
            light >= total * 0.74
                && light <= total * 1.4
                && (0..3).all(|k| (p[k] / light.max(1.0) - reference[k] / total).abs() <= 0.035)
        })
        .collect()
}

/// Points d'essai : un coin a du papier et de l'encre autour de lui, et n'est pas déjà connu.
pub(crate) fn candidates(mask: &[bool], width: usize, height: usize, known: &[Corner], d: f32) -> Vec<Point> {
    // Somme cumulée : dit d'un coup quelle part d'un carré est du papier.
    let stride = width + 1;
    let mut sum = vec![0u32; stride * (height + 1)];
    for y in 0..height {
        let mut row = 0;
        for x in 0..width {
            row += u32::from(mask[y * width + x]);
            sum[(y + 1) * stride + x + 1] = sum[y * stride + x + 1] + row;
        }
    }
    let at = |x: usize, y: usize| sum[y * stride + x];
    let (w, h) = (width as f32, height as f32);
    let r = d / 2.0;
    let mut step = (d / 2.4).max(1.0);
    while ((w - d) / step).max(0.0) * ((h - d) / step).max(0.0) > (MOST * 4) as f32 {
        step *= 1.25;
    }
    let mut points = Vec::new();
    let mut y = r;
    while y < h - r {
        let mut x = r;
        while x < w - r {
            let (x0, x1) = ((x - r).floor() as usize, ((x + r).floor() as usize).min(width));
            let (y0, y1) = ((y - r).floor() as usize, ((y + r).floor() as usize).min(height));
            let area = ((x1 - x0) * (y1 - y0)).max(1) as f32;
            let share = (at(x1, y1) + at(x0, y0) - at(x0, y1) - at(x1, y0)) as f32 / area;
            let here = Point::new(x, y);
            if share > 0.2 && share < 0.92 && known.iter().all(|c| c.center.distance(here) > 0.7 * d) {
                points.push(here);
                if points.len() == MOST {
                    return points;
                }
            }
            x += step;
        }
        y += step;
    }
    points
}

/// Meilleurs points, pas plus près l'un de l'autre que 0,6 coin. `scores` : probabilité que ce soit un coin.
pub(crate) fn peaks(points: &[Point], scores: &[f32], d: f32, min_score: f32) -> Vec<Point> {
    let mut order: Vec<usize> = (0..points.len()).collect();
    order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]));
    let mut kept: Vec<Point> = Vec::new();
    for i in order {
        if scores[i] < min_score {
            break;
        }
        if kept.iter().all(|p| p.distance(points[i]) > 0.6 * d) {
            kept.push(points[i]);
        }
    }
    kept
}

/// Écarte les trouvailles posées au milieu d'une carte connue : ce sont des symboles du centre, pas des coins.
/// Une carte connue, ce sont deux coins de même nom, l'un en face de l'autre.
pub(crate) fn outside(found: Vec<Corner>, known: &[Corner], d: f32) -> Vec<Corner> {
    let every: Vec<&Corner> = known.iter().chain(&found).collect();
    let central = |c: &Corner| {
        every.iter().enumerate().any(|(i, a)| {
            every[i + 1..].iter().any(|b| {
                if a.label != b.label || a.label == c.label {
                    return false;
                }
                let length = a.center.distance(b.center);
                length > 1.2 * d
                    && length < 5.0 * d
                    && c.center.distance(a.center.midpoint(b.center)) < 0.4 * length
            })
        })
    };
    let keep: Vec<bool> = found.iter().map(|c| !central(c)).collect();
    found
        .into_iter()
        .zip(keep)
        .filter_map(|(c, k)| k.then_some(c))
        .collect()
}

/// Tailles de coin à balayer, de la plus grande à la plus petite, prises sur une échelle fixe (14 px ×
/// `STEP`^i) : des pas serrés pour ne pas passer entre deux tailles, une échelle fixe pour que le résultat ne
/// dépende pas du hasard des coins trouvés par le détecteur.
///
/// `found` : diagonale médiane des coins repérés par le détecteur, s'il y en a ; les cartes voisines peuvent
/// être jusqu'à 2,5 fois plus petites (mains des joueurs…). Sinon `remembered` (tailles utiles à l'image
/// précédente), ou toute l'échelle.
pub(crate) fn scales(width: f32, height: f32, found: Option<f32>, remembered: &[f32]) -> Vec<f32> {
    let top = width.min(height) / 2.5;
    let mut ladder = Vec::new();
    let mut d = SMALLEST;
    while d < top {
        ladder.push(d);
        d *= STEP;
    }
    match found {
        Some(big) => {
            let picked: Vec<f32> = ladder
                .iter()
                .rev()
                .copied()
                .filter(|&x| big / 2.5 <= x && x <= big * 1.1)
                .collect();
            if picked.is_empty() {
                ladder.last().copied().into_iter().collect()
            } else {
                picked
            }
        }
        None if !remembered.is_empty() => remembered.to_vec(),
        None => ladder.into_iter().rev().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::label::CardLabel;

    fn corner(x: f32, y: f32, label: &str) -> Corner {
        Corner {
            center: Point::new(x, y),
            width: 10.0,
            height: 14.0,
            confidence: 0.9,
            label: label.parse::<CardLabel>().unwrap(),
        }
    }

    #[test]
    fn default_paper_is_white() {
        let img = RgbImage::from_fn(2, 1, |x, _| {
            image::Rgb(if x == 0 { [240, 238, 230] } else { [30, 120, 40] })
        });
        assert_eq!(paper_mask(&img, &[], 10.0), vec![true, false]);
    }

    #[test]
    fn paper_follows_the_corners_colour() {
        // Papier crème sous le coin, et une zone blanche pure qui n'a pas sa teinte.
        let img = RgbImage::from_fn(40, 20, |x, _| {
            image::Rgb(if x < 20 { [230, 215, 180] } else { [255, 255, 255] })
        });
        let mask = paper_mask(&img, &[corner(10.0, 10.0, "KH")], 10.0);
        assert!(mask[5 * 40 + 5]);
        assert!(!mask[5 * 40 + 30]);
    }

    #[test]
    fn candidates_sit_on_paper_edges_away_from_known_corners() {
        // Moitié gauche papier : les points retenus sont à cheval sur le bord.
        let (w, h) = (60, 40);
        let mask: Vec<bool> = (0..w * h).map(|i| i % w < 30).collect();
        let points = candidates(&mask, w, h, &[], 12.0);
        assert!(!points.is_empty());
        assert!(points.iter().all(|p| (p.x - 30.0).abs() < 12.0));
        let known = [corner(30.0, 20.0, "2C")];
        assert!(
            candidates(&mask, w, h, &known, 12.0)
                .iter()
                .all(|p| p.distance(Point::new(30.0, 20.0)) > 8.4)
        );
    }

    #[test]
    fn peaks_keep_the_best_spread_points() {
        let points = [
            Point::new(0.0, 0.0),
            Point::new(1.0, 0.0),
            Point::new(50.0, 0.0),
            Point::new(90.0, 0.0),
        ];
        let kept = peaks(&points, &[0.9, 0.95, 0.7, 0.3], 10.0, 0.5);
        assert_eq!(kept, vec![Point::new(1.0, 0.0), Point::new(50.0, 0.0)]);
    }

    #[test]
    fn symbols_in_the_middle_of_a_known_card_are_dropped() {
        let known = [corner(0.0, 0.0, "9H"), corner(40.0, 60.0, "9H")];
        let found = vec![corner(20.0, 30.0, "6H"), corner(200.0, 30.0, "6H")];
        let kept = outside(found, &known, 15.0);
        assert_eq!(kept.len(), 1);
        assert!((kept[0].center.x - 200.0).abs() < f32::EPSILON);
    }

    #[test]
    fn scale_ladder() {
        let all = scales(800.0, 600.0, None, &[]);
        assert!(all.windows(2).all(|p| p[0] > p[1]));
        assert!((all.last().copied().unwrap() - SMALLEST).abs() < f32::EPSILON);
        let around = scales(800.0, 600.0, Some(40.0), &[]);
        assert!(around.iter().all(|&d| (16.0..=44.0).contains(&d)));
        assert_eq!(scales(800.0, 600.0, None, &[20.0]), vec![20.0]);
    }
}
