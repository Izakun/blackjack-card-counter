//! Erreurs de la reconnaissance.

use std::path::PathBuf;

/// Résultat de la reconnaissance.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Ce qui peut empêcher la reconnaissance.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// La bibliothèque onnxruntime est introuvable.
    #[error("onnxruntime introuvable : {}", .0.display())]
    RuntimeNotFound(PathBuf),
    /// onnxruntime ne se charge pas.
    #[error("onnxruntime ne se charge pas : {0}")]
    Runtime(String),
    /// Un modèle ne s'ouvre pas.
    #[error("le modèle {name} ne s'ouvre pas : {reason}")]
    Model {
        /// Modèle concerné.
        name: &'static str,
        /// Raison donnée par onnxruntime.
        reason: String,
    },
    /// Un modèle échoue pendant le calcul.
    #[error("le modèle {name} a échoué : {reason}")]
    Inference {
        /// Modèle concerné.
        name: &'static str,
        /// Raison.
        reason: String,
    },
    /// Une sortie de modèle n'a pas la forme attendue.
    #[error("sortie inattendue du modèle {name} : {reason}")]
    UnexpectedOutput {
        /// Modèle concerné.
        name: &'static str,
        /// Ce qui ne va pas.
        reason: String,
    },
}
