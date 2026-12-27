//! Cartes des tables de casino filmées en direct.
//!
//! Leur dessin n'est pas celui des jeux du commerce : un grand index en haut à gauche, la couleur en haut à
//! droite, les mêmes tête-bêche en bas, et un code au centre. Les deux modèles, qui attendent la couleur sous la
//! hauteur, n'y lisent que du bruit. Ici, chaque signe d'encre est comparé à des modèles de chiffres et de
//! symboles, puis les signes sont réunis d'après leur place sur la carte :
//!
//! ```text
//! 5  ♣      hauteur, couleur
//!  ▤        code
//! ♣  5      couleur, hauteur (tête-bêche)
//! ```
//!
//! Une carte en partie couverte se lit encore s'il reste une hauteur et une couleur. Les cartes
//! peuvent être inclinées jusqu'à 40° environ et cisaillées par la perspective : chaque signe
//! est redressé selon plusieurs points de vue.

use image::RgbImage;

use crate::geometry::{Card, Corner, Point};
use crate::hands::offset;
use crate::imaging;
use crate::label::{CardLabel, Rank, Suit};
use crate::outline::Quad;

/// Modèles des signes dans une vingtaine de polices, écrits par `tools/make_glyphs.py` : pour chacun, le numéro du signe
/// puis son dessin.
const TEMPLATES: &[u8] = include_bytes!("../models/glyphs.bin");
/// Côté d'un modèle.
const SIDE: usize = 24;
const AREA: usize = SIDE * SIDE;
/// Signes : 13 hauteurs, 4 couleurs, puis le « 0 » seul (un 10 mal découpé, à ne pas nommer).
const SIGNS: usize = 18;
const TEN: usize = 9;
const QUEEN: usize = 11;
const KING: usize = 12;
const CLUB: usize = 13;
const SPADE: usize = 16;
const ZERO: usize = 17;
/// Entre un trèfle, creusé entre ses lobes, et un pique (voir [`fullness`]).
const SPADE_FULL: f32 = 0.87;
/// Ressemblance minimale d'un signe avec son modèle (corrélation).
const SIGN_MIN: f32 = 0.55;
/// Ressemblance minimale de chaque signe quand la carte n'en montre que deux.
const PAIR_MIN: f32 = 0.7;
/// Avance sur le deuxième signe qui rend une hauteur sûre malgré une ressemblance moyenne.
const LEAD_MIN: f32 = 0.12;
/// Ressemblance moyenne à partir de laquelle trois signes suffisent à reconnaître une table de casino.
const SURE_MIN: f32 = 0.75;
/// Les petites images sont agrandies jusqu'à ce côté, au plus `MAX_ZOOM` fois.
const WORK_SIDE: f32 = 1200.0;
const MAX_ZOOM: f32 = 4.0;
/// Écart maximal entre les centres d'une même carte lue deux fois, en largeurs et hauteurs de carte.
const SAME_CENTER: f32 = 0.35;
/// Au plus ce nombre de signes étudiés (une page de texte en contient des milliers).
const MAX_GLYPHS: usize = 300;

/// Points de vue essayés : directions, en degrés dans l'image, des lignes et des colonnes de la carte (0 vers la
/// droite, 90 vers le bas). Les places de côté montrent des cartes tournées et cisaillées ; chaque vue oblique sert
/// aussi dans l'autre sens, pour l'autre côté de la table.
const FRONT: (f32, f32) = (0.0, 90.0);
const OBLIQUE: [(f32, f32); 11] = [
    (-10.0, 80.0),
    (-10.0, 65.0),
    (-15.0, 50.0),
    (-20.0, 70.0),
    (-20.0, 53.0),
    (-20.0, 38.0),
    (-26.0, 62.0),
    (-26.0, 45.0),
    (-26.0, 24.0),
    (-34.0, 56.0),
    (-34.0, 35.0),
];

/// Un point de vue : passe des coordonnées de l'image à celles, redressées, de la carte.
#[derive(Debug, Clone, Copy)]
struct View {
    /// Direction des lignes de la carte.
    row: Point,
    /// Direction de ses colonnes.
    column: Point,
}

impl View {
    fn new((row, column): (f32, f32)) -> Self {
        let unit = |deg: f32| Point::new(deg.to_radians().cos(), deg.to_radians().sin());
        Self {
            row: unit(row),
            column: unit(column),
        }
    }

    fn all() -> Vec<Self> {
        let mirrored = OBLIQUE.map(|(row, column)| (-row, 180.0 - column));
        [FRONT]
            .into_iter()
            .chain(OBLIQUE)
            .chain(mirrored)
            .map(Self::new)
            .collect()
    }

    fn straighten(&self, p: Point) -> Point {
        let (u, v) = (self.row, self.column);
        let d = u.x * v.y - u.y * v.x;
        Point::new((p.x * v.y - p.y * v.x) / d, (u.x * p.y - u.y * p.x) / d)
    }

    fn back(&self, p: Point) -> Point {
        Point::new(
            p.x * self.row.x + p.y * self.column.x,
            p.x * self.row.y + p.y * self.column.y,
        )
    }
}

/// Une carte possible, avant le choix entre les différents angles.
#[derive(Debug)]
struct Found {
    card: Card,
    likeness: f32,
    /// Avance de la hauteur sur la deuxième plus ressemblante.
    lead: f32,
    /// Place et taille de chaque signe, dans l'image d'origine.
    signs: Vec<(Point, f32)>,
}

