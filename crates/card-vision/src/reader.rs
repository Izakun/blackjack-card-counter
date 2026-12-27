//! Deuxième étage : chaque coin est agrandi, montré dans plusieurs sens, et nommé par `corners.onnx`.

use std::collections::HashMap;
use std::f32::consts::FRAC_PI_4;

use image::RgbImage;

use crate::error::{Error, Result};
use crate::finder::Spot;
use crate::geometry::{Corner, Point, softmax_in_place};
use crate::imaging::{self, Bilinear, CROP, View};
use crate::label::{CardLabel, Rank, Suit};
use crate::runtime::{Model, Tensor4};

/// Sorties de hauteur du lecteur : 13 hauteurs puis « pas un coin ».
const RANKS_OUT: usize = 14;
/// Dernière sortie de hauteur : ce n'est pas un coin de carte.
pub(crate) const NOTHING: usize = 13;
const SUITS_OUT: usize = 4;
/// Poids de l'avis du détecteur dans le choix du nom.
const FIRST: f32 = 0.4;
/// Points envoyés au modèle en une fois.
const BATCH: usize = 256;
/// Agrandissement de référence pour décider de réduire l'image avant de lire de grands coins.
const REFERENCE_ZOOM: f32 = 1.22;

/// Huit sens, de 45° en 45°.
fn eight_turns(zoom: f32) -> impl Iterator<Item = View> {
    (0..8).map(move |i| View {
        turn: i as f32 * FRAC_PI_4,
        zoom,
    })
}

/// Vues du mode normal : 8 sens.
pub(crate) fn normal_views() -> Vec<View> {
    eight_turns(1.22).collect()
}

/// Vues du mode précis et de la relecture du balayage : 8 sens, deux agrandissements.
pub(crate) fn fine_views() -> Vec<View> {
    eight_turns(1.12).chain(eight_turns(1.35)).collect()
}

/// Vue du tri rapide du balayage : une seule, à l'endroit (le lecteur reconnaît les coins dans tous les sens ;
/// une deuxième vue doublait le temps sans trouver plus de cartes sur les scènes de test).
pub(crate) fn quick_views() -> Vec<View> {
    vec![View {
        turn: 0.0,
        zoom: 1.22,
    }]
}

/// Un endroit à lire : centre et diagonale du coin supposé.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Target {
    pub(crate) center: Point,
    pub(crate) diagonal: f32,
}

/// Lecture d'un endroit, moyenne sur toutes les vues : probabilités des hauteurs (dernière : pas un coin) et des
/// couleurs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Reading {
    pub(crate) rank: [f32; RANKS_OUT],
    pub(crate) suit: [f32; SUITS_OUT],
}

impl Reading {
    /// Probabilité que l'endroit soit un coin de carte.
    pub(crate) fn corner_probability(&self) -> f32 {
        1.0 - self.rank[NOTHING]
    }
}

/// Images réduites par puissances de deux, calculées à la demande, pour lire de grands coins sans crénelage
/// (comme à l'apprentissage).
#[derive(Debug)]
struct Pyramid<'a> {
    full: &'a RgbImage,
    reduced: HashMap<u32, RgbImage>,
}

impl<'a> Pyramid<'a> {
    fn new(full: &'a RgbImage) -> Self {
        Self {
            full,
            reduced: HashMap::new(),
        }
    }

    /// Facteur de réduction à appliquer pour un coin de diagonale `diagonal`.
    fn factor(diagonal: f32) -> u32 {
        let ratio = diagonal * REFERENCE_ZOOM / CROP as f32;
        if ratio > 1.0 / 0.7 {
            2_u32.pow(ratio.log2().floor() as u32)
        } else {
            1
        }
    }

    /// Image réduite déjà calculée (l'image entière sinon).
    fn get(&self, factor: u32) -> &RgbImage {
        self.reduced.get(&factor).unwrap_or(self.full)
    }

    fn level(&mut self, factor: u32) -> &RgbImage {
        if factor <= 1 {
            return self.full;
        }
        self.reduced
            .entry(factor)
            .or_insert_with(|| imaging::reduce(self.full, factor))
    }
}

/// Le lecteur de coins.
#[derive(Debug)]
pub(crate) struct CornerReader<M> {
    model: M,
}

impl<M: Model> CornerReader<M> {
    pub(crate) fn new(model: M) -> Self {
        Self { model }
    }

