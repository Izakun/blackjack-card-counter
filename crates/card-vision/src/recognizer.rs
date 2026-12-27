//! La reconnaissance complète : repérage, lecture, balayage du papier, assemblage, filtre du direct.

use std::time::{Duration, Instant};

use image::RgbImage;

use crate::assembly::{Stabilizer, assemble, sort_reading_order};
use crate::casino::CasinoReader;
use crate::error::Result;
use crate::finder::{CornerFinder, Spot, Votes};
use crate::geometry::{Card, Corner, median};
use crate::hands::{Hand, group_hands};
use crate::reader::{CornerReader, Target, fine_views, name, normal_views, quick_views};
use crate::runtime::{Model, ModelSpec, OnnxModel, Runtime, SessionOptions};
use crate::sweep;
use crate::tracker::TableTracker;

/// Confiance minimale d'un coin lu après repérage par le détecteur.
const READ_MIN: f32 = 0.35;
/// Confiance minimale d'un coin trouvé par le balayage (seul le lecteur en répond : on exige plus).
const SWEEP_MIN: f32 = 0.75;
/// Probabilité minimale d'être un coin, au tri rapide du balayage.
const SWEEP_CORNER_MIN: f32 = 0.5;

/// Description du détecteur de coins `cards.onnx`.
pub const FINDER_SPEC: ModelSpec = ModelSpec {
    name: "cards.onnx",
    input: "images",
    outputs: &["output"],
};
/// Description du lecteur de coins `corners.onnx`.
pub const READER_SPEC: ModelSpec = ModelSpec {
    name: "corners.onnx",
    input: "x",
    outputs: &["rank", "suit"],
};

/// Réglages de la reconnaissance.
#[expect(
    clippy::struct_excessive_bools,
    reason = "options indépendantes de la reconnaissance"
)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RecognizerOptions {
    /// Mode précis : image aussi penchée et découpée en morceaux agrandis, coins relus dans 16 vues. Plus lent ;
    /// pour les photos de biais et les petites cartes.
    pub precise: bool,
    /// En direct : une carte incertaine doit être vue deux fois au même endroit pour être rendue.
    pub live: bool,
    /// Balayage du papier par le lecteur (cartes dessinées, petites cartes).
    pub sweep: bool,
    /// Seuil de score du détecteur ; le lecteur refait le tri ensuite.
    pub finder_threshold: f32,
    /// Lecture par les symboles du centre des cartes entières : confirme ou corrige l'index, et trouve les
    /// cartes dont l'index est illisible.
    pub pips: bool,
}

impl Default for RecognizerOptions {
    fn default() -> Self {
        Self {
            precise: false,
            live: true,
            sweep: true,
            finder_threshold: 0.2,
            pips: true,
        }
    }
}

/// Résultat d'une reconnaissance.
#[derive(Debug, Clone, PartialEq)]
pub struct Recognition {
    /// Cartes, par rangées de haut en bas puis de gauche à droite.
    pub cards: Vec<Card>,
    /// Mains (croupier et joueurs), sur une table de casino ; vide ailleurs.
    pub hands: Vec<Hand>,
    /// Faux si relire la scène, même immobile, peut encore préciser ou retirer une carte (tables de casino).
    pub settled: bool,
    /// Table de casino : ses cartes sont suivies d'une image à l'autre, il faut la relire régulièrement.
    pub table: bool,
    /// Durée du calcul.
    pub elapsed: Duration,
    /// Durée de chaque étape, dans l'ordre.
    pub stages: Vec<(&'static str, Duration)>,
}

/// Reconnaît les cartes d'une image.
///
/// Garde un petit état d'une image à l'autre (filtre du direct, tailles de coin utiles) : un objet par flux
/// d'images, à remettre à zéro avec [`CardRecognizer::reset`] quand la source change.
#[derive(Debug)]
pub struct CardRecognizer<F = OnnxModel, R = OnnxModel> {
    finder: CornerFinder<F>,
    reader: CornerReader<R>,
    options: RecognizerOptions,
    stabilizer: Stabilizer,
    remembered_scales: Vec<f32>,
    casino: CasinoReader,
    /// Une carte de casino entière a été vue : les modèles, qui ne savent pas les lire, ne servent plus.
    casino_table: bool,
    tracker: TableTracker,
}

impl CardRecognizer<OnnxModel, OnnxModel> {
    /// Ouvre les deux modèles depuis leur contenu.
    ///
    /// # Errors
    /// Si un modèle ne s'ouvre pas.
    pub fn from_models(
        runtime: &Runtime,
        finder: &[u8],
        reader: &[u8],
        session: SessionOptions,
        options: RecognizerOptions,
    ) -> Result<Self> {
        // La carte graphique ne sert qu'au détecteur (une grande image à la fois). Le lecteur traite des milliers de
        // petites vignettes par lots : les allers-retours avec la carte graphique y coûtent plus que le calcul
        // (mesuré sur Intel Iris Xe : 1,1 s sur le processeur, 1,3 s sur la carte graphique).
        let reader_session = SessionOptions {
            accelerator: crate::runtime::Accelerator::Cpu,
            ..session
        };
        Ok(Self::new(
            runtime.open(finder, FINDER_SPEC, session)?,
            runtime.open(reader, READER_SPEC, reader_session)?,
            options,
        ))
    }