/// Une carte lue, et si ses quatre signes ont été vus.
#[derive(Debug, Clone)]
pub(crate) struct CasinoCard {
    pub(crate) card: Card,
    pub(crate) complete: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ink {
    None,
    Black,
    Red,
}

/// Seuils d'encre essayés : clarté maximale du noir, écart minimal entre rouge et vert. Le flou éclaircit les traits
/// fins des petites cartes (il faut un seuil large) et colle les signes entre eux (il faut un seuil serré).
const INK_LEVELS: [(i32, i32); 4] = [(90, 150), (125, 120), (155, 85), (180, 60)];

fn ink([r, g, b]: [u8; 3], (black, red): (i32, i32)) -> Ink {
    let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    if r - g > red && r - b > red / 2 {
        Ink::Red
    } else if hi < black && hi - lo < 70 {
        Ink::Black
    } else {
        Ink::None
    }
}

/// Papier, ou gris du code central.
pub(crate) fn paper([r, g, b]: [u8; 3]) -> bool {
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    lo > 130 && hi - lo < 50
}

/// Cadre d'un signe, dans les coordonnées d'un point de vue.
#[derive(Debug, Clone, Copy)]
struct Bounds {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

impl Bounds {
    const EMPTY: Self = Self {
        x0: f32::MAX,
        y0: f32::MAX,
        x1: f32::MIN,
        y1: f32::MIN,
    };
    fn w(&self) -> f32 {
        self.x1 - self.x0
    }
    fn h(&self) -> f32 {
        self.y1 - self.y0
    }
    fn center(&self) -> Point {
        Point::new(f32::midpoint(self.x0, self.x1), f32::midpoint(self.y0, self.y1))
    }
    fn union(&self, o: &Self) -> Self {
        Self {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }
    fn holds(&self, p: Point) -> bool {
        (self.x0..self.x1).contains(&p.x) && (self.y0..self.y1).contains(&p.y)
    }
    /// Largeur et hauteur de la partie commune.
    fn common(&self, o: &Self) -> (f32, f32) {
        (
            (self.x1.min(o.x1) - self.x0.max(o.x0)).max(0.0),
            (self.y1.min(o.y1) - self.y0.max(o.y0)).max(0.0),
        )
    }
    /// `part` est-il une partie nettement plus étroite de ce cadre ?
    fn has_half(&self, part: &Self) -> bool {
        let (w, h) = self.common(part);
        w > 0.85 * part.w() && h > 0.7 * part.h() && part.w() < 0.8 * self.w()
    }
    /// Presque le même cadre (les trois quarts de leur réunion en commun).
    fn same_as(&self, o: &Self) -> bool {
        let (w, h) = self.common(o);
        let all = self.union(o);
        w * h > 0.75 * all.w() * all.h()
    }
}

/// Une tache d'encre de l'image.
#[derive(Debug)]
struct Blob {
    red: bool,
    /// Pixels du bord : ils suffisent à connaître le cadre sous n'importe quel point de vue.
    edge: Vec<Point>,
}

/// Les taches trouvées à un seuil d'encre.
#[derive(Debug)]
struct Layer {
    width: usize,
    height: usize,
    /// Numéro de tache + 1 de chaque pixel, 0 ailleurs.
    labels: Vec<u32>,
    blobs: Vec<Blob>,
}

/// Un signe : une tache d'encre, ou deux pour un 10, sous un point de vue.
#[derive(Debug, Clone)]
struct Glyph {
    area: Bounds,
    /// Numéros des taches, à un seuil d'encre donné.
    parts: [usize; 2],
    red: bool,
    /// Une barre et un rond côte à côte.
    ten: bool,
    /// Part du cadre couverte d'encre.
    filled: f32,
    /// Ressemblance avec chaque signe, à l'endroit puis tête-bêche.
    upright: [f32; SIGNS],
    inverted: [f32; SIGNS],
}

impl Glyph {
    fn best_rank(&self, inverted: bool) -> f32 {
        let s = if inverted { &self.inverted } else { &self.upright };
        s[..13].iter().copied().fold(0.0, f32::max)
    }
    fn suit(&self, inverted: bool, suit: usize) -> f32 {
        if Suit::ALL[suit].is_red() != self.red {
            return 0.0;
        }
        let (here, turned) = if inverted {
            (&self.inverted, &self.upright)
        } else {
            (&self.upright, &self.inverted)
        };
        let other_way = (0..4)
            .filter(|&s| Suit::ALL[s].is_red() == self.red)
            .map(|s| turned[13 + s])
            .fold(0.0, f32::max);
        // Un symbole nettement plus ressemblant dans l'autre sens est à une autre place, ou sur une autre carte.
        if other_way > here[13 + suit] + 0.12 {
            return 0.0;
        }
        here[13 + suit]
    }
    /// Ressemblance avec le signe le plus proche, dans un sens ou dans l'autre.
    fn likeness(&self) -> f32 {
        self.best_rank(false)
            .max(self.best_rank(true))
            .max(self.best_suit(false))
            .max(self.best_suit(true))
    }
    fn best_suit(&self, inverted: bool) -> f32 {
        (0..4).map(|s| self.suit(inverted, s)).fold(0.0, f32::max)
    }
}

/// Vecteur centré et de longueur 1 : le produit de deux d'entre eux est leur corrélation.
fn normalized(values: impl Iterator<Item = f32>) -> Vec<f32> {
    let mut v: Vec<f32> = values.collect();
    let mean = v.iter().sum::<f32>() / v.len().max(1) as f32;
    for x in &mut v {
        *x -= mean;
    }
    let length = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
    for x in &mut v {
        *x /= length;
    }
    v
}

/// Produit scalaire, par paquets de 8 (que le compilateur calcule d'un coup).
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut sums = [0.0_f32; 8];
    for (x, y) in a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0) {
        for ((s, x), y) in sums.iter_mut().zip(x).zip(y) {
            *s += x * y;
        }
    }
    sums.iter().sum()
}

/// Lecteur de cartes de casino ; garde les modèles prêts à comparer.
#[derive(Debug)]
pub(crate) struct CasinoReader {
    templates: Vec<(usize, Vec<f32>)>,
}

impl Default for CasinoReader {
    fn default() -> Self {
        Self {
            templates: TEMPLATES
                .as_chunks::<{ AREA + 1 }>()
                .0
                .iter()
                .map(|t| {
                    (
                        usize::from(t[0]),
                        normalized(t[1..].iter().map(|&v| f32::from(v))),
                    )
                })
                .collect(),
        }
    }
}

impl CasinoReader {
    /// Cartes de casino visibles sur `img`.
    pub(crate) fn read(&self, img: &RgbImage) -> Vec<CasinoCard> {
        let longest = img.width().max(img.height()).max(1) as f32;
        let zoom = (WORK_SIDE / longest).clamp(1.0, MAX_ZOOM);
        let work = &imaging::resize(
            img,
            (img.width() as f32 * zoom).round() as u32,
            (img.height() as f32 * zoom).round() as u32,
        );
        let layers: Vec<Layer> = std::thread::scope(|scope| {
            let layers = INK_LEVELS.map(|level| scope.spawn(move || layer(work, level)));
            layers.into_iter().filter_map(|l| l.join().ok()).collect()
        });
        let views = View::all();
        let workers = std::thread::available_parallelism()
            .map_or(1, std::num::NonZero::get)
            .min(8);
        let mut found: Vec<Found> = std::thread::scope(|scope| {
            let layers = &layers;
            let jobs: Vec<_> = views
                .chunks(views.len().div_ceil(workers))
                .map(|views| {
                    scope.spawn(move || -> Vec<Found> {
                        views
                            .iter()
                            .flat_map(|v| self.look(work, layers, *v, zoom))
                            .collect()
                    })
                })
                .collect();
            jobs.into_iter()
                .flat_map(|j| j.join().unwrap_or_default())
                .collect()
        });
        // Les meilleures cartes d'abord : chaque signe net compte pour elles, un signe douteux contre. Un signe ne sert
        // qu'à une carte, tous points de vue confondus.
        let merit = |f: &Found| f.signs.len() as f32 * (f.likeness - 0.65) + 0.5 * f.lead.min(0.3);
        found.sort_by(|a, b| merit(b).total_cmp(&merit(a)));
        let mut used: Vec<(Point, f32)> = Vec::new();
        let mut cards: Vec<CasinoCard> = Vec::new();
        for f in found {
            let taken =
                |&(p, size): &(Point, f32)| used.iter().any(|&(q, o)| p.distance(q) < 0.5 * size.min(o));
            // Ses deux moitiés lues chacune de leur côté : même nom, même centre, c'est la même carte.
            let twin = |c: &CasinoCard| {
                let (x, y) = offset(&c.card, &f.card);
                c.card.label == f.card.label && x.max(y) < SAME_CENTER
            };
            if f.signs.iter().any(taken) || cards.iter().any(twin) {
                continue;
            }
            cards.push(CasinoCard {
                complete: f.signs.len() == 4 || (f.signs.len() == 3 && f.likeness >= SURE_MIN),
                card: f.card,
            });
            used.extend(f.signs);
        }
        cards
    }

