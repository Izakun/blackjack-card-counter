//! Outil de mise au point : contours déduits des deux index (éventails) et lecture de leurs symboles.
//!
//! `cargo run --release -p card-vision --example inspect_frames -- image.png [sortie.png]`
//! (il faut onnxruntime : `ORT_DYLIB_PATH`).

#![allow(clippy::print_stdout, clippy::expect_used)]

use card_vision::{CardRecognizer, RecognizerOptions, Runtime, SessionOptions};
use image::Rgb;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let img = image::open(&args[0]).expect("image").to_rgb8();
    let runtime = Runtime::load(std::env::var("ORT_DYLIB_PATH").expect("ORT_DYLIB_PATH").as_ref())
        .expect("onnxruntime");
    let options = RecognizerOptions {
        live: false,
        ..RecognizerOptions::default()
    };
    let mut recognizer =
        CardRecognizer::with_embedded_models(&runtime, SessionOptions::default(), options).expect("modèles");
    let cards = recognizer.recognize(&img).expect("reconnaissance").cards;
    let mut out = img.clone();
    let paper_quads = card_vision::find_card_outlines(&img);
    for card in &cards {
        let kind = match (&card.outline, card.corners.len()) {
            (Some(_), n) if n >= 2 && card.pips.is_some() => "contour (papier ou deux index)",
            (Some(_), 0) => "symboles seuls",
            (Some(_), _) => "contour du papier",
            (None, n) if n >= 2 => "deux index, pas de contour",
            (None, _) => "index seul",
        };
        println!(
            "{} {:.0}% — {kind} — symboles : {:?}",
            card.label,
            card.confidence * 100.0,
            card.pips.map(|p| (p.kind, p.confidence))
        );
        if let Some(q) = card.outline {
            let from_paper = paper_quads.iter().any(|p| p.center().distance(q.center()) < 2.0);
            println!(
                "    contour {} : centre ({:.0}, {:.0})",
                if from_paper {
                    "du papier"
                } else {
                    "DÉDUIT des index"
                },
                q.center().x,
                q.center().y
            );
            let color = if from_paper {
                Rgb([0, 230, 255])
            } else {
                Rgb([255, 220, 0])
            };
            for k in 0..4 {
                let (a, b) = (q.0[k], q.0[(k + 1) % 4]);
                for i in 0..=200 {
                    let t = i as f32 / 200.0;
                    let (x, y) = (a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
                    if x >= 0.0 && y >= 0.0 && (x as u32) < out.width() && (y as u32) < out.height() {
                        out.put_pixel(x as u32, y as u32, color);
                    }
                }
            }
        }
    }
    if let Some(path) = args.get(1) {
        out.save(path).expect("écriture");
    }
}
