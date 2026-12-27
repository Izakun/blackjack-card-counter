//! Reconnaissance des cartes dans un thread : analyse la dernière image capturée quand l'écran a changé.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use card_vision::{
    Accelerator, Card, CardRecognizer, Hand, Holder, RecognizerOptions, Runtime, SessionOptions, group_hands,
};
use image::{GrayImage, RgbImage, imageops};
use screen_capture::Region;

use crate::capture::Frames;
use crate::lang::{fill, recognition_error, tr};

/// Résultat d'une analyse.
#[derive(Debug, Clone)]
pub(crate) struct Detection {
    /// Cartes trouvées, en pixels de l'image analysée.
    pub(crate) cards: Vec<Card>,
    /// Mains reconnues sur une table de casino ; vide ailleurs.
    pub(crate) hands: Vec<Hand>,
    /// Zone du bureau analysée.
    pub(crate) region: Region,
    /// Taille de l'image analysée.
    pub(crate) image_size: (u32, u32),
    /// Durée de l'analyse.
    pub(crate) elapsed: Duration,
    /// Analyses faites depuis le dernier changement de source (le filtre du direct en veut au moins deux).
    pub(crate) analyses: u32,
}

impl Detection {
    /// Place sur le bureau du centre de `card`, une carte de cette image.
    pub(crate) fn on_desktop(&self, card: &Card) -> (i32, i32) {
        let scale = self.region.width as f32 / self.image_size.0.max(1) as f32;
        let x = self.region.x + (card.center.x * scale) as i32;
        let y = self.region.y + (card.center.y * scale) as i32;
        (x, y)
    }

    /// `card`, une carte de cette image, est-elle dans la partie `zone` du bureau ?
    pub(crate) fn shows(&self, card: &Card, zone: Region) -> bool {
        let (x, y) = self.on_desktop(card);
        zone.contains(x, y)
    }

    /// Remplace la main du croupier par les cartes vues dans sa zone à lui, si elle en montre.
    #[must_use]
    pub(crate) fn with_dealer(self, dealer: &Self) -> Self {
        if dealer.cards.is_empty() {
            return self;
        }
        // La zone du croupier peut être dans l'image de la table : ses cartes n'y sont pas celles d'un joueur.
        let elsewhere = |c: &&Card| !self.shows(c, dealer.region);
        let table: Vec<Card> = self.cards.iter().filter(elsewhere).cloned().collect();
        let hands = group_hands(&table);
        let mut cards = dealer.cards.clone();
        cards.sort_by(|a, b| a.center.x.total_cmp(&b.center.x));
        let mut merged = vec![Hand {
            holder: Holder::Dealer,
            split: None,
            cards: (0..cards.len()).collect(),
        }];
        for hand in hands.into_iter().filter(|h| h.holder != Holder::Dealer) {
            let first = cards.len();
            cards.extend(hand.cards.iter().filter_map(|&i| table.get(i)).cloned());
            merged.push(Hand {
                holder: hand.holder,
                split: hand.split,
                cards: (first..cards.len()).collect(),
            });
        }
        Self {
            cards,
            hands: merged,
            ..self
        }
    }
}

/// Où en est la reconnaissance.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum DetectionState {
    /// Désactivée.
    #[default]
    Off,
    /// Chargement d'onnxruntime et des modèles.
    Loading,
    /// En marche, sur le processeur ou la carte graphique.
    Ready(Accelerator),
    /// Impossible de démarrer ou d'analyser.
    Failed(String),
}

/// Réglages demandés par l'interface.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct DetectionConfig {
    /// Reconnaissance active.
    pub(crate) enabled: bool,
    /// Mode précis.
    pub(crate) precise: bool,
    /// Chemin d'onnxruntime choisi par l'utilisateur.
    pub(crate) onnxruntime: Option<PathBuf>,
    /// Calcul sur la carte graphique demandé.
    pub(crate) gpu: bool,
}

#[derive(Debug, Default)]
struct Shared {
    config: Mutex<DetectionConfig>,
    result: Mutex<Option<Detection>>,
    state: Mutex<DetectionState>,
    reset: AtomicBool,
    /// Oublier les cartes suivies, sans changer de source.
    forget: AtomicBool,
    stop: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Le thread de reconnaissance. S'arrête quand l'objet est détruit.
#[derive(Debug)]
pub(crate) struct DetectionWorker {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl DetectionWorker {
    /// Démarre le thread ; `on_result` est appelé après chaque analyse, avec son résultat si elle a réussi.
    pub(crate) fn start(frames: Frames, on_result: impl Fn(Option<&Detection>) + Send + 'static) -> Self {
        let shared = Arc::new(Shared::default());
        let worker = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("reconnaissance".into())
            .spawn(move || Loop::new(&worker, frames, on_result).run())
            .inspect_err(|e| log::error!("le thread de reconnaissance ne démarre pas : {e}"))
            .ok();
        Self { shared, thread }
    }