    /// Cartes vues sous le point de vue `view`, ramenées dans l'image d'origine.
    fn look(&self, img: &RgbImage, layers: &[Layer], view: View, zoom: f32) -> Vec<Found> {
        let glyphs = self.glyphs(layers, view);
        let back = |p: Point| {
            let p = view.back(p);
            Point::new(p.x / zoom, p.y / zoom)
        };
        hands(img, view, &glyphs)
            .iter()
            .map(|hand| Found {
                card: hand.card(&glyphs, back),
                likeness: hand.likeness,
                lead: hand.lead,
                signs: hand
                    .members()
                    .map(|g| {
                        let area = glyphs[g].area;
                        (back(area.center()), area.w().max(area.h()) / zoom)
                    })
                    .collect(),
            })
            .collect()
    }

    /// Signes vus sous le point de vue `view`, à tous les seuils d'encre.
    fn glyphs(&self, layers: &[Layer], view: View) -> Vec<Glyph> {
        let mut glyphs: Vec<Glyph> = layers.iter().flat_map(|l| self.glyphs_at(l, view)).collect();
        // Les moitiés d'un 10, à tous les seuils, ne sont pas des hauteurs à elles seules.
        let tens: Vec<Bounds> = glyphs.iter().filter(|g| g.ten).map(|g| g.area).collect();
        for g in glyphs.iter_mut().filter(|g| !g.ten) {
            if tens.iter().any(|t| t.has_half(&g.area)) {
                g.upright[..13].fill(0.0);
                g.inverted[..13].fill(0.0);
            }
        }
        glyphs.sort_by(|a, b| b.likeness().total_cmp(&a.likeness()));
        // Le même signe vu à plusieurs seuils : on garde sa version la plus nette.
        let mut kept: Vec<Glyph> = Vec::new();
        for g in glyphs {
            if kept.len() == MAX_GLYPHS {
                break;
            }
            if !kept.iter().any(|k| k.red == g.red && k.area.same_as(&g.area)) {
                kept.push(g);
            }
        }
        kept
    }