    /// Lit chaque endroit de `targets` sous toutes les `views`.
    pub(crate) fn read(
        &mut self,
        img: &RgbImage,
        targets: &[Target],
        views: &[View],
    ) -> Result<Vec<Reading>> {
        let mut pyramid = Pyramid::new(img);
        // Les images réduites nécessaires sont calculées d'abord : ensuite, tout se lit sans les modifier.
        for t in targets {
            pyramid.level(Pyramid::factor(t.diagonal));
        }
        let pyramid = &pyramid;
        let patch = 3 * CROP * CROP;
        let per_target = views.len() * patch;
        let workers = std::thread::available_parallelism()
            .map_or(1, std::num::NonZero::get)
            .min(8);
        let mut readings = Vec::with_capacity(targets.len());
        for chunk in targets.chunks(BATCH) {
            let mut input = Tensor4::zeros([chunk.len() * views.len(), 3, CROP, CROP]);
            // Préparation des vignettes répartie sur les cœurs du processeur.
            let per_worker = chunk.len().div_ceil(workers).max(1);
            std::thread::scope(|scope| {
                for (targets, out) in chunk
                    .chunks(per_worker)
                    .zip(input.data.chunks_mut(per_worker * per_target))
                {
                    scope.spawn(move || {
                        for (target, out) in targets.iter().zip(out.chunks_mut(per_target)) {
                            let z = Pyramid::factor(target.diagonal);
                            let sampler = Bilinear::new(pyramid.get(z));
                            let zf = z as f32;
                            let center = Point::new(target.center.x / zf, target.center.y / zf);
                            for (view, out) in views.iter().zip(out.chunks_mut(patch)) {
                                imaging::sample_patch_bgr(&sampler, center, target.diagonal / zf, *view, out);
                            }
                        }
                    });
                }
            });
            let outputs = self.model.run(&input)?;
            let (rank, suit) = match outputs.as_slice() {
                [rank, suit, ..] => (&rank.data, &suit.data),
                _ => return Err(unexpected("deux sorties attendues (rank, suit)")),
            };
            let n = input.shape[0];
            if rank.len() != n * RANKS_OUT || suit.len() != n * SUITS_OUT {
                return Err(unexpected("taille des sorties"));
            }
            readings.extend((0..chunk.len()).map(|i| average(rank, suit, i, views.len())));
        }
        Ok(readings)
    }
}

fn unexpected(reason: &str) -> Error {
    Error::UnexpectedOutput {
        name: "corners.onnx",
        reason: reason.to_owned(),
    }
}

/// Moyenne des probabilités des `views` vues du point `i`.
fn average(rank: &[f32], suit: &[f32], i: usize, views: usize) -> Reading {
    let mut reading = Reading {
        rank: [0.0; RANKS_OUT],
        suit: [0.0; SUITS_OUT],
    };
    for k in 0..views {
        let row = i * views + k;
        let mut r: [f32; RANKS_OUT] = std::array::from_fn(|j| rank[row * RANKS_OUT + j]);
        let mut s: [f32; SUITS_OUT] = std::array::from_fn(|j| suit[row * SUITS_OUT + j]);
        softmax_in_place(&mut r);
        softmax_in_place(&mut s);
        reading
            .rank
            .iter_mut()
            .zip(r)
            .for_each(|(a, b)| *a += b / views as f32);
        reading
            .suit
            .iter_mut()
            .zip(s)
            .for_each(|(a, b)| *a += b / views as f32);
    }
    reading
}

