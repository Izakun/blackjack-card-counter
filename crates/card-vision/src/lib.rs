//! Reconnaissance de cartes à jouer sur une image.
//!
//! Trois étages, portés de l'appli web `cartes` et de la version Python de Screen Live :
//! 1. un détecteur (`cards.onnx`) repère les coins de cartes (hauteur et couleur) sur l'image vue à plusieurs
//!    échelles ;
//! 2. un lecteur (`corners.onnx`) relit chaque coin, agrandi et tourné dans plusieurs sens ; il balaye aussi le
//!    papier pour trouver les coins que le détecteur a ratés (cartes dessinées, petites cartes) ;
//! 3. les coins de même nom et proches forment une carte ; en direct, une carte incertaine doit être vue deux
//!    fois au même endroit.
//!
//! ```no_run
//! use card_vision::{CardRecognizer, RecognizerOptions, Runtime, SessionOptions};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let runtime = Runtime::load("onnxruntime.dll".as_ref())?;
//! let mut recognizer =
//!     CardRecognizer::with_embedded_models(&runtime, SessionOptions::default(), RecognizerOptions::default())?;
//! let image = image::open("table.png")?.to_rgb8();
//! for card in recognizer.recognize(&image)?.cards {
//!     println!("{} ({:.0} %)", card.label, card.confidence * 100.0);
//! }
//! # Ok(())
//! # }
//! ```

mod assembly;
mod casino;
mod crosscheck;
mod error;
mod finder;
mod framing;
mod geometry;
mod hands;
mod imaging;
mod label;
#[cfg(feature = "embedded-models")]
pub mod models;
mod outline;
mod pips;
mod reader;
mod recognizer;
mod runtime;
mod sweep;
mod tracker;

pub use assembly::{Stabilizer, assemble, sort_reading_order};
pub use error::{Error, Result};
pub use geometry::{Card, Corner, Point};
pub use hands::{Hand, Holder, group_hands};
pub use label::{CardLabel, ParseLabelError, Rank, Suit};
pub use outline::{Quad, debug_components, find_card_outlines, rectify};
pub use pips::{PipKind, PipReading, read_pips};
pub use recognizer::{CardRecognizer, FINDER_SPEC, READER_SPEC, Recognition, RecognizerOptions};
pub use runtime::{Accelerator, Model, ModelSpec, OnnxModel, Output, Runtime, SessionOptions, Tensor4};