    fn glyphs_at(&self, layer: &Layer, view: View) -> Vec<Glyph> {
        let mut glyphs: Vec<Glyph> = Vec::new();
        for (i, blob) in layer.blobs.iter().enumerate() {
            let mut area = Bounds::EMPTY;
            for &p in &blob.edge {
                let p = view.straighten(p);
                area = area.union(&Bounds {
                    x0: p.x - 0.5,
                    y0: p.y - 0.5,
                    x1: p.x + 0.5,
                    y1: p.y + 0.5,
                });
            }
            if (0.2..4.0).contains(&(area.w() / area.h())) {
                let glyph = self.compare(layer, view, area, [i, i], blob.red);
                glyphs.push(glyph);
            }
        }
        // « 1 » et « 0 » séparés : un 10.
        let singles = glyphs.len();
        for a in 0..singles {
            for b in 0..singles {
                let (l, r) = (&glyphs[a], &glyphs[b]);
                let (lb, rb) = (l.area, r.area);
                let (narrow, wide) = (lb.w().min(rb.w()), lb.w().max(rb.w()));
                let gap = rb.x0 - lb.x1;
                if a != b
                    && l.red == r.red
                    && (narrow < 0.8 * wide || narrow < 0.75 * lb.h())
                    && (-0.1 * wide..0.5 * wide).contains(&gap)
                    && (lb.h() / rb.h() - 1.0).abs() < 0.25
                    && (lb.center().y - rb.center().y).abs() < 0.2 * rb.h()
                {
                    let mut both = self.compare(layer, view, lb.union(&rb), [l.parts[0], r.parts[0]], l.red);
                    // Une barre et un rond : c'est un 10, même si ses proportions ne sont pas celles des modèles.
                    // La barre est à gauche à l'endroit, à droite tête-bêche.
                    let roundness = |g: &Glyph| g.upright[ZERO].max(g.inverted[ZERO]);
                    let bar_left = roundness(l) < roundness(r);
                    let (bar, round) = if bar_left { (l, r) } else { (r, l) };
                    let ring = roundness(round);
                    if ring > 0.75
                        && roundness(bar) < ring - 0.15
                        && bar.area.w() < (1.15 * round.area.w()).min(0.75 * bar.area.h())
                        && bar.filled > 0.35
                    {
                        let ten = if bar_left {
                            &mut both.upright[TEN]
                        } else {
                            &mut both.inverted[TEN]
                        };
                        *ten = ten.max(ring);
                        both.ten = true;
                    }
                    glyphs.push(both);
                }
            }
        }
        glyphs.retain(|g| g.likeness() >= SIGN_MIN);
        glyphs
    }