    /// Change les réglages ; une désactivation efface le dernier résultat.
    pub(crate) fn configure(&self, config: DetectionConfig) {
        let mut current = lock(&self.shared.config);
        if *current != config {
            if !config.enabled {
                *lock(&self.shared.result) = None;
            }
            *current = config;
        }
    }

    /// Oublie les images précédentes : à appeler quand la source change.
    pub(crate) fn reset(&self) {
        self.shared.reset.store(true, Ordering::Relaxed);
        *lock(&self.shared.result) = None;
    }

    /// Oublie les cartes affichées ; celles qui sont encore visibles seront relues.
    pub(crate) fn forget_cards(&self) {
        self.shared.forget.store(true, Ordering::Relaxed);
        if let Some(result) = lock(&self.shared.result).as_mut() {
            result.cards.clear();
            result.hands.clear();
        }
    }

    /// Dernier résultat.
    pub(crate) fn result(&self) -> Option<Detection> {
        lock(&self.shared.result).clone()
    }

    /// État de la reconnaissance.
    pub(crate) fn state(&self) -> DetectionState {
        lock(&self.shared.state).clone()
    }
}

impl Drop for DetectionWorker {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Une même image (à l'écart de luminosité près) n'est analysée que deux fois : le filtre du direct garde une
/// carte vue deux fois, il n'y a rien à gagner ensuite.
const RUNS_PER_PICTURE: u32 = 2;
/// Sauf s'il reste une carte incertaine : la scène est alors relue à ce rythme, même immobile.
const REREAD_EVERY: Duration = Duration::from_millis(400);
/// Une table de casino est relue au moins à ce rythme : une carte posée ou ramassée peut trop peu changer l'image.
const REREAD_TABLE: Duration = Duration::from_secs(1);

struct Loop<'a, F> {
    shared: &'a Shared,
    frames: Frames,
    on_result: F,
    recognizer: Option<CardRecognizer>,
    /// Choix processeur / carte graphique de la reconnaissance chargée.
    loaded_gpu: bool,
    last_frame: u64,
    last_region: Option<Region>,
    seen: Option<GrayImage>,
    runs: u32,
    analyses: u32,
    /// Délai avant de relire une image inchangée, s'il y a à y gagner.
    reread: Option<Duration>,
    last_run: Option<Instant>,
}

impl<'a, F: Fn(Option<&Detection>)> Loop<'a, F> {
    fn new(shared: &'a Shared, frames: Frames, on_result: F) -> Self {
        Self {
            shared,
            frames,
            on_result,
            recognizer: None,
            loaded_gpu: false,
            last_frame: 0,
            last_region: None,
            seen: None,
            runs: 0,
            analyses: 0,
            reread: None,
            last_run: None,
        }
    }