    /// Ouvre les modèles intégrés au binaire.
    ///
    /// # Errors
    /// Si un modèle ne s'ouvre pas.
    #[cfg(feature = "embedded-models")]
    pub fn with_embedded_models(
        runtime: &Runtime,
        session: SessionOptions,
        options: RecognizerOptions,
    ) -> Result<Self> {
        Self::from_models(
            runtime,
            crate::models::FINDER,
            crate::models::READER,
            session,
            options,
        )
    }

    /// Où calcule le détecteur (le lecteur calcule toujours sur le processeur).
    #[must_use]
    pub fn accelerator(&self) -> crate::runtime::Accelerator {
        self.finder.model().accelerator()
    }
}

impl<F: Model, R: Model> CardRecognizer<F, R> {
    /// Assemble une reconnaissance à partir de deux modèles quelconques.
    pub fn new(finder: F, reader: R, options: RecognizerOptions) -> Self {
        Self {
            finder: CornerFinder::new(finder, options.finder_threshold),
            reader: CornerReader::new(reader),
            options,
            stabilizer: Stabilizer::default(),
            remembered_scales: Vec::new(),
            casino: CasinoReader::default(),
            casino_table: false,
            tracker: TableTracker::default(),
        }
    }

    /// Réglages en cours.
    pub fn options(&self) -> RecognizerOptions {
        self.options
    }

    /// Change les réglages (le seuil du détecteur compris).
    pub fn set_options(&mut self, options: RecognizerOptions) {
        if options != self.options {
            self.finder.set_min_score(options.finder_threshold);
            self.options = options;
        }
    }

    /// Oublie les images précédentes : à appeler quand la source change.
    pub fn reset(&mut self) {
        self.stabilizer.reset();
        self.remembered_scales.clear();
        self.casino_table = false;
        self.tracker.reset();
    }

    /// Oublie les cartes suivies, sans changer de source : celles qui sont encore là seront relues.
    pub fn forget_cards(&mut self) {
        self.stabilizer.reset();
        self.tracker.reset();
    }

    /// Cartes visibles sur `img`.
    ///
    /// # Errors
    /// Si un modèle échoue.
    pub fn recognize(&mut self, img: &RgbImage) -> Result<Recognition> {
        let start = Instant::now();
        let mut stages = Vec::new();
        let mut lap = Instant::now();
        let mut mark = |name: &'static str| {
            stages.push((name, lap.elapsed()));
            lap = Instant::now();
        };
        let table = self.casino.read(img);
        self.casino_table |= table.iter().any(|c| c.complete);
        mark("cartes de casino");
        if self.casino_table {
            let mut cards: Vec<Card> = table.into_iter().map(|c| c.card).collect();
            if self.options.live {
                cards = self.tracker.update(img, cards, start);
            }
            sort_reading_order(&mut cards);
            return Ok(Recognition {
                hands: group_hands(&cards),
                settled: !self.options.live || self.tracker.settled(),
                table: true,
                cards,
                elapsed: start.elapsed(),
                stages,
            });
        }
        let spots = self.finder.find(img, self.options.precise)?;
        mark("détecteur");
        let views = if self.options.precise {
            fine_views()
        } else {
            normal_views()
        };
        let targets: Vec<Target> = spots
            .iter()
            .map(|s| Target {
                center: s.center,
                diagonal: s.diagonal(),
            })
            .collect();
        let readings = self.reader.read(img, &targets, &views)?;
        let mut corners = name(&spots, &readings, READ_MIN);
        mark("lecture");
        if self.options.sweep {
            corners = self.sweep(img, &spots, corners)?;
            mark("balayage");
        }
        let mut cards = assemble(corners);
        if self.options.pips {
            crate::crosscheck::apply(img, &mut cards);
            mark("symboles");
        }
        if self.options.live {
            cards = self.stabilizer.filter(cards);
        }
        sort_reading_order(&mut cards);
        Ok(Recognition {
            hands: Vec::new(),
            settled: true,
            table: false,
            cards,
            elapsed: start.elapsed(),
            stages,
        })
    }