    /// Compare les taches `parts`, étirées à la taille des modèles, avec chaque signe.
    fn compare(&self, layer: &Layer, view: View, area: Bounds, parts: [usize; 2], red: bool) -> Glyph {
        const SUB: usize = 3;
        let ids = parts.map(|p| p as u32 + 1);
        let cell = |i: usize| {
            let mut n = 0;
            for k in 0..SUB * SUB {
                let u = ((i % SIDE * SUB + k % SUB) as f32 + 0.5) / (SIDE * SUB) as f32;
                let v = ((i / SIDE * SUB + k / SUB) as f32 + 0.5) / (SIDE * SUB) as f32;
                let p = view.back(Point::new(area.x0 + u * area.w(), area.y0 + v * area.h()));
                let (x, y) = (p.x.round(), p.y.round());
                if x >= 0.0 && y >= 0.0 && (x as usize) < layer.width && (y as usize) < layer.height {
                    n += i32::from(ids.contains(&layer.labels[y as usize * layer.width + x as usize]));
                }
            }
            n as f32
        };
        let cover: Vec<f32> = (0..AREA).map(cell).collect();
        let filled = cover.iter().sum::<f32>() / (AREA * SUB * SUB) as f32;
        // Part pleine de la moitié du côté de la pointe, à l'endroit et tête-bêche.
        let full = [
            fullness(cover.iter().copied()),
            fullness(cover.iter().rev().copied()),
        ];
        let shape = normalized(cover.into_iter());
        let mut upright = [0.0_f32; SIGNS];
        let mut inverted = [0.0_f32; SIGNS];
        let turned: Vec<f32> = shape.iter().rev().copied().collect();
        for (sign, t) in &self.templates {
            upright[*sign] = upright[*sign].max(dot(&shape, t));
            inverted[*sign] = inverted[*sign].max(dot(&turned, t));
        }
        for (scores, full) in [(&mut upright, full[0]), (&mut inverted, full[1])] {
            if !red && scores[CLUB].max(scores[SPADE]) >= SIGN_MIN {
                // Un trèfle a des creux entre ses lobes, pas un pique. Sur un très petit symbole, le flou les efface.
                let clear = ((area.h() - 12.0) / 14.0).clamp(0.0, 1.0);
                let lean = ((full - SPADE_FULL) / 0.03).clamp(-1.0, 1.0) * 0.1 * clear;
                scores[CLUB] = (scores[CLUB] - lean).min(1.0);
                scores[SPADE] = (scores[SPADE] + lean).min(1.0);
            }
            let best = scores[..13].iter().copied().fold(0.0, f32::max);
            if parts[0] != parts[1] {
                // Deux taches : un 10, un roi coupé par le flou, ou rien.
                for (sign, score) in scores.iter_mut().enumerate() {
                    if sign != TEN && sign != KING {
                        *score = 0.0;
                    }
                }
            } else if scores[ZERO] > best {
                // Un rond : le « 0 » d'un 10, ou une dame dont la queue est floue.
                let queen = scores[QUEEN];
                scores[..13].fill(0.0);
                scores[QUEEN] = queen;
            }
        }
        Glyph {
            area,
            parts,
            red,
            ten: false,
            filled,
            upright,
            inverted,
        }
    }
}

/// Taches d'encre d'une seule teinte, de taille plausible et entourées de papier.
fn layer(img: &RgbImage, level: (i32, i32)) -> Layer {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let inks: Vec<Ink> = img
        .as_raw()
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&p| ink(p, level))
        .collect();
    let mut labels = vec![0_u32; w * h];
    let mut seen = vec![false; w * h];
    let mut blobs: Vec<Blob> = Vec::new();
    let mut pixels = Vec::new();
    for start in 0..w * h {
        if seen[start] || inks[start] == Ink::None {
            continue;
        }
        let kind = inks[start];
        pixels.clear();
        pixels.push(start);
        seen[start] = true;
        let (mut x0, mut x1, mut y0, mut y1) = (w, 0, h, 0);
        let mut edge = Vec::new();
        let mut next = 0;
        while next < pixels.len() {
            let p = pixels[next];
            next += 1;
            let (x, y) = (p % w, p / w);
            (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
            let around = [
                (x > 0).then(|| p - 1),
                (x + 1 < w).then_some(p + 1),
                (y > 0).then(|| p - w),
                (y + 1 < h).then_some(p + w),
            ];
            let mut inside = 0;
            for q in around.into_iter().flatten() {
                if inks[q] == kind {
                    inside += 1;
                    if !seen[q] {
                        seen[q] = true;
                        pixels.push(q);
                    }
                }
            }
            if inside < 4 {
                edge.push(Point::new(x as f32, y as f32));
            }
        }
        let (bw, bh) = (x1 + 1 - x0, y1 + 1 - y0);
        if bh < 8
            || bw < 4
            || bh > h / 3
            || bw > w / 3
            || pixels.len() * 8 < bw * bh
            || !on_paper(img, &inks, kind, &edge, bw.min(bh))
        {
            continue;
        }
        blobs.push(Blob {
            red: kind == Ink::Red,
            edge,
        });
        for &p in &pixels {
            labels[p] = blobs.len() as u32;
        }
    }
    Layer {
        width: w,
        height: h,
        labels,
        blobs,
    }
}

/// Part de son enveloppe convexe que remplit la première moitié d'un signe, lu ligne par ligne sur `SIDE` × `SIDE` cases.
fn fullness(cover: impl Iterator<Item = f32>) -> f32 {
    let cells: Vec<Point> = cover
        .take(SIDE * 13)
        .enumerate()
        .filter(|&(_, c)| c >= 5.0)
        .map(|(i, _)| Point::new((i % SIDE) as f32, (i / SIDE) as f32))
        .collect();
    cells.len() as f32 / hull_area(&cells).max(1.0)
}

/// Surface de l'enveloppe convexe de pixels (comptés comme des carrés de côté 1).
fn hull_area(points: &[Point]) -> f32 {
    let mut p: Vec<Point> = points
        .iter()
        .flat_map(|p| {
            [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)].map(|(x, y)| Point::new(p.x + x, p.y + y))
        })
        .collect();
    p.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let turn = |a: Point, b: Point, c: Point| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let half = |points: &mut dyn Iterator<Item = Point>| {
        let mut hull: Vec<Point> = Vec::new();
        for c in points {
            while let [.., a, b] = hull[..]
                && turn(a, b, c) <= 0.0
            {
                hull.pop();
            }
            hull.push(c);
        }
        hull.pop();
        hull
    };
    let mut hull = half(&mut p.iter().copied());
    hull.extend(half(&mut p.iter().rev().copied()));
    let twice: f32 = (0..hull.len())
        .map(|i| {
            let (a, b) = (hull[i], hull[(i + 1) % hull.len()]);
            a.x * b.y - a.y * b.x
        })
        .sum();
    twice.abs() / 2.0
}

/// Un peu plus loin que le bord de la tache, est-ce surtout du papier ?
fn on_paper(img: &RgbImage, inks: &[Ink], kind: Ink, edge: &[Point], size: usize) -> bool {
    let reach = ((size as f32 * 0.12) as i64).max(3);
    let (w, h) = (i64::from(img.width()), i64::from(img.height()));
    let (mut white, mut all) = (0, 0);
    for p in edge {
        for (dx, dy) in [(-reach, 0), (reach, 0), (0, -reach), (0, reach)] {
            let (x, y) = (p.x as i64 + dx, p.y as i64 + dy);
            if x < 0 || y < 0 || x >= w || y >= h {
                all += 1;
            } else if inks[(y * w + x) as usize] != kind {
                all += 1;
                white += usize::from(paper(img.get_pixel(x as u32, y as u32).0));
            }
        }
    }
    white * 2 > all
}