    fn run(mut self) {
        while !self.shared.stop.load(Ordering::Relaxed) && !self.frames.stopping() {
            let config = lock(&self.shared.config).clone();
            if !config.enabled {
                *lock(&self.shared.state) = DetectionState::Off;
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            if !self.step(&config) {
                std::thread::sleep(Duration::from_millis(40));
            }
        }
    }

    /// Une analyse si une nouvelle image le justifie ; `false` s'il n'y avait rien à faire.
    fn step(&mut self, config: &DetectionConfig) -> bool {
        let options = RecognizerOptions {
            precise: config.precise,
            ..RecognizerOptions::default()
        };
        if let Err(message) = self.load(config, options) {
            *lock(&self.shared.state) = DetectionState::Failed(message);
            // On ne réessaie qu'après un changement de réglage.
            while !self.shared.stop.load(Ordering::Relaxed) && *lock(&self.shared.config) == *config {
                std::thread::sleep(Duration::from_millis(200));
            }
            return true;
        }
        let Some(recognizer) = self.recognizer.as_mut() else {
            return false;
        };
        recognizer.set_options(options);
        if self.shared.forget.swap(false, Ordering::Relaxed) {
            recognizer.forget_cards();
            self.seen = None;
            self.last_frame = 0;
        }
        let Some(frame) = self.frames.latest().filter(|f| f.number != self.last_frame) else {
            return false;
        };
        self.last_frame = frame.number;
        if self.shared.reset.swap(false, Ordering::Relaxed) || self.last_region != Some(frame.region) {
            recognizer.reset();
            self.analyses = 0;
            self.last_region = Some(frame.region);
            self.seen = None;
        }
        let thumb = thumbnail(&frame.image);
        if self.seen.as_ref().is_some_and(|seen| same_picture(seen, &thumb)) {
            let again = self
                .reread
                .zip(self.last_run)
                .is_some_and(|(delay, last)| last.elapsed() >= delay);
            if self.runs >= RUNS_PER_PICTURE && !again {
                return false;
            }
        } else {
            self.seen = Some(thumb);
            self.runs = 0;
        }
        let detection = match recognizer.recognize(&frame.image) {
            Ok(recognition) => {
                self.runs += 1;
                self.analyses += 1;
                self.reread = match (recognition.settled, recognition.table) {
                    (false, _) => Some(REREAD_EVERY),
                    (true, true) => Some(REREAD_TABLE),
                    (true, false) => None,
                };
                self.last_run = Some(Instant::now());
                *lock(&self.shared.state) = DetectionState::Ready(recognizer.accelerator());
                Some(Detection {
                    cards: recognition.cards,
                    hands: recognition.hands,
                    region: frame.region,
                    image_size: frame.image.dimensions(),
                    elapsed: recognition.elapsed,
                    analyses: self.analyses,
                })
            }
            Err(e) => {
                *lock(&self.shared.state) = DetectionState::Failed(recognition_error(&e));
                None
            }
        };
        if self.shared.forget.load(Ordering::Relaxed) || self.shared.reset.load(Ordering::Relaxed) {
            return true; // tout a été remis à zéro pendant l'analyse : elle est périmée
        }
        if detection.is_some() {
            lock(&self.shared.result).clone_from(&detection);
        }
        (self.on_result)(detection.as_ref());
        true
    }

    /// Charge la reconnaissance au premier besoin.
    fn load(&mut self, config: &DetectionConfig, options: RecognizerOptions) -> Result<(), String> {
        if self.recognizer.is_some() && self.loaded_gpu != config.gpu {
            self.recognizer = None;
        }
        if self.recognizer.is_none() {
            *lock(&self.shared.state) = DetectionState::Loading;
            let runtime = shared_runtime(config.onnxruntime.as_deref())?;
            let recognizer = CardRecognizer::with_embedded_models(
                &runtime,
                SessionOptions {
                    accelerator: if config.gpu {
                        Accelerator::Gpu
                    } else {
                        Accelerator::Cpu
                    },
                    ..SessionOptions::default()
                },
                options,
            )
            .map_err(|e| recognition_error(&e))?;
            self.recognizer = Some(recognizer);
            self.loaded_gpu = config.gpu;
        }
        Ok(())
    }
}

/// onnxruntime ne se charge qu'une fois par processus : les reconnaissances des deux zones se le partagent.
fn shared_runtime(configured: Option<&Path>) -> Result<Arc<Runtime>, String> {
    static RUNTIME: Mutex<Option<Arc<Runtime>>> = Mutex::new(None);
    let mut loaded = lock(&RUNTIME);
    if let Some(runtime) = loaded.as_ref() {
        return Ok(Arc::clone(runtime));
    }
    let path = locate_onnxruntime(configured)?;
    log::info!("onnxruntime : {}", path.display());
    let runtime = Arc::new(Runtime::load(&path).map_err(|e| recognition_error(&e))?);
    *loaded = Some(Arc::clone(&runtime));
    Ok(runtime)
}

/// Nom de la bibliothèque onnxruntime sur ce système.
const ONNXRUNTIME: &str = if cfg!(windows) {
    "onnxruntime.dll"
} else {
    "libonnxruntime.so"
};

/// Cherche onnxruntime : chemin des réglages, variable `ORT_DYLIB_PATH`, puis à côté de l'exécutable.
pub(crate) fn locate_onnxruntime(configured: Option<&Path>) -> Result<PathBuf, String> {
    let beside_exe = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join(ONNXRUNTIME)));
    let candidates: Vec<PathBuf> = configured
        .map(Path::to_path_buf)
        .into_iter()
        .chain(std::env::var_os("ORT_DYLIB_PATH").map(PathBuf::from))
        .chain(beside_exe)
        .collect();
    first_existing(&candidates)
}

/// Premier fichier existant de la liste ; sinon, un message qui dit où on a cherché.
fn first_existing(candidates: &[PathBuf]) -> Result<PathBuf, String> {
    candidates.iter().find(|p| p.is_file()).cloned().ok_or_else(|| {
        let tried = candidates
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        fill(tr().err_runtime_missing, &[&ONNXRUNTIME, &tried])
    })
}

/// Miniature en niveaux de gris, pour savoir si l'écran a bougé.
fn thumbnail(img: &RgbImage) -> GrayImage {
    let small = imageops::thumbnail(img, 96, 54);
    image::DynamicImage::ImageRgb8(small).into_luma8()
}

/// Écart de luminosité d'un seul point de miniature qui suffit à dire que l'image a changé : une petite carte posée
/// sur un grand écran n'en touche que quelques-uns, invisibles dans la moyenne.
const LOCAL_CHANGE: u8 = 12;

/// Miniatures quasi identiques : écart moyen de luminosité sous 1 sur 255, et aucun point nettement différent.
fn same_picture(a: &GrayImage, b: &GrayImage) -> bool {
    if a.dimensions() != b.dimensions() {
        return false;
    }
    if a.as_raw()
        .iter()
        .zip(b.as_raw())
        .any(|(&x, &y)| x.abs_diff(y) > LOCAL_CHANGE)
    {
        return false;
    }
    let total: u64 = a
        .as_raw()
        .iter()
        .zip(b.as_raw())
        .map(|(&x, &y)| u64::from(x.abs_diff(y)))
        .sum();
    (total as f64) < a.as_raw().len() as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detection(cards: &[(&str, f32, f32)]) -> Detection {
        let cards: Vec<Card> = cards
            .iter()
            .map(|&(label, x, y)| Card {
                label: label.parse().unwrap(),
                corners: vec![card_vision::Corner {
                    center: card_vision::Point::new(x, y),
                    width: 20.0,
                    height: 20.0,
                    confidence: 0.9,
                    label: label.parse().unwrap(),
                }],
                confidence: 0.9,
                center: card_vision::Point::new(x, y),
                outline: None,
                pips: None,
                track: None,
            })
            .collect();
        Detection {
            hands: group_hands(&cards),
            cards,
            region: Region::new(0, 0, 800, 600),
            image_size: (800, 600),
            elapsed: Duration::ZERO,
            analyses: 1,
        }
    }

    #[test]
    fn the_dealer_zone_replaces_the_dealer_hand() {
        let table = detection(&[
            ("KD", 400.0, 50.0),
            ("9C", 200.0, 400.0),
            ("2S", 230.0, 370.0),
            ("KD", 600.0, 400.0),
        ]);
        assert_eq!(table.hands[0].holder, Holder::Dealer);
        // Zone vide : on garde ce que montre la table.
        assert_eq!(table.clone().with_dealer(&detection(&[])).hands, table.hands);
        let mut zone = detection(&[("4S", 300.0, 100.0), ("KD", 100.0, 100.0)]);
        zone.region = Region::new(500, 300, 300, 300);
        let both = table.with_dealer(&zone);
        let names =
            |h: &Hand| -> Vec<String> { h.cards.iter().map(|&i| both.cards[i].label.code()).collect() };
        assert_eq!(both.hands.len(), 2);
        assert_eq!(both.hands[0].holder, Holder::Dealer);
        assert_eq!(names(&both.hands[0]), ["KD", "4S"]);
        assert_eq!(names(&both.hands[1]), ["9C", "2S"]);
        assert_eq!(both.cards.len(), 4);
    }

    #[test]
    fn identical_and_changed_pictures() {
        let a = RgbImage::from_pixel(400, 300, image::Rgb([100, 120, 140]));
        let mut b = a.clone();
        assert!(same_picture(&thumbnail(&a), &thumbnail(&b)));
        for x in 0..200 {
            for y in 0..300 {
                b.put_pixel(x, y, image::Rgb([250, 250, 250]));
            }
        }
        assert!(!same_picture(&thumbnail(&a), &thumbnail(&b)));
    }

    #[test]
    fn a_small_card_on_a_large_screen_is_a_change() {
        let a = RgbImage::from_pixel(1920, 1080, image::Rgb([20, 110, 50]));
        let mut b = a.clone();
        for (x, y) in (0..40).flat_map(|x| (0..56).map(move |y| (x, y))) {
            b.put_pixel(700 + x, 400 + y, image::Rgb([245, 245, 240]));
        }
        assert!(!same_picture(&thumbnail(&a), &thumbnail(&b)));
    }

    #[test]
    fn missing_onnxruntime_lists_the_places_searched() {
        let err = first_existing(&[PathBuf::from("/nulle/part/onnxruntime")]).unwrap_err();
        assert!(err.contains("/nulle/part/onnxruntime"));
        let this_file = PathBuf::from(file!());
        let found = first_existing(&[PathBuf::from("/nulle/part"), this_file.clone()]);
        assert_eq!(found.ok(), this_file.is_file().then_some(this_file));
    }
}
