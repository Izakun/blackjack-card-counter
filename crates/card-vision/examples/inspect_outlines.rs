//! Outil de mise au point : contours de cartes trouvés dans une image, et lecture de leurs symboles.
//!
//! `cargo run --release -p card-vision --example inspect_outlines -- image.png [sortie.png]`
//! écrit l'image avec les contours (vert : lecture sûre, jaune : douteuse, rouge : rien lu) et, à côté, les
//! cartes redressées.

#![allow(clippy::print_stdout, clippy::expect_used)]

use card_vision::{find_card_outlines, read_pips, rectify};
use image::{Rgb, RgbImage};

fn line(img: &mut RgbImage, a: (f32, f32), b: (f32, f32), color: Rgb<u8>) {
    let steps = (b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil().max(1.0) as usize;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let (x, y) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        for (dx, dy) in [(0, 0), (1, 0), (0, 1)] {
            let (px, py) = (x as i64 + dx, y as i64 + dy);
            if px >= 0 && py >= 0 && (px as u32) < img.width() && (py as u32) < img.height() {
                img.put_pixel(px as u32, py as u32, color);
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut img = image::open(&args[0]).expect("image").to_rgb8();
    let source = img.clone();
    for l in card_vision::debug_components(&source) {
        println!("{l}");
    }
    let quads = find_card_outlines(&source);
    println!("{} contour(s)", quads.len());
    let mut strip = RgbImage::new(130 * quads.len().max(1) as u32, 175);
    for (i, quad) in quads.iter().enumerate() {
        let card = rectify(&source, quad).expect("redressement");
        let reading = read_pips(&card);
        let c = quad.center();
        println!(
            "  ({:.0}, {:.0}) diag {:.0} → {reading:?}",
            c.x,
            c.y,
            quad.diagonal()
        );
        let color = match reading {
            Some(r) if r.confidence >= 0.6 => Rgb([40, 220, 90]),
            Some(_) => Rgb([255, 200, 0]),
            None => Rgb([255, 50, 50]),
        };
        for k in 0..4 {
            let (a, b) = (quad.0[k], quad.0[(k + 1) % 4]);
            line(&mut img, (a.x, a.y), (b.x, b.y), color);
        }
        image::imageops::replace(&mut strip, &card, i as i64 * 130, 0);
    }
    if let Some(out) = args.get(1) {
        img.save(out).expect("écriture");
        strip.save(out.replace(".png", "_cartes.png")).expect("écriture");
    }
}
