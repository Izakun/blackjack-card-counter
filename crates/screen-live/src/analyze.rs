//! Mode ligne de commande : `screen-live --analyze <image> [--precise]` reconnaît les cartes d'un fichier image
//! et écrit le résultat en JSON, sans ouvrir de fenêtre.

use crate::lang::{card_name, fill, tr};
use std::path::Path;

use anyhow::Context as _;
use card_vision::{Accelerator, CardRecognizer, Hand, Holder, RecognizerOptions, Runtime, SessionOptions};
use serde::Serialize;

use crate::blackjack::Total;
use crate::detection::locate_onnxruntime;

#[derive(Serialize)]
struct Report {
    image: String,
    width: u32,
    height: u32,
    elapsed_ms: u128,
    gpu: bool,
    stages_ms: Vec<(&'static str, u128)>,
    cards: Vec<CardReport>,
    hands: Vec<HandReport>,
}

#[derive(Serialize)]
struct HandReport {
    holder: String,
    total: String,
    cards: Vec<String>,
}

#[derive(Serialize)]
struct CardReport {
    label: String,
    name: String,
    confidence: f32,
    x: f32,
    y: f32,
    corners: usize,
    /// Lue (ou vérifiée) par les symboles du centre.
    by_pips: bool,
}

/// « Croupier », « Joueur 2 », « Joueur 2, main 1 » après un split.
pub(crate) fn holder_name(hand: &Hand) -> String {
    match (hand.holder, hand.split) {
        (Holder::Dealer, _) => tr().dealer.to_owned(),
        (Holder::Player(n), None) => fill(tr().player, &[&n]),
        (Holder::Player(n), Some(k)) => fill(tr().player_hand, &[&n, &k]),
    }
}

/// Analyse `path` et renvoie le rapport JSON.
pub(crate) fn analyze(
    path: &Path,
    precise: bool,
    pips: bool,
    gpu: bool,
    onnxruntime: Option<&Path>,
) -> anyhow::Result<String> {
    let image = image::open(path)
        .with_context(|| format!("image illisible : {}", path.display()))?
        .to_rgb8();
    let dylib = locate_onnxruntime(onnxruntime).map_err(anyhow::Error::msg)?;
    let runtime = Runtime::load(&dylib)?;
    let options = RecognizerOptions {
        precise,
        live: false,
        pips,
        ..RecognizerOptions::default()
    };
    let accelerator = if gpu { Accelerator::Gpu } else { Accelerator::Cpu };
    let session = SessionOptions {
        accelerator,
        ..SessionOptions::default()
    };
    let mut recognizer = CardRecognizer::with_embedded_models(&runtime, session, options)?;
    let recognition = recognizer.recognize(&image)?;
    let hands = recognition
        .hands
        .iter()
        .map(|h| HandReport {
            holder: holder_name(h),
            total: Total::of_hand(h, h.cards.iter().map(|&i| &recognition.cards[i])).text(),
            cards: h
                .cards
                .iter()
                .map(|&i| recognition.cards[i].label.code())
                .collect(),
        })
        .collect();
    let report = Report {
        hands,
        image: path.display().to_string(),
        width: image.width(),
        height: image.height(),
        elapsed_ms: recognition.elapsed.as_millis(),
        gpu: recognizer.accelerator() == Accelerator::Gpu,
        stages_ms: recognition
            .stages
            .iter()
            .map(|&(n, d)| (n, d.as_millis()))
            .collect(),
        cards: recognition
            .cards
            .iter()
            .map(|c| CardReport {
                label: c.label.code(),
                name: card_name(c.label),
                confidence: (c.confidence * 1000.0).round() / 1000.0,
                x: c.center.x.round(),
                y: c.center.y.round(),
                corners: c.corners.len(),
                by_pips: c.pips.is_some(),
            })
            .collect(),
    };
    Ok(serde_json::to_string_pretty(&report)?)
}

/// Mesure de la capture : `rounds` captures de l'écran principal, puis d'une zone de 800 × 600 en son centre.
pub(crate) fn bench_capture(rounds: u32) -> anyhow::Result<String> {
    use screen_capture::{Region, ScreenSource, SystemScreen};
    let mut screen = SystemScreen::new();
    let monitors = screen.monitors()?;
    let primary = monitors
        .iter()
        .find(|m| m.primary)
        .or(monitors.first())
        .ok_or_else(|| anyhow::anyhow!("aucun écran"))?;
    let a = primary.area;
    let zone = Region::new(
        a.x + (a.width as i32 - 800) / 2,
        a.y + (a.height as i32 - 600) / 2,
        800,
        600,
    );
    let mut lines = Vec::new();
    for (name, region) in [("écran entier", a), ("zone 800×600", zone)] {
        screen.capture(region)?;
        let start = std::time::Instant::now();
        for _ in 0..rounds {
            screen.capture(region)?;
        }
        let each = start.elapsed() / rounds;
        let last = screen.capture(region)?;
        let file = if region == a {
            "bench-ecran.png"
        } else {
            "bench-zone.png"
        };
        last.image.save(file)?;
        lines.push(format!(
            "{name} ({region}) : {:.1} ms par image, {:.0} img/s au plus",
            each.as_secs_f64() * 1000.0,
            1.0 / each.as_secs_f64()
        ));
    }
    Ok(lines.join("\n"))
}
