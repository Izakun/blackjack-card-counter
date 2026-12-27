//! Erreurs de capture.

/// Résultat d'une capture.
pub type Result<T, E = CaptureError> = std::result::Result<T, E>;

/// Ce qui peut empêcher une capture.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum CaptureError {
    /// La capture d'écran n'existe pas sur ce système.
    #[error("capture d'écran non prise en charge sur ce système")]
    NotSupported,
    /// Session Wayland : une application n'y lit pas l'écran librement.
    #[error("session Wayland non prise en charge : ouvrez une session X11 (« Xorg » à l'écran de connexion)")]
    Wayland,
    /// Aucun écran n'a été trouvé.
    #[error("aucun écran trouvé")]
    NoMonitor,
    /// La zone demandée ne touche aucun écran.
    #[error("la zone ne touche aucun écran")]
    OutsideScreens,
    /// Le système a refusé la capture (session verrouillée, écran débranché…).
    #[error("capture impossible : {0}")]
    Backend(String),
}