    /// Balaye le papier à chaque taille de coin plausible ; les coins déjà trouvés sont exclus.
    fn sweep(&mut self, img: &RgbImage, spots: &[Spot], mut corners: Vec<Corner>) -> Result<Vec<Corner>> {
        let found = median(spots.iter().map(Spot::diagonal));
        let sizes = sweep::scales(
            img.width() as f32,
            img.height() as f32,
            found,
            &self.remembered_scales,
        );
        let mut useful = Vec::new();
        for d in sizes {
            let more = self.scan(img, &corners, d)?;
            if !more.is_empty() {
                useful.push(d);
                corners.extend(more);
            }
        }
        // Sans repère du détecteur, on retient les tailles utiles pour l'image suivante.
        if spots.is_empty() {
            self.remembered_scales = useful;
        }
        Ok(corners)
    }

    /// Un balayage à la taille de coin `d` : tri rapide (est-ce un coin ?), puis lecture complète des meilleurs.
    fn scan(&mut self, img: &RgbImage, known: &[Corner], d: f32) -> Result<Vec<Corner>> {
        let mask = sweep::paper_mask(img, known, d);
        let points = sweep::candidates(&mask, img.width() as usize, img.height() as usize, known, d);
        if points.is_empty() {
            return Ok(Vec::new());
        }
        let at = |p: &crate::geometry::Point| Target {
            center: *p,
            diagonal: d,
        };
        let quick = self
            .reader
            .read(img, &points.iter().map(at).collect::<Vec<_>>(), &quick_views())?;
        let scores: Vec<f32> = quick
            .iter()
            .map(crate::reader::Reading::corner_probability)
            .collect();
        let kept = sweep::peaks(&points, &scores, d, SWEEP_CORNER_MIN);
        if kept.is_empty() {
            return Ok(Vec::new());
        }
        let side = d / std::f32::consts::SQRT_2;
        let spots: Vec<Spot> = kept
            .iter()
            .map(|&center| Spot {
                center,
                width: side,
                height: side,
                score: 0.0,
                votes: Votes::default(),
            })
            .collect();
        let readings = self
            .reader
            .read(img, &kept.iter().map(at).collect::<Vec<_>>(), &fine_views())?;
        Ok(sweep::outside(name(&spots, &readings, SWEEP_MIN), known, d))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::{Output, Tensor4};

    /// Faux détecteur : ne trouve rien.
    struct Blind;
    impl Model for Blind {
        fn run(&mut self, _: &Tensor4) -> Result<Vec<Output>> {
            Ok(vec![Output {
                shape: vec![1, 56, 1],
                data: vec![0.0; 56],
            }])
        }
    }

    /// Faux lecteur : voit un 7♣ partout.
    struct Sees7C;
    impl Model for Sees7C {
        fn run(&mut self, input: &Tensor4) -> Result<Vec<Output>> {
            let n = input.shape[0];
            let rank = (0..n)
                .flat_map(|_| (0..14).map(|j| if j == 6 { 8.0 } else { -8.0 }))
                .collect();
            let suit = (0..n)
                .flat_map(|_| (0..4).map(|j| if j == 0 { 8.0 } else { -8.0 }))
                .collect();
            Ok(vec![
                Output {
                    shape: vec![n, 14],
                    data: rank,
                },
                Output {
                    shape: vec![n, 4],
                    data: suit,
                },
            ])
        }
    }

    fn card_on_felt() -> RgbImage {
        // Une carte blanche sur un tapis vert.
        RgbImage::from_fn(200, 150, |x, y| {
            image::Rgb(if (60..120).contains(&x) && (30..110).contains(&y) {
                [245, 245, 240]
            } else {
                [20, 110, 50]
            })
        })
    }

    #[test]
    fn blind_finder_and_no_sweep_find_nothing() {
        let options = RecognizerOptions {
            sweep: false,
            live: false,
            ..RecognizerOptions::default()
        };
        let mut r = CardRecognizer::new(Blind, Sees7C, options);
        assert!(r.recognize(&card_on_felt()).unwrap().cards.is_empty());
    }

    #[test]
    fn sweep_finds_cards_the_finder_missed_and_remembers_the_size() {
        let options = RecognizerOptions {
            live: false,
            ..RecognizerOptions::default()
        };
        let mut r = CardRecognizer::new(Blind, Sees7C, options);
        let cards = r.recognize(&card_on_felt()).unwrap().cards;
        assert!(!cards.is_empty());
        assert!(cards.iter().all(|c| c.label.code() == "7C"));
        assert!(!r.remembered_scales.is_empty());
        r.reset();
        assert!(r.remembered_scales.is_empty());
    }

    #[test]
    fn live_mode_waits_for_a_second_sighting() {
        let mut r = CardRecognizer::new(Blind, Sees7C, RecognizerOptions::default());
        let img = card_on_felt();
        let first = r.recognize(&img).unwrap().cards;
        let second = r.recognize(&img).unwrap().cards;
        assert!(second.len() >= first.len());
        assert!(!second.is_empty());
    }
}