/// Des signes qui peuvent former une carte, à leur place.
#[derive(Debug, Clone, Copy)]
struct Hand {
    /// Hauteur en haut à gauche, couleur en haut à droite, couleur en bas à gauche, hauteur en bas à droite.
    places: [Option<usize>; 4],
    label: CardLabel,
    likeness: f32,
    /// Avance de la hauteur sur la deuxième plus ressemblante.
    lead: f32,
    confidence: f32,
}

impl Hand {
    fn members(&self) -> impl Iterator<Item = usize> + '_ {
        self.places.iter().flatten().copied()
    }

    fn count(&self) -> usize {
        self.members().count()
    }

    /// Nomme la carte ; `None` si les signes ne vont pas ensemble.
    fn new(glyphs: &[Glyph], places: [Option<usize>; 4]) -> Option<Self> {
        let [tl, tr, bl, br] = places.map(|p| p.map(|i| &glyphs[i]));
        let ranks: Vec<&[f32; SIGNS]> = tl
            .map(|g| &g.upright)
            .into_iter()
            .chain(br.map(|g| &g.inverted))
            .collect();
        let suits: Vec<(&Glyph, bool)> = tr
            .map(|g| (g, false))
            .into_iter()
            .chain(bl.map(|g| (g, true)))
            .collect();
        let mut colours = places.iter().flatten().map(|&i| glyphs[i].red);
        let first = colours.next()?;
        if ranks.is_empty() || suits.is_empty() || colours.any(|c| c != first) {
            return None;
        }
        let (rank, rank_sure, rank_mean, rank_lead) = choose(13, ranks.len(), |r, k| ranks[k][r])?;
        let (suit, suit_sure, suit_mean, _) = choose(4, suits.len(), |s, k| suits[k].0.suit(suits[k].1, s))?;
        let n = (ranks.len() + suits.len()) as f32;
        let likeness = (rank_mean * ranks.len() as f32 + suit_mean * suits.len() as f32) / n;
        // Deux signes seulement : ils doivent être nets, ou la hauteur bien plus proche d'un modèle que de tous les
        // autres (une police inconnue ressemble moins à chacun, mais toujours plus au bon).
        let clear = rank_mean >= PAIR_MIN || (rank_lead >= LEAD_MIN && suit_mean >= SURE_MIN);
        if n < 3.0 && (suit_mean < PAIR_MIN || !clear) {
            return None;
        }
        Some(Self {
            places,
            label: CardLabel::new(Rank::ALL[rank], Suit::ALL[suit]),
            likeness,
            lead: rank_lead,
            confidence: rank_sure * suit_sure,
        })
    }

    /// La carte, dans l'image d'origine : `back` y ramène un point vu sous le point de vue de la carte.
    fn card(&self, glyphs: &[Glyph], back: impl Fn(Point) -> Point) -> Card {
        let corner = |g: usize| {
            let a = glyphs[g].area;
            // Cadre droit qui contient le signe, tel qu'on le voit dans l'image.
            let tips =
                [(a.x0, a.y0), (a.x1, a.y0), (a.x1, a.y1), (a.x0, a.y1)].map(|(x, y)| back(Point::new(x, y)));
            let span = |v: [f32; 4]| {
                v.iter().copied().fold(f32::MIN, f32::max) - v.iter().copied().fold(f32::MAX, f32::min)
            };
            Corner {
                center: back(a.center()),
                width: span(tips.map(|p| p.x)),
                height: span(tips.map(|p| p.y)),
                confidence: self.confidence,
                label: self.label,
            }
        };
        // Les signes de couleur ont tous la même taille : elle donne celle de la carte, et la place de chaque
        // signe donne son centre, même si une partie est cachée.
        let suits: Vec<Bounds> = self.places[1..3]
            .iter()
            .flatten()
            .map(|&g| glyphs[g].area)
            .collect();
        let n = suits.len().max(1) as f32;
        let (w, h) = (
            suits.iter().map(Bounds::w).sum::<f32>() / n,
            suits.iter().map(Bounds::h).sum::<f32>() / n,
        );
        let mut middle = Point::default();
        for (place, g) in self.places.iter().enumerate() {
            let Some(g) = *g else { continue };
            let p = glyphs[g].area.center();
            let side = |far: bool| if far { -1.0 } else { 1.0 };
            middle.x += p.x + side(place % 2 == 1) * 0.8 * w;
            middle.y += p.y + side(place >= 2) * 1.1 * h;
        }
        let count = self.count().max(1) as f32;
        let middle = Point::new(middle.x / count, middle.y / count);
        let outline = Quad(
            [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .map(|(x, y)| back(Point::new(middle.x + x * 1.5 * w, middle.y + y * 1.95 * h))),
        );
        Card {
            label: self.label,
            corners: [self.places[0], self.places[3]]
                .into_iter()
                .flatten()
                .map(corner)
                .collect(),
            confidence: self.confidence,
            center: back(middle),
            outline: Some(outline),
            pips: None,
            track: None,
        }
    }
}

