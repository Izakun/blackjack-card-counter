//! Scènes de table fabriquées par `tools/make_scenes.py` (cartes standard, tapis, perspective, éclairage, index
//! masqués) : la lecture par les symboles du centre doit apporter des cartes sans en abîmer.
//!
//! Il faut onnxruntime (`ORT_DYLIB_PATH`) ; sans lui, les tests sont sautés.

#![allow(clippy::expect_used, clippy::print_stderr)]

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use card_vision::{CardRecognizer, RecognizerOptions, Runtime, SessionOptions};
use serde::Deserialize;

#[derive(Deserialize)]
struct Truth {
    cards: Vec<TruthCard>,
}

#[derive(Deserialize)]
struct TruthCard {
    label: String,
    index_hidden: bool,
}

const SCENES: [&str; 5] = [
    "vert_net",
    "bleu_eventails",
    "rouge_index_masques",
    "violet_petit_flou",
    "vert_eventails_masques",
];

fn runtime() -> Option<&'static Runtime> {
    static RUNTIME: OnceLock<Option<Runtime>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            let path = PathBuf::from(std::env::var_os("ORT_DYLIB_PATH")?);
            Some(Runtime::load(&path).expect("onnxruntime ne se charge pas"))
        })
        .as_ref()
}

/// Bilan sur toutes les scènes : (cartes justes, cartes fausses, cartes à l'index masqué trouvées).
fn tally(runtime: &Runtime, pips: bool) -> (usize, usize, usize) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/scenes");
    let options = RecognizerOptions {
        live: false,
        pips,
        ..RecognizerOptions::default()
    };
    let mut recognizer =
        CardRecognizer::with_embedded_models(runtime, SessionOptions::default(), options).expect("modèles");
    let (mut right, mut wrong, mut hidden) = (0, 0, 0);
    for name in SCENES {
        let img = image::open(dir.join(format!("{name}.png")))
            .expect("scène")
            .to_rgb8();
        let truth: Truth =
            serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{name}.json"))).expect("vérité"))
                .expect("JSON");
        let labels: HashSet<&str> = truth.cards.iter().map(|c| c.label.as_str()).collect();
        let found: HashSet<String> = recognizer
            .recognize(&img)
            .expect("reconnaissance")
            .cards
            .iter()
            .map(|c| c.label.code())
            .collect();
        right += found.iter().filter(|f| labels.contains(f.as_str())).count();
        wrong += found.iter().filter(|f| !labels.contains(f.as_str())).count();
        hidden += truth
            .cards
            .iter()
            .filter(|c| c.index_hidden && found.contains(&c.label))
            .count();
    }
    (right, wrong, hidden)
}

#[test]
fn pips_add_cards_without_adding_errors() {
    let Some(runtime) = runtime() else {
        eprintln!("ORT_DYLIB_PATH absent : test sauté");
        return;
    };
    let without = tally(runtime, false);
    let with = tally(runtime, true);
    eprintln!("sans symboles (justes, fausses, index masqués) : {without:?} ; avec : {with:?}");
    assert!(with.0 > without.0, "les symboles doivent apporter des cartes");
    // Une carte ajoutée par ses seuls symboles peut être fausse sur une image floue : elle est rendue sous 80 %
    // de confiance (« à vérifier »). On en tolère une sur l'ensemble des scènes.
    assert!(with.1 <= without.1 + 1, "les symboles ajoutent trop d'erreurs");
    assert!(with.2 >= 1, "au moins une carte à l'index masqué retrouvée");
}