/// Nomme les coins. Le nom choisi mélange les avis des deux modèles (ils se trompent rarement ensemble) ; un
/// coin trouvé par le balayage n'a pas d'avis du détecteur, seul le lecteur compte. La confiance rendue est celle
/// du lecteur dans ce nom : la même échelle pour tous les coins.
pub(crate) fn name(spots: &[Spot], readings: &[Reading], min_score: f32) -> Vec<Corner> {
    spots
        .iter()
        .zip(readings)
        .filter(|(_, r)| r.rank[NOTHING] <= 0.5)
        .filter_map(|(spot, r)| {
            let mut best: Option<(CardLabel, f32, f32)> = None;
            for (p, rank) in Rank::ALL.into_iter().enumerate() {
                for (q, suit) in Suit::ALL.into_iter().enumerate() {
                    let label = CardLabel::new(rank, suit);
                    let reader = r.rank[p] * r.suit[q];
                    let sure = if spot.votes.is_empty() {
                        reader
                    } else {
                        (1.0 - FIRST) * reader + FIRST * spot.votes.get(label)
                    };
                    if sure > best.map_or(min_score, |b| b.1) {
                        best = Some((label, sure, reader));
                    }
                }
            }
            best.map(|(label, _, confidence)| Corner {
                center: spot.center,
                width: spot.width,
                height: spot.height,
                confidence,
                label,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finder::Votes;
    use crate::runtime::Output;

    /// Faux lecteur : voit toujours la même carte, avec la même assurance.
    struct FixedReader {
        rank: usize,
        suit: usize,
        calls: usize,
    }

    impl Model for FixedReader {
        fn run(&mut self, input: &Tensor4) -> Result<Vec<Output>> {
            self.calls += 1;
            let n = input.shape[0];
            let mut rank = vec![-5.0; n * RANKS_OUT];
            let mut suit = vec![-5.0; n * SUITS_OUT];
            for i in 0..n {
                rank[i * RANKS_OUT + self.rank] = 5.0;
                suit[i * SUITS_OUT + self.suit] = 5.0;
            }
            Ok(vec![
                Output {
                    shape: vec![n, RANKS_OUT],
                    data: rank,
                },
                Output {
                    shape: vec![n, SUITS_OUT],
                    data: suit,
                },
            ])
        }
    }

    fn spot(votes: Votes) -> Spot {
        Spot {
            center: Point::new(20.0, 20.0),
            width: 10.0,
            height: 15.0,
            score: 0.9,
            votes,
        }
    }

    #[test]
    fn view_sets() {
        assert_eq!(normal_views().len(), 8);
        assert_eq!(fine_views().len(), 16);
        assert_eq!(quick_views().len(), 1);
    }

    #[test]
    fn reads_in_batches_and_names_the_card() {
        let img = RgbImage::from_pixel(64, 64, image::Rgb([250, 250, 250]));
        let mut reader = CornerReader::new(FixedReader {
            rank: 11,
            suit: 3,
            calls: 0,
        });
        let targets = vec![
            Target {
                center: Point::new(20.0, 20.0),
                diagonal: 18.0
            };
            BATCH + 3
        ];
        let readings = reader.read(&img, &targets, &normal_views()).unwrap();
        assert_eq!(readings.len(), BATCH + 3);
        assert_eq!(reader.model.calls, 2);
        let corners = name(&[spot(Votes::default())], &readings[..1], 0.35);
        assert_eq!(corners.len(), 1);
        assert_eq!(corners[0].label.code(), "QS");
        assert!(corners[0].confidence > 0.99);
    }

    #[test]
    fn not_a_corner_is_dropped() {
        let img = RgbImage::from_pixel(64, 64, image::Rgb([250, 250, 250]));
        let mut reader = CornerReader::new(FixedReader {
            rank: NOTHING,
            suit: 0,
            calls: 0,
        });
        let readings = reader
            .read(
                &img,
                &[Target {
                    center: Point::new(20.0, 20.0),
                    diagonal: 18.0,
                }],
                &quick_views(),
            )
            .unwrap();
        assert!(readings[0].corner_probability() < 0.01);
        assert!(name(&[spot(Votes::default())], &readings, 0.35).is_empty());
    }

    #[test]
    fn finder_vote_can_change_the_name_but_not_the_confidence() {
        // Le lecteur hésite entre K♥ et K♦ ; le détecteur penche pour K♦.
        let mut rank = [0.0; RANKS_OUT];
        rank[12] = 1.0;
        let reading = Reading {
            rank,
            suit: [0.0, 0.45, 0.55, 0.0],
        };
        let votes = Votes::single("KD".parse().unwrap(), 0.9);
        let corners = name(&[spot(votes)], &[reading], 0.35);
        assert_eq!(corners[0].label.code(), "KD");
        assert!((corners[0].confidence - 0.45).abs() < 1e-6);
    }

    #[test]
    fn large_corners_are_read_on_a_reduced_image() {
        assert_eq!(Pyramid::factor(30.0), 1);
        assert_eq!(Pyramid::factor(80.0), 2);
        assert_eq!(Pyramid::factor(200.0), 4);
    }
}
