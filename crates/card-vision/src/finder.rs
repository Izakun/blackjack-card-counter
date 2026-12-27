//! Premier étage : repérer les coins de cartes avec `cards.onnx`, avec un premier avis sur leur nom.
//!
//! Le modèle ne voit bien que des coins de taille moyenne et assez droits : on lui montre l'image à plusieurs
//! échelles et, en mode précis, penchée et découpée en morceaux agrandis.

use image::RgbImage;

use crate::error::{Error, Result};
use crate::geometry::{Point, turned};
use crate::imaging::{self, GRAY};
use crate::label::{CardLabel, Rank, Suit};
use crate::runtime::{Model, Tensor4};

/// Côté du carré d'entrée du détecteur.
pub(crate) const SIZE: u32 = 960;
/// Nombre de valeurs par cadre candidat : 4 coordonnées puis 52 scores.
const ROW: usize = 4 + 52;
/// On garde au plus ce nombre de coins par image.
const MAX_SPOTS: usize = 60;

/// Ordre des hauteurs dans les sorties du détecteur (ordre alphabétique de son jeu d'apprentissage).
const FINDER_RANKS: [Rank; 13] = [
    Rank::Ten,
    Rank::Two,
    Rank::Three,
    Rank::Four,
    Rank::Five,
    Rank::Six,
    Rank::Seven,
    Rank::Eight,
    Rank::Nine,
    Rank::Ace,
    Rank::Jack,
    Rank::King,
    Rank::Queen,
];

/// Carte correspondant à la sortie `class` du détecteur.
pub(crate) fn finder_label(class: usize) -> CardLabel {
    CardLabel::new(FINDER_RANKS[class / 4], Suit::ALL[class % 4])
}

/// Avis sur le nom d'un coin : carte et confiance.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Votes(Vec<(CardLabel, f32)>);

impl Votes {
    pub(crate) fn single(label: CardLabel, score: f32) -> Self {
        Self(vec![(label, score)])
    }

    pub(crate) fn get(&self, label: CardLabel) -> f32 {
        self.0.iter().find(|(l, _)| *l == label).map_or(0.0, |&(_, v)| v)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn add(&mut self, label: CardLabel, value: f32) {
        match self.0.iter_mut().find(|(l, _)| *l == label) {
            Some((_, v)) => *v += value,
            None => self.0.push((label, value)),
        }
    }
}

/// Un coin repéré, pas encore lu.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Spot {
    pub(crate) center: Point,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) score: f32,
    pub(crate) votes: Votes,
}

impl Spot {
    pub(crate) fn diagonal(&self) -> f32 {
        self.width.hypot(self.height)
    }
}

/// Le morceau (`sx`, `sy`, `sw`, `sh`) de l'image, tourné de `turn` radians, à l'échelle `k`, posé en (`dx`, `dy`)
/// sur le carré du détecteur.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Patch {
    pub(crate) sx: f32,
    pub(crate) sy: f32,
    pub(crate) sw: f32,
    pub(crate) sh: f32,
    pub(crate) dx: u32,
    pub(crate) dy: u32,
    pub(crate) k: f32,
    pub(crate) turn: f32,
}

impl Patch {
    /// L'image entière, réduite pour tenir dans un carré de côté `boxed`.
    fn whole(w: f32, h: f32, boxed: f32, dx: u32, dy: u32, turn: f32) -> Self {
        let (tw, th) = turned(w, h, turn);
        Self {
            sx: 0.0,
            sy: 0.0,
            sw: w,
            sh: h,
            dx,
            dy,
            k: boxed / tw.max(th),
            turn,
        }
    }

    /// Taille occupée sur le carré du détecteur.
    fn footprint(&self) -> (f32, f32) {
        let (tw, th) = turned(self.sw, self.sh, self.turn);
        (tw * self.k, th * self.k)
    }

    fn contains(&self, x: f32, y: f32) -> bool {
        let (fw, fh) = self.footprint();
        let (dx, dy) = (self.dx as f32, self.dy as f32);
        x >= dx && y >= dy && x < dx + fw && y < dy + fh
    }
}