/// Meilleur signe parmi `n` d'après `views` vues : numéro, confiance, ressemblance moyenne, avance sur le
/// deuxième. `None` si une des vues ne lui ressemble pas.
fn choose(n: usize, views: usize, score: impl Fn(usize, usize) -> f32) -> Option<(usize, f32, f32, f32)> {
    let mean = |s: usize| (0..views).map(|k| score(s, k)).sum::<f32>() / views as f32;
    let best = (0..n).max_by(|&a, &b| mean(a).total_cmp(&mean(b)))?;
    if (0..views).any(|k| score(best, k) < SIGN_MIN) {
        return None;
    }
    let second = (0..n).filter(|&s| s != best).map(mean).fold(0.0, f32::max);
    let doubt: f32 = (0..views).map(|k| 1.0 - score(best, k)).product();
    // Deux signes presque aussi ressemblants : on ne tranche qu'à moitié.
    let lead = mean(best) - second;
    let margin = (lead / 0.06).clamp(0.5, 1.0);
    Some((best, (1.0 - doubt) * margin, mean(best), lead))
}

/// `left` et `right` sur la même ligne d'une carte ; `suit` est celui des deux qui porte la couleur.
fn same_row(left: &Glyph, right: &Glyph, suit: &Glyph) -> bool {
    let (l, r) = (left.area.center(), right.area.center());
    let (w, h) = (suit.area.w(), suit.area.h());
    alike(left, right) && (1.1..2.3).contains(&((r.x - l.x) / w)) && (r.y - l.y).abs() < 0.4 * h
}

/// `top` au-dessus de `bottom`, du même côté d'une carte.
fn same_column(top: &Glyph, bottom: &Glyph, suit: &Glyph) -> bool {
    let (t, b) = (top.area.center(), bottom.area.center());
    let (w, h) = (suit.area.w(), suit.area.h());
    alike(top, bottom) && (1.6..3.2).contains(&((b.y - t.y) / h)) && (b.x - t.x).abs() < 0.6 * w
}

/// Même teinte, hauteurs voisines, et aucun des deux bien plus étroit : ce serait un bout de signe qui dépasse d'une
/// autre carte (le montant d'un roi, qu'on prendrait pour un valet).
fn alike(a: &Glyph, b: &Glyph) -> bool {
    a.red == b.red
        && (0.45..2.2).contains(&(a.area.w() / b.area.w()))
        && (0.6..1.67).contains(&(a.area.h() / b.area.h()))
}

/// Rien que du papier entre deux signes : ils sont sur la même carte (ou sur des cartes qui se touchent).
fn joined(img: &RgbImage, view: View, a: &Glyph, b: &Glyph) -> bool {
    let (p, q) = (a.area.center(), b.area.center());
    let (mut between, mut blank) = (0, 0);
    for i in 1..40 {
        let t = i as f32 / 40.0;
        let at = Point::new(p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * t);
        if a.area.holds(at) || b.area.holds(at) {
            continue;
        }
        between += 1;
        let at = view.back(at);
        let inside = at.x >= 0.0 && at.y >= 0.0 && at.x < img.width() as f32 && at.y < img.height() as f32;
        blank += usize::from(inside && paper(img.get_pixel(at.x as u32, at.y as u32).0));
    }
    blank * 10 >= between * 7
}

/// Toutes les cartes que les signes peuvent former.
fn hands(img: &RgbImage, view: View, glyphs: &[Glyph]) -> Vec<Hand> {
    let pick = |test: &dyn Fn(&Glyph) -> bool| -> Vec<usize> {
        (0..glyphs.len()).filter(|&i| test(&glyphs[i])).collect()
    };
    let rank_up = pick(&|g| g.best_rank(false) >= SIGN_MIN);
    let rank_down = pick(&|g| g.best_rank(true) >= SIGN_MIN);
    let suit_up = pick(&|g| g.best_suit(false) >= SIGN_MIN);
    let suit_down = pick(&|g| g.best_suit(true) >= SIGN_MIN);
    // Candidats à une place, et toujours la possibilité qu'elle soit cachée.
    let near = |from: &[usize], test: &dyn Fn(&Glyph) -> bool, s: usize| -> Vec<Option<usize>> {
        from.iter()
            .copied()
            .filter(|&i| i != s && test(&glyphs[i]) && joined(img, view, &glyphs[i], &glyphs[s]))
            .map(Some)
            .chain([None])
            .collect()
    };
    let mut hands = Vec::new();
    for &s in &suit_up {
        let suit = &glyphs[s];
        let tops = near(&rank_up, &|g| same_row(g, suit, suit), s);
        let bottoms = near(&rank_down, &|g| same_column(suit, g, suit), s);
        for &tl in &tops {
            for &br in &bottoms {
                hands.extend(Hand::new(glyphs, [tl, Some(s), None, br]));
                for &o in &suit_down {
                    let other = &glyphs[o];
                    if o != s
                        && (tl.is_some() || br.is_some())
                        && tl.is_none_or(|t| same_column(&glyphs[t], other, other))
                        && br.is_none_or(|b| same_row(other, &glyphs[b], other))
                    {
                        hands.extend(Hand::new(glyphs, [tl, Some(s), Some(o), br]));
                    }
                }
            }
        }
    }
    for &s in &suit_down {
        let suit = &glyphs[s];
        for &tl in &near(&rank_up, &|g| same_column(g, suit, suit), s) {
            for &br in &near(&rank_down, &|g| same_row(suit, g, suit), s) {
                hands.extend(Hand::new(glyphs, [tl, None, Some(s), br]));
            }
        }
    }
    hands
}

#[cfg(test)]
mod tests {
    use super::*;

    const INK: [u8; 3] = [25, 25, 30];
    const RED: [u8; 3] = [225, 15, 75];

