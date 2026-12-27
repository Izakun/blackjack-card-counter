//! Capture d'écran : liste des écrans, capture d'une zone du bureau, position du curseur.
//!
//! Les coordonnées sont celles du bureau virtuel, en pixels physiques : l'écran principal commence en
//! (0, 0), les autres peuvent être à gauche ou au-dessus (coordonnées négatives).
//!
//! La capture réelle ([`SystemScreen`]) existe sous Windows et sous Linux (session X11) ; ailleurs, elle répond
//! [`CaptureError::NotSupported`]. [`ImageScreen`] sert une image fixe : pour les tests, ou pour analyser une
//! capture enregistrée.

mod cursor;
#[cfg(windows)]
mod dxgi;
mod error;
#[cfg(any(windows, target_os = "linux"))]
mod own_window;
mod region;
mod source;
#[cfg(target_os = "linux")]
mod x11;

pub use cursor::cursor_position;
pub use error::{CaptureError, Result};
#[cfg(any(windows, target_os = "linux"))]
pub use own_window::exclude_window;
pub use region::{Monitor, Region};
pub use source::{Capture, ImageScreen, ScreenSource, SystemScreen};