/// Passes à montrer au détecteur : chacune est un carré composé d'un ou plusieurs morceaux de l'image.
pub(crate) fn plan(w: f32, h: f32, precise: bool) -> Vec<Vec<Patch>> {
    let whole = |boxed, dx, dy, turn| Patch::whole(w, h, boxed, dx, dy, turn);
    let mut passes = vec![
        vec![whole(SIZE as f32, 0, 0, 0.0)],
        vec![
            whole(560.0, 0, 0, 0.0),
            whole(380.0, 570, 0, 0.0),
            whole(240.0, 570, 480, 0.0),
        ],
    ];
    if !precise {
        return passes;
    }
    for deg in [-40.0_f32, 40.0] {
        passes.push(vec![whole(SIZE as f32, 0, 0, deg.to_radians())]);
    }
    passes.push(vec![
        whole(560.0, 0, 0, -0.7),
        whole(380.0, 570, 0, 0.7),
        whole(380.0, 570, 480, -0.7),
    ]);
    if w.max(h) > 700.0 {
        let (tw, th) = (w * 0.58, h * 0.58);
        let k = (SIZE as f32 / tw).min(SIZE as f32 / th);
        for sx in [0.0, w - tw] {
            for sy in [0.0, h - th] {
                passes.push(vec![Patch {
                    sx,
                    sy,
                    sw: tw,
                    sh: th,
                    dx: 0,
                    dy: 0,
                    k,
                    turn: 0.0,
                }]);
            }
        }
    }
    passes
}

/// Pose le morceau `p` de l'image sur le carré du détecteur.
pub(crate) fn render(board: &mut RgbImage, img: &RgbImage, p: &Patch) {
    let whole = p.sx.abs() < 0.5
        && p.sy.abs() < 0.5
        && (p.sw - img.width() as f32).abs() < 0.5
        && (p.sh - img.height() as f32).abs() < 0.5;
    let part = if whole {
        img.clone()
    } else {
        let (x, y) = (p.sx.round() as u32, p.sy.round() as u32);
        let (w, h) = ((p.sx + p.sw).round() as u32 - x, (p.sy + p.sh).round() as u32 - y);
        image::imageops::crop_imm(img, x, y, w, h).to_image()
    };
    let scaled = imaging::resize(
        &part,
        (part.width() as f32 * p.k).round().max(1.0) as u32,
        (part.height() as f32 * p.k).round().max(1.0) as u32,
    );
    let placed = if p.turn == 0.0 {
        scaled
    } else {
        imaging::rotate_expand(&scaled, p.turn)
    };
    imaging::paste(board, &placed, i64::from(p.dx), i64::from(p.dy));
}

/// Ramène un cadre trouvé sur le carré du détecteur dans l'image d'origine (`w` × `h`) ; `None` s'il n'est pas
/// fiable.
pub(crate) fn unproject(
    x: f32,
    y: f32,
    bw: f32,
    bh: f32,
    p: &Patch,
    w: f32,
    h: f32,
) -> Option<(Point, f32, f32)> {
    let (fw, fh) = p.footprint();
    let (ox, oy) = (x - (p.dx as f32 + fw / 2.0), y - (p.dy as f32 + fh / 2.0));
    let (c, s) = (p.turn.cos(), p.turn.sin());
    let u = p.sx + p.sw / 2.0 + (c * ox + s * oy) / p.k;
    let v = p.sy + p.sh / 2.0 + (-s * ox + c * oy) / p.k;
    let (mut bw, mut bh) = (bw / p.k, bh / p.k);
    if p.turn != 0.0 {
        // Cadre d'une image penchée : on n'en garde que la taille.
        bw = bw.hypot(bh) / std::f32::consts::SQRT_2;
        bh = bw;
    }
    if !(0.0..=w).contains(&u) || !(0.0..=h).contains(&v) {
        return None;
    }
    // Un coin coupé par le bord d'un morceau se lit mal : un autre morceau le voit en entier.
    let cut = p.turn == 0.0
        && ((u - bw / 2.0 < p.sx + 1.0 && p.sx > 0.0)
            || (v - bh / 2.0 < p.sy + 1.0 && p.sy > 0.0)
            || (u + bw / 2.0 > p.sx + p.sw - 1.0 && p.sx + p.sw < w - 1.0)
            || (v + bh / 2.0 > p.sy + p.sh - 1.0 && p.sy + p.sh < h - 1.0));
    (!cut).then_some((Point::new(u, v), bw, bh))
}