    fn sign(rank: Option<Rank>, suit: Option<Suit>) -> usize {
        rank.and_then(|r| Rank::ALL.iter().position(|&x| x == r))
            .or_else(|| {
                suit.and_then(|s| Suit::ALL.iter().position(|&x| x == s))
                    .map(|i| 13 + i)
            })
            .unwrap()
    }

    /// Dessine le modèle `sign` dans le cadre (`x`, `y`, `w`, `h`), tête-bêche si demandé.
    fn stamp(img: &mut RgbImage, sign: usize, [x, y, w, h]: [u32; 4], inverted: bool, colour: [u8; 3]) {
        for (i, j) in (0..w).flat_map(|i| (0..h).map(move |j| (i, j))) {
            let mut at = (j as usize * SIDE / h as usize) * SIDE + i as usize * SIDE / w as usize;
            if inverted {
                at = AREA - 1 - at;
            }
            if TEMPLATES[sign * (AREA + 1) + 1 + at] > 127 {
                img.put_pixel(x + i, y + j, image::Rgb(colour));
            }
        }
    }

    /// Une carte de casino de 200 × 165 posée en (`x`, `y`).
    fn draw(img: &mut RgbImage, x: u32, y: u32, label: &str) {
        let label: CardLabel = label.parse().unwrap();
        let colour = if label.suit.is_red() { RED } else { INK };
        for (i, j) in (0..200).flat_map(|i| (0..165).map(move |j| (i, j))) {
            img.put_pixel(x + i, y + j, image::Rgb([238, 232, 240]));
        }
        let (rank, suit) = (sign(Some(label.rank), None), sign(None, Some(label.suit)));
        stamp(img, rank, [x + 14, y + 13, 56, 44], false, colour);
        stamp(img, suit, [x + 121, y + 14, 58, 42], false, colour);
        stamp(img, suit, [x + 21, y + 109, 58, 42], true, colour);
        stamp(img, rank, [x + 130, y + 108, 56, 44], true, colour);
    }

    fn felt() -> RgbImage {
        RgbImage::from_pixel(1200, 700, image::Rgb([0, 178, 172]))
    }

    fn codes(cards: &[CasinoCard]) -> Vec<String> {
        let mut codes: Vec<String> = cards.iter().map(|c| c.card.label.code()).collect();
        codes.sort();
        codes
    }

    #[test]
    fn every_card_is_read() {
        let reader = CasinoReader::default();
        for suit in Suit::ALL {
            let mut img = felt();
            let mut expected = Vec::new();
            for (i, rank) in Rank::ALL.into_iter().enumerate() {
                let label = CardLabel::new(rank, suit).code();
                draw(&mut img, 20 + i as u32 % 5 * 230, 20 + i as u32 / 5 * 200, &label);
                expected.push(label);
            }
            expected.sort();
            let cards = reader.read(&img);
            assert_eq!(codes(&cards), expected);
            assert!(cards.iter().all(|c| c.complete));
        }
    }

    #[test]
    fn two_identical_overlapping_cards_stay_two() {
        // Sabot de plusieurs jeux : deux dames de trèfle, l'une couvrant le haut droit de l'autre.
        let mut img = felt();
        draw(&mut img, 300, 300, "QC");
        draw(&mut img, 400, 205, "QC");
        assert_eq!(codes(&CasinoReader::default().read(&img)), ["QC", "QC"]);
    }

    #[test]
    fn tilted_cards_are_read_in_place() {
        for deg in [-33.0_f32, -18.0, 7.0, 30.0] {
            let mut img = RgbImage::from_pixel(400, 400, image::Rgb([0, 178, 172]));
            draw(&mut img, 100, 118, "7D");
            let img = imaging::rotate_expand(&img, deg.to_radians());
            let cards = CasinoReader::default().read(&img);
            assert_eq!(codes(&cards), ["7D"], "{deg}°");
            let middle = Point::new(img.width() as f32 / 2.0, img.height() as f32 / 2.0);
            assert!(cards[0].card.center.distance(middle) < 15.0, "{deg}°");
        }
    }

    #[test]
    fn sheared_cards_of_the_side_seats_are_read() {
        // Lignes et colonnes de la carte telles qu'on les voit depuis une place de côté.
        for (row, column) in [(-18.0, 52.0), (-24.0, 30.0), (18.0, 128.0)] {
            for label in ["AC", "2S", "9C", "JD", "10H", "KS"] {
                let mut flat = RgbImage::from_pixel(400, 400, image::Rgb([0, 178, 172]));
                draw(&mut flat, 100, 118, label);
                let view = View::new((row, column));
                let sampler = imaging::Bilinear::new(&flat);
                let img = RgbImage::from_fn(500, 500, |x, y| {
                    let p = view.straighten(Point::new(x as f32 - 250.0, y as f32 - 250.0));
                    let at = Point::new(p.x + 200.0, p.y + 200.0);
                    let inside = (0.0..399.0).contains(&at.x) && (0.0..399.0).contains(&at.y);
                    image::Rgb(if inside {
                        sampler.at(at.x, at.y).map(|v| v as u8)
                    } else {
                        [0, 178, 172]
                    })
                });
                let cards = CasinoReader::default().read(&img);
                assert_eq!(codes(&cards), [label], "vue ({row}, {column})");
            }
        }
    }

    #[test]
    fn an_empty_table_has_no_card() {
        assert!(CasinoReader::default().read(&felt()).is_empty());
    }
}
