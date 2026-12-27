//! Reconnaissance de bout en bout avec les vrais modèles, sur les scènes de `tests/fixtures` : parité avec la
//! version Python (qui ne lit pas les symboles du centre : ils sont désactivés ici).
//!
//! Il faut onnxruntime : chemin de la bibliothèque dans `ORT_DYLIB_PATH` (le `Makefile` s'en charge). Sans elle,
//! les tests sont sautés avec un message.

// Fonctions d'aide des tests : un échec de chargement doit arrêter le test, et les messages aident à lire les
// résultats.
#![allow(clippy::expect_used, clippy::print_stderr)]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use card_vision::{CardRecognizer, RecognizerOptions, Runtime, SessionOptions};
use serde::Deserialize;

#[derive(Deserialize)]
struct Expected {
    truth: Vec<String>,
    python: Vec<PythonCard>,
}

#[derive(Deserialize)]
struct PythonCard {
    label: String,
}

fn runtime() -> Option<&'static Runtime> {
    static RUNTIME: OnceLock<Option<Runtime>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            let path = PathBuf::from(std::env::var_os("ORT_DYLIB_PATH")?);
            Some(Runtime::load(&path).expect("onnxruntime ne se charge pas"))
        })
        .as_ref()
}

fn fixture(name: &str) -> (image::RgbImage, Expected) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let img = image::open(dir.join(format!("{name}.png")))
        .expect("image de référence")
        .to_rgb8();
    let json = std::fs::read_to_string(dir.join(format!("{name}.json"))).expect("résultat de référence");
    (img, serde_json::from_str(&json).expect("JSON de référence"))
}

fn recognize(name: &str, options: RecognizerOptions) -> Option<(Vec<String>, Expected)> {
    let Some(runtime) = runtime() else {
        eprintln!("ORT_DYLIB_PATH absent : test {name} sauté");
        return None;
    };
    let mut recognizer =
        CardRecognizer::with_embedded_models(runtime, SessionOptions::default(), options).expect("modèles");
    let (img, expected) = fixture(name);
    let recognition = recognizer.recognize(&img).expect("reconnaissance");
    eprintln!(
        "{name} : {} en {:?}",
        recognition
            .cards
            .iter()
            .map(|c| format!("{} {:.0}%", c.label, c.confidence * 100.0))
            .collect::<Vec<_>>()
            .join(", "),
        recognition.elapsed
    );
    let mut labels: Vec<String> = recognition.cards.iter().map(|c| c.label.code()).collect();
    labels.sort();
    Some((labels, expected))
}

fn python_labels(expected: &Expected) -> Vec<String> {
    let mut labels: Vec<String> = expected.python.iter().map(|c| c.label.clone()).collect();
    labels.sort();
    labels
}

#[test]
fn straight_cards_match_truth_and_python() {
    let options = RecognizerOptions {
        live: false,
        pips: false,
        ..RecognizerOptions::default()
    };
    let Some((labels, expected)) = recognize("straight", options) else {
        return;
    };
    assert_eq!(labels, expected.truth);
    assert_eq!(labels, python_labels(&expected));
}

#[test]
fn turned_and_small_cards_match_truth_and_python() {
    let options = RecognizerOptions {
        live: false,
        pips: false,
        ..RecognizerOptions::default()
    };
    let Some((labels, expected)) = recognize("mixed", options) else {
        return;
    };
    assert_eq!(labels, expected.truth);
    assert_eq!(labels, python_labels(&expected));
}

#[test]
fn precise_mode_finds_at_least_as_much() {
    let options = RecognizerOptions {
        live: false,
        pips: false,
        precise: true,
        ..RecognizerOptions::default()
    };
    let Some((labels, expected)) = recognize("mixed", options) else {
        return;
    };
    assert!(
        expected.truth.iter().all(|t| labels.contains(t)),
        "manque des cartes : {labels:?}"
    );
}