/// Moyenne pondérée par le carré des scores.
fn weighted_mean(spots: &[&Spot], f: impl Fn(&Spot) -> f32) -> f32 {
    let (num, den) = spots.iter().fold((0.0, 0.0), |(n, d), s| {
        let w = s.score * s.score;
        (n + f(s) * w, d + w)
    });
    if den > 0.0 { num / den } else { 0.0 }
}

/// Réunit les repérages d'un même coin, toutes échelles et inclinaisons confondues.
pub(crate) fn gather(mut spots: Vec<Spot>) -> Vec<Spot> {
    spots.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut groups: Vec<Vec<Spot>> = Vec::new();
    for s in spots {
        let near = groups
            .iter_mut()
            .find(|g| g[0].center.distance(s.center) < 0.21 * (g[0].diagonal() + s.diagonal()));
        match near {
            Some(g) => g.push(s),
            None => groups.push(vec![s]),
        }
    }
    groups
        .into_iter()
        .map(|g| {
            let all: Vec<&Spot> = g.iter().collect();
            // Les lectures droites donnent un cadre bien ajusté ; les autres, un carré.
            let straight: Vec<&Spot> = g.iter().filter(|s| (s.width - s.height).abs() > 1e-6).collect();
            let boxed = if straight.is_empty() { &all } else { &straight };
            let (mw, mh) = (
                weighted_mean(boxed, |s| s.width),
                weighted_mean(boxed, |s| s.height),
            );
            let q = weighted_mean(&all, Spot::diagonal) / mw.hypot(mh);
            let total: f32 = g.iter().map(|s| s.score * s.score).sum();
            let mut votes = Votes::default();
            for s in &g {
                for &(label, v) in &s.votes.0 {
                    votes.add(label, v.powi(3));
                }
            }
            votes.0.iter_mut().for_each(|(_, v)| *v /= total);
            Spot {
                center: Point::new(
                    weighted_mean(&all, |s| s.center.x),
                    weighted_mean(&all, |s| s.center.y),
                ),
                width: mw * q,
                height: mh * q,
                score: g[0].score,
                votes,
            }
        })
        .collect()
}

/// Le détecteur de coins.
#[derive(Debug)]
pub(crate) struct CornerFinder<M> {
    model: M,
    /// Seuil de score ; le lecteur refait le tri ensuite.
    min_score: f32,
}

impl<M: Model> CornerFinder<M> {
    pub(crate) fn new(model: M, min_score: f32) -> Self {
        Self { model, min_score }
    }

    pub(crate) fn model(&self) -> &M {
        &self.model
    }

    pub(crate) fn set_min_score(&mut self, min_score: f32) {
        self.min_score = min_score;
    }

    /// Coins repérés dans `img`.
    pub(crate) fn find(&mut self, img: &RgbImage, precise: bool) -> Result<Vec<Spot>> {
        let (w, h) = (img.width() as f32, img.height() as f32);
        let mut found = Vec::new();
        let mut input = Tensor4::zeros([1, 3, SIZE as usize, SIZE as usize]);
        for patches in plan(w, h, precise) {
            let mut board = RgbImage::from_pixel(SIZE, SIZE, image::Rgb([GRAY; 3]));
            for p in &patches {
                render(&mut board, img, p);
            }
            imaging::write_rgb_planes(&board, &mut input.data);
            let output = self.model.run(&input)?.into_iter().next().unwrap_or_default();
            found.extend(self.decode(&output.data, &patches, w, h)?);
        }
        let mut spots = gather(found);
        spots.truncate(MAX_SPOTS);
        Ok(spots)
    }

    /// Cadres candidats d'une passe. `out` : 56 lignes (4 coordonnées puis 52 scores) de `n` colonnes.
    fn decode(&self, out: &[f32], patches: &[Patch], w: f32, h: f32) -> Result<Vec<Spot>> {
        if out.is_empty() || !out.len().is_multiple_of(ROW) {
            return Err(Error::UnexpectedOutput {
                name: "cards.onnx",
                reason: format!("{} valeurs, multiple de {ROW} attendu", out.len()),
            });
        }
        let n = out.len() / ROW;
        let mut found = Vec::new();
        for i in 0..n {
            let (class, score) =
                (0..52)
                    .map(|c| (c, out[(4 + c) * n + i]))
                    .fold(
                        (0, f32::NEG_INFINITY),
                        |best, cur| if cur.1 > best.1 { cur } else { best },
                    );
            if score < self.min_score {
                continue;
            }
            let (x, y, bw, bh) = (out[i], out[n + i], out[2 * n + i], out[3 * n + i]);
            let Some(p) = patches.iter().find(|p| p.contains(x, y)) else {
                continue;
            };
            if let Some((center, width, height)) = unproject(x, y, bw, bh, p, w, h) {
                found.push(Spot {
                    center,
                    width,
                    height,
                    score,
                    votes: Votes::single(finder_label(class), score),
                });
            }
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(x: f32, y: f32, size: f32, score: f32, label: &str) -> Spot {
        Spot {
            center: Point::new(x, y),
            width: size,
            height: size * 1.5,
            score,
            votes: Votes::single(label.parse().unwrap(), score),
        }
    }

    #[test]
    fn finder_labels_follow_training_order() {
        assert_eq!(finder_label(0).code(), "10C");
        assert_eq!(finder_label(3).code(), "10S");
        assert_eq!(finder_label(4).code(), "2C");
        assert_eq!(finder_label(36).code(), "AC");
        assert_eq!(finder_label(51).code(), "QS");
    }

    #[test]
    fn unproject_inverts_a_straight_patch() {
        let p = Patch::whole(1920.0, 1080.0, 960.0, 0, 0, 0.0);
        let (c, w, h) = unproject(480.0, 270.0, 10.0, 20.0, &p, 1920.0, 1080.0).unwrap();
        assert!((c.x - 960.0).abs() < 1e-3 && (c.y - 540.0).abs() < 1e-3);
        assert!((w - 20.0).abs() < 1e-4 && (h - 40.0).abs() < 1e-4);
    }

    #[test]
    fn unproject_inverts_a_turned_patch() {
        // Le centre de l'image reste au centre du carré, quel que soit l'angle.
        let p = Patch::whole(800.0, 600.0, 960.0, 0, 0, 0.6);
        let (fw, fh) = p.footprint();
        let (c, w, h) = unproject(fw / 2.0, fh / 2.0, 10.0, 10.0, &p, 800.0, 600.0).unwrap();
        assert!((c.x - 400.0).abs() < 1e-2 && (c.y - 300.0).abs() < 1e-2);
        assert!((w - h).abs() < 1e-6);
    }

    #[test]
    fn plan_has_two_passes_or_more_when_precise() {
        assert_eq!(plan(800.0, 600.0, false).len(), 2);
        assert_eq!(plan(800.0, 600.0, true).len(), 2 + 2 + 1 + 4);
        assert_eq!(plan(600.0, 400.0, true).len(), 2 + 2 + 1);
    }

    #[test]
    fn gather_merges_nearby_spots_and_keeps_separate_ones() {
        let spots = vec![
            spot(100.0, 100.0, 20.0, 0.9, "KH"),
            spot(102.0, 101.0, 22.0, 0.5, "KD"),
            spot(300.0, 100.0, 20.0, 0.8, "5C"),
        ];
        let out = gather(spots);
        assert_eq!(out.len(), 2);
        assert!((out[0].center.x - 100.5).abs() < 1.0);
        assert!(out[0].votes.get("KH".parse().unwrap()) > out[0].votes.get("KD".parse().unwrap()));
        assert!((out[1].votes.get("5C".parse().unwrap()) - 0.8).abs() < 1e-6);
    }

    #[test]
    fn render_places_a_scaled_image() {
        let img = RgbImage::from_pixel(100, 50, image::Rgb([255, 0, 0]));
        let mut board = RgbImage::from_pixel(SIZE, SIZE, image::Rgb([GRAY; 3]));
        render(&mut board, &img, &Patch::whole(100.0, 50.0, 960.0, 0, 0, 0.0));
        assert_eq!(board.get_pixel(10, 10).0, [255, 0, 0]);
        assert_eq!(board.get_pixel(10, 700).0, [GRAY; 3]);
    }
}
